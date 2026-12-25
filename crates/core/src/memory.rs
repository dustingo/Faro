//! Agent cross-run memory, structured alert verdicts, and upstream chain context.
//!
//! Supports two distinct context layouts:
//! - **Standalone Agent Bot**: injects its own rolling baseline memory so it reports
//!   what changed since the previous run and emits `changed` / `unchanged`.
//! - **Chained Downstream Bot**: carries redacted upstream metadata, findings,
//!   custom metrics, and text/stdout/stderr for both AI Bots (prompt injection)
//!   and Script Bots (`FARO_UPSTREAM_*` env vars & temp context files).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{BotMemoryRecord, Severity};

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upstream_findings: Vec<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub upstream_metrics: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub upstream_stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub upstream_stderr: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub upstream_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAgentMemory {
    pub clean_markdown: String,
    pub delta: String,
    pub next_memory: String,
    /// Optional explicit alert severity emitted via `<!-- faro:alert=... -->`.
    /// `None` means no alert marker was emitted or `none` was explicitly chosen.
    pub alert_severity: Option<Severity>,
    /// Optional explicit alert title emitted via `<!-- faro:alert_title=... -->`.
    pub alert_title: Option<String>,
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{prefix}…")
}

/// Build the full instruction handed to an Agent Bot, injecting cross-run memory,
/// upstream chain trigger delta, and optional structured alert verdict instructions.
pub fn build_agent_memory_instruction(
    base_instruction: &str,
    memory: Option<&BotMemoryRecord>,
    chain_ctx: Option<&ChainTriggerContext>,
    memory_enabled: bool,
) -> String {
    build_agent_instruction(base_instruction, memory, chain_ctx, memory_enabled, false)
}

/// Full instruction builder supporting both memory markers and optional AI alert markers.
pub fn build_agent_instruction(
    base_instruction: &str,
    memory: Option<&BotMemoryRecord>,
    chain_ctx: Option<&ChainTriggerContext>,
    memory_enabled: bool,
    alert_enabled: bool,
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

    if memory_enabled || alert_enabled {
        let mut footer_lines: Vec<&str> = Vec::new();
        let mut notes: Vec<&str> = Vec::new();
        if alert_enabled {
            footer_lines.push("<!-- faro:alert=none -->");
            footer_lines.push("<!-- faro:alert_title=可选：一句话告警标题 -->");
            notes.push(
                "- 告警判定：`<!-- faro:alert=none|info|low|medium|high|critical -->`。若一切正常或已确认属预期/计划内情况无需打扰，填 `none`；若需要触发告警推送，按严重度填 `info` / `low` / `medium` / `high` / `critical`，并可在下一行补充 `<!-- faro:alert_title=... -->`。",
            );
        }
        if memory_enabled {
            footer_lines.push("<!-- faro:delta=changed -->");
            footer_lines.push("<!-- faro:memory -->");
            footer_lines.push(
                "(不超过 600 字的滚动记忆摘要：当前已知事实、已汇报条目与待跟踪状态，供下次运行增量对比)",
            );
            footer_lines.push("<!-- /faro:memory -->");
            notes.push(
                "- 变化标记：若本次相比上次记忆没有任何新增发现或需关注的变动，把 `faro:delta` 改为 `<!-- faro:delta=unchanged -->`。",
            );
        }
        sections.push(format!(
            "---\n\
             请在完整 Markdown 回答的**最末尾**追加以下机器可读标记（用户界面和通知正文会自动隐藏这些注释）：\n\
             ```markdown\n\
             {}\n\
             ```\n\
             {}",
            footer_lines.join("\n"),
            notes.join("\n")
        ));
    }

    sections.join("\n\n")
}

/// Parse optional `<!-- faro:delta=... -->`, `<!-- faro:alert=... -->`,
/// `<!-- faro:alert_title=... -->`, and `<!-- faro:memory -->...<!-- /faro:memory -->`
/// markers from raw Agent Markdown output.
///
/// Missing or malformed `delta` markers safely fall back to `"changed"` so alerts
/// are never silently dropped.
pub fn parse_agent_memory_output(raw: &str) -> ParsedAgentMemory {
    let mut delta = "changed".to_string();
    let mut alert_severity: Option<Severity> = None;
    let mut alert_title: Option<String> = None;
    let mut cleaned = String::with_capacity(raw.len());
    let mut memory_buf = String::new();
    let mut in_memory_block = false;
    let mut found_memory_block = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(d) = extract_delta_marker(&lower) {
            delta = d.to_string();
            continue;
        }
        if let Some(sev_opt) = extract_alert_marker(&lower) {
            alert_severity = sev_opt;
            continue;
        }
        if let Some(title) = extract_alert_title_marker(trimmed) {
            if !title.is_empty() {
                alert_title = Some(title);
            }
            continue;
        }
        let open_pos = lower
            .find("<!-- faro:memory -->")
            .map(|p| (p, "<!-- faro:memory -->".len()))
            .or_else(|| lower.find("<!--faro:memory-->").map(|p| (p, "<!--faro:memory-->".len())));
        let close_pos = lower
            .find("<!-- /faro:memory -->")
            .or_else(|| lower.find("<!--/faro:memory-->"));
        if let Some((op, olen)) = open_pos {
            found_memory_block = true;
            if let Some(cp) = close_pos.filter(|&cp| cp >= op + olen) {
                // Single-line `<!-- faro:memory -->...<!-- /faro:memory -->` (fixes INV-MEM-01)
                let inner = trimmed[op + olen..cp].trim();
                if !inner.is_empty() {
                    if !memory_buf.is_empty() {
                        memory_buf.push('\n');
                    }
                    memory_buf.push_str(inner);
                }
                in_memory_block = false;
            } else {
                in_memory_block = true;
            }
            continue;
        }
        if close_pos.is_some() {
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
        alert_severity,
        alert_title,
    }
}

