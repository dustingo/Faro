//! Agent cross-run memory & incremental diff support.
//!
//! Supports two distinct context layouts:
//! - **Standalone Agent Bot**: injects its own rolling baseline memory so it reports
//!   what changed since the previous run and emits `changed` / `unchanged`.
//! - **Chained Downstream Agent Bot**: injects two orthogonal axes separately:
//!   1. Trigger Delta (the incremental payload from the triggering upstream run),
//!   2. Downstream Incident Memory (what this Agent already investigated/reported before).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::models::BotMemoryRecord;

pub const MAX_MEMORY_CHARS: usize = 4000;
const FALLBACK_MEMORY_CHARS: usize = 1200;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChainTriggerContext {
    pub upstream_bot_id: String,
    pub upstream_bot_name: String,
    pub upstream_run_id: i64,
    pub root_run_id: i64,
    pub depth: u8,
    pub trigger_reason: String,
    pub upstream_status: String,
    pub upstream_summary: String,
    pub delta_markdown: String,
    pub item_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAgentMemory {
    pub clean_markdown: String,
    pub delta: String,
    pub next_memory: String,
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{prefix}…")
}

/// Build the full instruction handed to an Agent Bot, injecting cross-run memory
/// and/or upstream chain trigger delta when applicable.
pub fn build_agent_memory_instruction(
    base_instruction: &str,
    memory: Option<&BotMemoryRecord>,
    chain_ctx: Option<&ChainTriggerContext>,
    memory_enabled: bool,
) -> String {
    let mem_block = memory
        .filter(|_| memory_enabled)
        .map(|m| truncate_chars(&m.summary_md, MAX_MEMORY_CHARS))
        .filter(|s| !s.is_empty())
        .map(|summary| {
            let ts = memory
                .map(|m| m.updated_at.trim())
                .filter(|t| !t.is_empty())
                .unwrap_or("上次运行");
            (ts.to_string(), summary)
        });

    let mut sections: Vec<String> = Vec::new();

    if let Some(ctx) = chain_ctx {
        sections.push(format!(
            "## 1. 本次上游触发事件（仅增量信号）\n\
             - 上游 Bot：{} (`{}`)\n\
             - 触发 Run：#{}（链路根 Run #{}，层级 {}）\n\
             - 触发原因：{}（状态：{}，摘要：{}）\n\n\
             {}",
            ctx.upstream_bot_name,
            ctx.upstream_bot_id,
            ctx.upstream_run_id,
            ctx.root_run_id,
            ctx.depth,
            ctx.trigger_reason,
            ctx.upstream_status,
            ctx.upstream_summary,
            ctx.delta_markdown.trim(),
        ));
        if let Some((ts, summary)) = &mem_block {
            sections.push(format!(
                "## 2. 你的历史处置记忆（跨次去重参考，更新于 {ts}）\n\
                 请对比「本次上游触发事件」与下述过往结论，明确区分：\n\
                 - 同一已知问题在持续未恢复（仅简述持续状态，delta 标 `unchanged`）；\n\
                 - 新出现的问题、新诱因或状态恶化（重点排查，delta 标 `changed`）。\n\n\
                 {summary}"
            ));
            sections.push(format!("## 3. 本次任务指令\n{}", base_instruction.trim()));
        } else {
            sections.push(format!("## 2. 本次任务指令\n{}", base_instruction.trim()));
        }
    } else if let Some((ts, summary)) = &mem_block {
        sections.push(format!(
            "## 上次运行记忆（更新于 {ts}）\n\
             请优先对比并突出「相比上次记忆的新增变化或状态变动」；若一切与上次记忆一致、没有需要关注的新增信息，请说明无新增变化并把 delta 标记为 `unchanged`。\n\n\
             {summary}"
        ));
        sections.push(format!("## 本次任务指令\n{}", base_instruction.trim()));
    } else {
        sections.push(base_instruction.trim().to_string());
    }

    if memory_enabled {
        sections.push(
            "---\n\
             请在完整 Markdown 回答的**最末尾**追加以下机器可读标记（用户界面会自动隐藏这些注释）：\n\
             ```markdown\n\
             <!-- faro:delta=changed -->\n\
             <!-- faro:memory -->\n\
             (不超过 600 字的滚动记忆摘要：当前已知事实、已汇报条目与待跟踪状态，供下次运行增量对比)\n\
             <!-- /faro:memory -->\n\
             ```\n\
             若本次相比上次记忆没有任何新增发现或需关注的变动，请把第一行改为 `<!-- faro:delta=unchanged -->`。"
                .to_string(),
        );
    }

    sections.join("\n\n")
}

/// Parse optional `<!-- faro:delta=... -->` and `<!-- faro:memory -->...<!-- /faro:memory -->`
/// markers from raw Agent Markdown output. Missing or malformed markers safely fall back to
/// `"changed"` + truncated Markdown so alerts are never silently dropped.
pub fn parse_agent_memory_output(raw: &str) -> ParsedAgentMemory {
    let mut delta = "changed".to_string();
    let mut cleaned = String::with_capacity(raw.len());
    let mut memory_buf = String::new();
    let mut in_memory_block = false;
    let mut found_memory_block = false;

    for line in raw.lines() {
        let lower = line.trim().to_ascii_lowercase();
        if let Some(d) = extract_delta_marker(&lower) {
            delta = d.to_string();
            continue;
        }
        if lower.contains("<!-- faro:memory -->") || lower.contains("<!--faro:memory-->") {
            in_memory_block = true;
            found_memory_block = true;
            continue;
        }
        if lower.contains("<!-- /faro:memory -->") || lower.contains("<!--/faro:memory-->") {
            in_memory_block = false;
            continue;
        }
        if in_memory_block {
            if !memory_buf.is_empty() {
                memory_buf.push('\n');
            }
            memory_buf.push_str(line);
        } else {
            cleaned.push_str(line);
            cleaned.push('\n');
        }
    }

    let clean_markdown = strip_trailing_empty_code_fence(cleaned.trim_end());
    let next_memory = if found_memory_block && !memory_buf.trim().is_empty() {
        truncate_chars(&memory_buf, MAX_MEMORY_CHARS)
    } else {
        truncate_chars(&clean_markdown, FALLBACK_MEMORY_CHARS)
    };

    ParsedAgentMemory {
        clean_markdown,
        delta,
        next_memory,
    }
}

fn extract_delta_marker(lower_trimmed_line: &str) -> Option<&'static str> {
    if !lower_trimmed_line.contains("faro:delta") {
        return None;
    }
    if lower_trimmed_line.contains("unchanged") {
        Some("unchanged")
    } else if lower_trimmed_line.contains("changed") {
        Some("changed")
    } else {
        None
    }
}

