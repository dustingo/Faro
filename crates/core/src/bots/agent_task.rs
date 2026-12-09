//! `agent_task`: the only Bot kind that actually runs an agent runtime.
//!
//! The agent is launched in a child process via `config/agent_bridge.py`, which
//! prefers the in-process Claude Agent SDK and falls back to the `claude` CLI.
//! Tools bound to the Bot are passed as a manifest; the bridge is told which
//! ones the agent may call, so the Bot side stays in control of the allowlist.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::bots::{effective_settings_for_bot, sha256_hex};
use crate::config::{beijing_now, beijing_today_str, format_beijing_sec, AppSettings, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRecord, BotRunOutput, BotRunRecord, ToolRecord};
use crate::notifiers::deliver_markdown_for_bot;
use crate::pipeline::BotRunOptions;
use crate::tools::{read_skill_manifest, MAX_TOOL_TIMEOUT_SECONDS};
use anyhow::Result;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// The bundled bridge script, compiled into the binary so a packaged app
/// still works without the source tree present.
const BUNDLED_BRIDGE: &str = include_str!("../../../../config/agent_bridge.py");

pub fn resolve_bridge_script(custom: &str, paths: &RuntimePaths) -> PathBuf {
    let trimmed = custom.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    // Prefer an on-disk copy (so users can edit it), else materialize the bundled one.
    let probe = paths
        .prompts_dir
        .as_ref()
        .and_then(|d| d.parent())
        .map(|root| root.join("agent_bridge.py"))
        .filter(|p| p.is_file());
    if let Some(p) = probe {
        return p;
    }
    let target = paths.data_dir.join("agent_bridge.py");
    if !target.is_file() {
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&target, BUNDLED_BRIDGE);
    }
    target
}

