use crate::bots::{build_http_client, effective_settings_for_bot, sha256_hex};
use crate::config::{beijing_now, beijing_today_str, format_beijing_sec, AppSettings, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRecord, BotRunOutput, BotRunRecord, HttpMonitorTarget};
use crate::notifiers::deliver_markdown_for_bot;
use crate::pipeline::BotRunOptions;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;
use tokio::task::JoinSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpCheckResult {
    pub name: String,
    pub url: String,
    pub ok: bool,
    pub status_code: Option<u16>,
    pub latency_ms: i64,
    pub detail: String,
}

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    global: &AppSettings,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let hp = bot.config.http_monitor_params();
    let mut settings = effective_settings_for_bot(global, bot);
    settings.http_timeout_seconds = hp.timeout_seconds.max(3);
    let http = Arc::new(build_http_client(&settings)?);
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let now_str = started_at.clone();
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));

    let mut join_set = JoinSet::new();
    for (idx, t) in hp.targets.iter().cloned().enumerate() {
        let http_cl = Arc::clone(&http);
        join_set.spawn(async move { (idx, check_one(&http_cl, &t).await) });
    }

    let mut indexed = Vec::new();
    while let Some(res) = join_set.join_next().await {
        if let Ok(pair) = res {
            indexed.push(pair);
        }
    }
    indexed.sort_by_key(|(idx, _)| *idx);
    let checks: Vec<HttpCheckResult> = indexed.into_iter().map(|(_, r)| r).collect();

    let total = checks.len();
    let failed_count = checks.iter().filter(|c| !c.ok).count();
    let all_failed = total > 0 && failed_count == total;

    let mut md = format!("# {} ({digest_date})\n\n", bot.name);
    md.push_str(&format!("- 巡检时间: `{now_str}`\n"));
    md.push_str(&format!("- 检查目标: **{}** 项 | 异常: **{}** 项\n\n", total, failed_count));
    if checks.is_empty() {
        md.push_str("_尚未配置巡检目标 URL。_\n");
    } else {
        md.push_str("| 目标 | URL | 状态 | 状态码 | 耗时(ms) | 说明 |\n");
        md.push_str("| --- | --- | --- | ---: | ---: | --- |\n");
        for c in &checks {
            let st = if c.ok { "正常" } else { "异常" };
            let code = c.status_code.map(|x| x.to_string()).unwrap_or_else(|| "-".to_string());
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                c.name, c.url, st, code, c.latency_ms, c.detail
            ));
        }
    }

    let summary_line = format!("巡检 {total} 项，异常 {failed_count} 项");
    let content_hash = sha256_hex(&md);

    let should_notify_webhooks = !hp.notify_on_failure_only || failed_count > 0;
    let mut delivery_settings = settings.clone();
    if !should_notify_webhooks {
        delivery_settings.notify_enabled = false;
    }
    let deliveries = if opts.deliver {
        deliver_markdown_for_bot(
            &bot.name,
            &digest_date,
            &summary_line,
            &md,
            &content_hash,
            &delivery_settings,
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

    let finished_at = format_beijing_sec(beijing_now());
    let status = if all_failed {
        "failed"
    } else if failed_count > 0 {
        "partial"
    } else {
        "ok"
    };
    let err_msg = if failed_count > 0 {
        Some(format!("{failed_count}/{total} 个巡检目标异常"))
    } else {
        None
    };

    let output = BotRunOutput {
        kind: "http_monitor".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: summary_line,
        item_count: total,
        markdown: md,
        payload: json!({ "checks": checks }),
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(
            &bot.id,
            &finished_at,
            status,
            failed_count,
            total,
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
            failed_count,
            total,
            all_failed,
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
        started_at,
        finished_at: finished_at.clone(),
        status: status.to_string(),
        digest_date,
        window_start: now_str,
        window_end: finished_at,
        focus_count: failed_count,
        secondary_count: total,
        all_sources_failed: all_failed,
        output,
        digest: None,
        deliveries,
        error: err_msg,
    })
}

async fn check_one(http: &crate::http::HttpClient, t: &HttpMonitorTarget) -> HttpCheckResult {
    let url = t.url.trim().to_string();
    let name = if t.name.trim().is_empty() {
        url.clone()
    } else {
        t.name.trim().to_string()
    };
    let t0 = Instant::now();
    match http.get_text(&url, &[]).await {
        Ok(body) => {
            let latency_ms = t0.elapsed().as_millis() as i64;
            let kw = t.keyword.trim();
            if !kw.is_empty() && !body.contains(kw) {
                HttpCheckResult {
                    name,
                    url,
                    ok: false,
                    status_code: Some(200),
                    latency_ms,
                    detail: format!("未匹配关键字 '{kw}'"),
                }
            } else {
                HttpCheckResult {
                    name,
                    url,
                    ok: true,
                    status_code: Some(200),
                    latency_ms,
                    detail: "响应正常".to_string(),
                }
            }
        }
        Err(err) => HttpCheckResult {
            name,
            url,
            ok: false,
            status_code: None,
            latency_ms: t0.elapsed().as_millis() as i64,
            detail: err.to_string(),
        },
    }
}