/// If the Agent wrapped the footer markers inside a trailing ```markdown ... ``` block,
/// remove the empty leftover fence after stripping the HTML comments.
fn strip_trailing_empty_code_fence(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    if lines.len() >= 2 {
        let last = lines[lines.len() - 1].trim();
        let prev = lines[lines.len() - 2].trim();
        if (last == "```") && prev.starts_with("```") {
            return lines[..lines.len() - 2].join("\n").trim_end().to_string();
        }
    }
    s.to_string()
}

pub fn write_memory_file(data_dir: &Path, bot_id: &str, summary_md: &str) {
    let dir = data_dir.join("runs").join(bot_id);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("memory.md"), summary_md);
    }
}

pub fn remove_memory_file(data_dir: &Path, bot_id: &str) {
    let path = data_dir.join("runs").join(bot_id).join("memory.md");
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_changed_and_unchanged_markers_and_cleans_markdown() {
        let raw = "# 日报\n\n- 今日无新增漏洞。\n\n<!-- faro:delta=unchanged -->\n<!-- faro:memory -->\n已确认 CVE-2026-0001 已汇报。\n<!-- /faro:memory -->\n";
        let parsed = parse_agent_memory_output(raw);
        assert_eq!(parsed.delta, "unchanged");
        assert_eq!(parsed.clean_markdown, "# 日报\n\n- 今日无新增漏洞。");
        assert_eq!(parsed.next_memory, "已确认 CVE-2026-0001 已汇报。");
    }

    #[test]
    fn missing_markers_fall_back_to_changed_and_utf8_safe_truncation() {
        let raw = "中文内容".repeat(400);
        let parsed = parse_agent_memory_output(&raw);
        assert_eq!(parsed.delta, "changed");
        assert!(parsed.next_memory.chars().count() <= FALLBACK_MEMORY_CHARS);
        assert!(parsed.next_memory.ends_with('…'));
    }

    #[test]
    fn builds_two_axis_prompt_for_chained_agent_and_single_axis_for_standalone() {
        let mem = BotMemoryRecord {
            bot_id: "b2".into(),
            summary_md: "上次确认 Redis 内存抖动属已知配置。".into(),
            incidents_json: "{}".into(),
            last_delta: "changed".into(),
            last_run_id: Some(9),
            updated_at: "2026-12-10T09:00:00+08:00".into(),
        };

        let standalone = build_agent_memory_instruction("巡检线上服务", Some(&mem), None, true);
        assert!(standalone.contains("上次运行记忆（更新于 2026-12-10T09:00:00+08:00）"));
        assert!(standalone.contains("faro:delta"));

        let ctx = ChainTriggerContext {
            upstream_bot_id: "b1".into(),
            upstream_bot_name: "HTTP 哨兵".into(),
            upstream_run_id: 15,
            root_run_id: 15,
            depth: 1,
            trigger_reason: "上游发现高关注结论".into(),
            upstream_status: "partial".into(),
            upstream_summary: "1 项异常".into(),
            delta_markdown: "- /health 返回 502".into(),
            item_count: 1,
        };
        let chained = build_agent_memory_instruction("排查根因", Some(&mem), Some(&ctx), true);
        assert!(chained.contains("## 1. 本次上游触发事件（仅增量信号）"));
        assert!(chained.contains("HTTP 哨兵"));
        assert!(chained.contains("/health 返回 502"));
        assert!(chained.contains("## 2. 你的历史处置记忆（跨次去重参考"));
        assert!(chained.contains("## 3. 本次任务指令\n排查根因"));
    }
}
