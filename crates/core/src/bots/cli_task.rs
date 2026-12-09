//! `cli_task`: deterministic execution of registered CLI Tools.
//!
//! This is the answer to "I already have a CLI, how do I wire it into a Bot?" —
//! no agent runtime, no LLM, no process-pool machinery. One `tokio::process`
//! spawn per step, structured output captured for the GUI.

use crate::bots::{effective_settings_for_bot, sha256_hex};
use crate::config::{beijing_now, beijing_today_str, format_beijing_sec, AppSettings, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRecord, BotRunOutput, BotRunRecord};
use crate::notifiers::deliver_markdown_for_bot;
use crate::pipeline::BotRunOptions;
use crate::tools::{invoke_tool, render_invocation_md, ToolInvocation};
use anyhow::Result;
use serde_json::json;

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    global: &AppSettings,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let cp = bot.config.cli_task_params();
    let settings = effective_settings_for_bot(global, bot);
    let http = crate::bots::build_http_client(&settings)?;
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));

    // One scratch dir per Bot+date so concurrent runs don't collide.
    let run_dir = paths
        .data_dir
        .join("runs")
        .join(&bot.id)
        .join(&digest_date);
    std::fs::create_dir_all(&run_dir)?;

    let mut invocations: Vec<ToolInvocation> = Vec::new();
    let mut status = "ok";
    let mut err_msg: Option<String> = None;
    let mut aborted = false;

    for (idx, step) in cp.steps.iter().enumerate() {
        if aborted {
            break;
        }
        let tool_id = step.tool_id.trim();
        if tool_id.is_empty() {
            invocations.push(ToolInvocation {
                tool_id: String::new(),
                tool_name: format!("步骤 {}", idx + 1),
                kind: "cli".to_string(),
                status: "failed".to_string(),
                exit_code: None,
                duration_ms: 0,
                stdout: String::new(),
                stderr: String::new(),
                truncated: false,
                error: Some("该步骤未选择工具".to_string()),
                parsed_json: None,
            });
            status = "partial";
            continue;
        }

        let tool = match db.get_tool(tool_id)? {
            Some(t) => t,
            None => {
                status = "partial";
                err_msg = Some(format!("工具 '{tool_id}' 不存在或已删除"));
                invocations.push(ToolInvocation {
                    tool_id: tool_id.to_string(),
                    tool_name: tool_id.to_string(),
                    kind: "cli".to_string(),
                    status: "failed".to_string(),
                    exit_code: None,
                    duration_ms: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                    truncated: false,
                    error: Some("工具不存在或已删除".to_string()),
                    parsed_json: None,
                });
                if cp.stop_on_failure {
                    aborted = true;
                }
                continue;
            }
        };

        let inv = invoke_tool(
            &tool,
            &step.args,
            &run_dir,
            step.timeout_seconds,
            step.accept_nonzero,
            cp.max_output_chars,
        )
        .await;

        if !inv.ok() {
            status = "partial";
            err_msg = Some(format!(
                "步骤 {}（{}）{}",
                idx + 1,
                tool.name,
                inv.error.clone().unwrap_or_else(|| "执行失败".to_string())
            ));
            if cp.stop_on_failure {
                aborted = true;
            }
        }
        invocations.push(inv);
    }

    let ok_count = invocations.iter().filter(|i| i.ok()).count();
    let total = invocations.len();
    let summary_line = if total == 0 {
        "未配置任何执行步骤".to_string()
    } else {
        format!("执行 {ok_count}/{total} 个工具步骤成功")
    };

    let mut md = format!("# {} ({digest_date})\n\n{}\n\n", bot.name, summary_line);
    if invocations.is_empty() {
        md.push_str("> 该 Bot 还没有配置执行步骤，请在编辑面板的「工具与执行步骤」中添加。\n");
    }
    for inv in &invocations {
        md.push_str(&render_invocation_md(inv));
    }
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

    let output = BotRunOutput {
        kind: "cli_task".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: summary_line,
        item_count: total,
        markdown: md,
        payload: json!({
            "steps": invocations,
            "run_dir": run_dir.display().to_string(),
            "aborted": aborted,
        }),
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(&bot.id, &finished_at, status, ok_count, total - ok_count, err_msg.as_deref())?;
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
            ok_count,
            total - ok_count,
            total > 0 && ok_count == 0,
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
        focus_count: ok_count,
        secondary_count: total - ok_count,
        all_sources_failed: total > 0 && ok_count == 0,
        output,
        digest: None,
        deliveries,
        error: err_msg,
    })
}