/// Build the tool manifest handed to the agent. MCP/Skill entries are described
/// rather than executed here — the agent runtime owns MCP session handling.
pub(crate) fn build_tool_manifest(
    tools: &[ToolRecord],
    allowed_ids: &[String],
) -> Vec<serde_json::Value> {
    tools
        .iter()
        .filter(|t| allowed_ids.is_empty() || allowed_ids.iter().any(|id| id == &t.id))
        .filter(|t| t.enabled && t.allow_exec)
        .map(|t| {
            let description = if t.kind.trim().eq_ignore_ascii_case("skill") {
                match read_skill_manifest(std::path::Path::new(t.command.trim())) {
                    Ok((_name, desc)) if !desc.is_empty() => desc,
                    _ => t.description.clone(),
                }
            } else {
                t.description.clone()
            };
            json!({
                "id": t.id,
                "name": t.name,
                "kind": t.kind,
                "command": t.command,
                "args": t.args_template,
                "description": description,
            })
        })
        .collect()
}

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    global: &AppSettings,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let ap = bot.config.agent_task_params();
    let settings = effective_settings_for_bot(global, bot);
    let http = crate::bots::build_http_client(&settings)?;
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));

    let instruction = if ap.instruction.trim().is_empty() {
        bot.description.clone()
    } else {
        ap.instruction.clone()
    };

    let run_dir = paths
        .data_dir
        .join("runs")
        .join(&bot.id)
        .join(&digest_date);
    std::fs::create_dir_all(&run_dir)?;

    let bound_tools = db.resolve_bot_tools(&bot.config.tool_ids)?;
    let manifest = build_tool_manifest(&bound_tools, &ap.allowed_tool_ids);

    let mut status = "ok";
    let mut err_msg: Option<String> = None;
    let mut body_md = String::new();
    let mut tool_trace: Vec<String> = Vec::new();

    if instruction.trim().is_empty() {
        status = "failed";
        err_msg = Some("任务指令为空，请先在编辑面板中填写".to_string());
        body_md = "> 任务指令为空，未执行。\n".to_string();
    } else if manifest.is_empty() && !bot.config.tool_ids.is_empty() {
        // Tools were bound but none are runnable — say so instead of silently
        // launching an agent with no capabilities.
        status = "partial";
        err_msg = Some("已绑定的工具均未开启执行许可（allow_exec）".to_string());
        body_md = format!(
            "> 该 Bot 绑定了 {} 个工具，但都没有开启执行许可。请在「工具」设置中显式授权。\n",
            bot.config.tool_ids.len()
        );
    } else {
        let script = resolve_bridge_script(&ap.bridge_script, paths);
        let bridge_cmd = if ap.bridge_command.trim().is_empty() {
            "python3".to_string()
        } else {
            ap.bridge_command.trim().to_string()
        };
        let timeout_secs = ap.timeout_seconds.clamp(10, MAX_TOOL_TIMEOUT_SECONDS);

        let request = json!({
            "instruction": instruction,
            "tools": manifest,
            "cwd": run_dir.display().to_string(),
            "max_turns": ap.max_turns,
            "allowed_tool_ids": ap.allowed_tool_ids,
            "timeout_seconds": timeout_secs,
        });

        let started = Instant::now();
        let mut cmd = Command::new(&bridge_cmd);
        cmd.arg(&script);
        cmd.current_dir(&run_dir);
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        cmd.kill_on_drop(true);

        // Only the standard environment plus what the user configured on the Bot.
        let mut env: HashMap<String, String> = ["PATH", "HOME", "LANG", "TMPDIR", "USER"]
            .iter()
            .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
            .collect();
        if !settings.llm_api_key.trim().is_empty() {
            env.insert(
                "ANTHROPIC_API_KEY".to_string(),
                settings.llm_api_key.trim().to_string(),
            );
        }

        match cmd.spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let payload = request.to_string();
                    if let Err(e) = stdin.write_all(payload.as_bytes()).await {
                        status = "failed";
                        err_msg = Some(format!("无法向 agent 桥接进程写入任务: {e}"));
                    } else if let Err(e) = stdin.shutdown().await {
                        status = "failed";
                        err_msg = Some(format!("无法关闭 agent 桥接进程输入: {e}"));
                    }
                }
                let waited = tokio::time::timeout(
                    Duration::from_secs(timeout_secs),
                    child.wait_with_output(),
                )
                .await;
                match waited {
                    Ok(Ok(out)) => {
                        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                        for line in stdout.lines() {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            match serde_json::from_str::<serde_json::Value>(trimmed) {
                                Ok(v) => match v.get("type").and_then(|t| t.as_str()) {
                                    Some("text") => {
                                        if let Some(t) = v.get("text").and_then(|x| x.as_str()) {
                                            body_md.push_str(t);
                                            body_md.push('\n');
                                        }
                                    }
                                    Some("error") => {
                                        let m = v
                                            .get("message")
                                            .and_then(|x| x.as_str())
                                            .unwrap_or("未知错误");
                                        status = "failed";
                                        err_msg = Some(m.to_string());
                                    }
                                    _ => {}
                                },
                                Err(_) => {
                                    // Tolerate a plain-text bridge that doesn't emit JSON lines.
                                    body_md.push_str(trimmed);
                                    body_md.push('\n');
                                }
                            }
                        }
                        if !out.status.success() && status == "ok" {
                            status = "failed";
                            let detail: String = stderr.chars().take(500).collect();
                            err_msg = Some(format!(
                                "agent 桥接进程退出码 {:?}: {}",
                                out.status.code(),
                                detail.trim()
                            ));
                        }
                        if !stderr.trim().is_empty() {
                            tool_trace.push(format!("stderr: {}", stderr.trim()));
                        }
                    }
                    Ok(Err(e)) => {
                        status = "failed";
                        err_msg = Some(format!("等待 agent 进程失败: {e}"));
                    }
                    Err(_) => {
                        status = "failed";
                        err_msg = Some(format!("agent 执行超过 {timeout_secs} 秒被终止"));
                    }
                }
                tool_trace.push(format!(
                    "agent 耗时 {}ms",
                    started.elapsed().as_millis()
                ));
            }
            Err(e) => {
                status = "failed";
                err_msg = Some(format!(
                    "无法启动 agent 桥接进程（{bridge_cmd} {}）: {e}",
                    script.display()
                ));
            }
        }

        if body_md.trim().is_empty() && status == "ok" {
            status = "partial";
            err_msg = Some("agent 未返回任何内容".to_string());
            body_md = "> agent 未返回任何内容。\n".to_string();
        }
    }

    let summary_line = match &err_msg {
        Some(e) => format!("Agent 任务未完成：{e}"),
        None => format!("Agent 任务完成（可用工具 {} 个）", manifest.len()),
    };

    let mut md = format!("# {} ({digest_date})\n\n{}\n\n", bot.name, summary_line);
    md.push_str(&body_md);
    let content_hash = sha256_hex(&md);

    let finished_at = format_beijing_sec(beijing_now());
    let deliveries = if opts.deliver {
        deliver_markdown_for_bot(
            &bot.name,
            &digest_date,
            &summary_line,
            &md,
            &content_hash,
            &settings,
            db,
            &http,
            &paths.reports_dir,
            &bot.id,
            opts.dry_run,
        )
        .await?
    } else {
        Vec::new()
    };

    let item_count = if status == "ok" { 1 } else { 0 };
    let output = BotRunOutput {
        kind: "agent_task".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: summary_line.clone(),
        item_count,
        markdown: md,
        payload: json!({
            "instruction": instruction,
            "tools": manifest,
            "trace": tool_trace,
            "run_dir": run_dir.display().to_string(),
        }),
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(
            &bot.id,
            &finished_at,
            status,
            item_count,
            0,
            err_msg.as_deref(),
        )?;
        db.save_bot_run(
            &bot.id,
            opts.schedule_id.as_deref(),
            &opts.trigger_type,
            &started_at,
            &finished_at,
            status,
            &digest_date,
            &started_at,
            &finished_at,
            item_count,
            0,
            status == "failed",
            &output,
            &deliveries,
            err_msg.as_deref(),
        )?
    } else {
        0
    };

    Ok(BotRunRecord {
        id: run_id,
        bot_id: bot.id.clone(),
        schedule_id: opts.schedule_id.clone(),
        trigger_type: opts.trigger_type.clone(),
        started_at: started_at.clone(),
        finished_at,
        status: status.to_string(),
        digest_date,
        window_start: started_at,
        window_end: format_beijing_sec(beijing_now()),
        focus_count: item_count,
        secondary_count: 0,
        all_sources_failed: status == "failed",
        output,
        digest: None,
        deliveries,
        error: err_msg,
    })
}

/// Exposed for the GUI/CLI so they can show which interpreter will be used.
pub fn default_bridge_command() -> &'static str {
    "python3"
}