fn extract_delta_marker(lower_trimmed_line: &str) -> Option<&'static str> {
    if !lower_trimmed_line.starts_with("<!--") || !lower_trimmed_line.ends_with("-->") {
        return None;
    }
    let inner = lower_trimmed_line
        .trim_start_matches("<!--")
        .trim_end_matches("-->")
        .trim();
    let val = inner.strip_prefix("faro:delta=")?.trim();
    match val {
        "unchanged" => Some("unchanged"),
        "changed" => Some("changed"),
        _ => None,
    }
}

/// Returns `Some(Some(sev))` for explicit alert severity, `Some(None)` for explicit
/// `none`/`ok`/`normal`, or `None` if this line is not a `faro:alert` marker.
fn extract_alert_marker(lower_trimmed_line: &str) -> Option<Option<Severity>> {
    if !lower_trimmed_line.starts_with("<!--") || !lower_trimmed_line.ends_with("-->") {
        return None;
    }
    let inner = lower_trimmed_line
        .trim_start_matches("<!--")
        .trim_end_matches("-->")
        .trim();
    let val = inner
        .strip_prefix("faro:alert=")
        .or_else(|| inner.strip_prefix("faro:severity="))?
        .trim();
    match val {
        "none" | "ok" | "normal" | "false" | "off" | "0" => Some(None),
        "critical" | "crit" | "严重" => Some(Some(Severity::Critical)),
        "high" | "高" | "高危" => Some(Some(Severity::High)),
        "medium" | "moderate" | "warn" | "warning" | "中" | "中危" => Some(Some(Severity::Medium)),
        "low" | "低" | "低危" => Some(Some(Severity::Low)),
        "info" | "提示" => Some(Some(Severity::Info)),
        _ => None,
    }
}

fn extract_alert_title_marker(trimmed_line: &str) -> Option<String> {
    if !trimmed_line.starts_with("<!--") || !trimmed_line.ends_with("-->") {
        return None;
    }
    let inner = trimmed_line
        .trim_start_matches("<!--")
        .trim_end_matches("-->")
        .trim();
    let lower = inner.to_ascii_lowercase();
    if !lower.starts_with("faro:alert_title=") {
        return None;
    }
    let prefix_len = "faro:alert_title=".len();
    let title = inner[prefix_len..].trim();
    Some(truncate_chars(title, 160))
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
    if crate::config::validate_safe_path_segment("Bot ID", bot_id).is_err() {
        return;
    }
    let dir = data_dir.join("runs").join(bot_id);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("memory.md"), summary_md);
    }
}

pub fn remove_memory_file(data_dir: &Path, bot_id: &str) {
    if crate::config::validate_safe_path_segment("Bot ID", bot_id).is_err() {
        return;
    }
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
        assert_eq!(parsed.alert_severity, None);
    }

    #[test]
    fn parses_alert_severity_and_title_markers_cleanly() {
        let raw = "当前无维护公告，疑似非计划 CCU 下跌。\n\n```markdown\n<!-- faro:alert=high -->\n<!-- faro:alert_title=非计划 CCU 下跌（无维护公告） -->\n<!-- faro:delta=changed -->\n```\n";
        let parsed = parse_agent_memory_output(raw);
        assert_eq!(parsed.alert_severity, Some(Severity::High));
        assert_eq!(
            parsed.alert_title.as_deref(),
            Some("非计划 CCU 下跌（无维护公告）")
        );
        assert_eq!(parsed.delta, "changed");
        assert_eq!(parsed.clean_markdown, "当前无维护公告，疑似非计划 CCU 下跌。");

        let quiet = "查到 10:00-12:00 计划内维护公告。\n\n<!-- faro:alert=none -->\n";
        let parsed_quiet = parse_agent_memory_output(quiet);
        assert_eq!(parsed_quiet.alert_severity, None);
        assert_eq!(parsed_quiet.clean_markdown, "查到 10:00-12:00 计划内维护公告。");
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

        let with_alert = build_agent_instruction("校验公告", None, None, false, true);
        assert!(with_alert.contains("faro:alert=none"));
        assert!(!with_alert.contains("faro:delta"));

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
            ..Default::default()
        };
        let chained = build_agent_memory_instruction("排查根因", Some(&mem), Some(&ctx), true);
        assert!(chained.contains("## 1. 本次上游触发事件（仅增量信号）"));
        assert!(chained.contains("HTTP 哨兵"));
        assert!(chained.contains("/health 返回 502"));
        assert!(chained.contains("## 2. 你的历史处置记忆（跨次去重参考"));
        assert!(chained.contains("## 3. 本次任务指令\n排查根因"));
    }
}
