use crate::bots::{build_http_client, effective_settings_for_bot};
use crate::config::{beijing_now, format_beijing_sec, resolve_window, AppSettings, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRecord, BotRunOutput, BotRunRecord, SourceRecord};
use crate::notifiers::deliver_digest_for_bot;
use crate::pipeline::{assemble_digest_scoped, collect_all_sources, BotRunOptions};
use anyhow::Result;
use std::collections::HashSet;
use std::sync::Arc;

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    global: &AppSettings,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let vp = bot.config.vuln_params();
    let mut settings = effective_settings_for_bot(global, bot);
    settings.lookback_hours = vp.lookback_hours.max(1);
    settings.all_high = vp.all_high;
    if !vp.github_token.trim().is_empty() {
        settings.github_token = vp.github_token.clone();
    }
    if !vp.nvd_api_key.trim().is_empty() {
        settings.nvd_api_key = vp.nvd_api_key.clone();
    }

    let lookback_hours = opts.lookback_hours.unwrap_or(settings.lookback_hours).max(1);
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let (digest_date, window_start, window_end) = resolve_window(
        opts.date.as_deref(),
        now,
        lookback_hours,
        global.schedule_hour,
        global.schedule_minute,
    )?;

    let http = Arc::new(build_http_client(&settings)?);
    let all_sources = db.list_sources(false)?;
    let source_filter: Option<HashSet<String>> = if vp.source_ids.is_empty() {
        None
    } else {
        Some(vp.source_ids.iter().cloned().collect())
    };

    let targets: Vec<SourceRecord> = all_sources
        .into_iter()
        .filter(|s| {
            s.enabled
                && match &source_filter {
                    Some(f) => f.contains(&s.id),
                    None => true,
                }
        })
        .collect();

    let lookback_days = ((lookback_hours + 23) / 24).max(1);
    let mut source_stats = collect_all_sources(
        db,
        &targets,
        &settings,
        &http,
        &paths.data_dir,
        now,
        window_start,
        lookback_days,
    )
    .await;
    source_stats.sort_by(|a, b| a.source_id.cmp(&b.source_id));

    let any_enabled = !targets.is_empty();
    let any_succeeded = source_stats.iter().any(|s| s.status == "ok");
    let any_failed = source_stats.iter().any(|s| s.status == "failed");
    let all_sources_failed = any_enabled && !any_succeeded;

    let scoped_sources: Option<Vec<String>> = if vp.source_ids.is_empty() {
        None
    } else {
        Some(vp.source_ids.clone())
    };
    let resolved_prompt = crate::bots::resolve_prompt(global, bot, crate::config::PURPOSE_SUMMARY);
    let prompt_override = resolved_prompt.as_deref();

    let digest = assemble_digest_scoped(
        db,
        paths,
        &settings,
        &http,
        digest_date.clone(),
        window_start,
        window_end,
        opts.all_high.unwrap_or(vp.all_high),
        opts.include_backfill.unwrap_or(vp.include_backfill),
        opts.dry_run,
        false,
        scoped_sources.as_deref(),
        Some(&bot.name),
        prompt_override,
        source_stats,
        all_sources_failed,
    )
    .await?;

    let deliveries = if opts.deliver {
        deliver_digest_for_bot(
            &digest,
            &settings,
            db,
            &http,
            &paths.reports_dir,
            Some(&bot.id),
            None,
            opts.dry_run,
        )
        .await?
    } else {
        Vec::new()
    };

    let finished_at = format_beijing_sec(beijing_now());
    let status = if all_sources_failed {
        "failed"
    } else if any_failed {
        "partial"
    } else {
        "ok"
    };
    let run_error = if all_sources_failed {
        Some("该 Bot 配置的已启用漏洞信源全部抓取失败".to_string())
    } else {
        None
    };

    let focus_count = digest.items.len();
    let secondary_count = digest.secondary_items.len();
    let output = BotRunOutput {
        kind: "vuln_radar".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: format!("重点高危 {focus_count} 条 · 次要 {secondary_count} 条"),
        item_count: focus_count,
        markdown: digest.markdown.clone(),
        payload: serde_json::to_value(&digest)?,
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(
            &bot.id,
            &finished_at,
            status,
            focus_count,
            secondary_count,
            run_error.as_deref(),
        )?;
        db.save_bot_run(
            &bot.id,
            opts.schedule_id.as_deref(),
            &opts.trigger_type,
            &started_at,
            &finished_at,
            status,
            &digest_date,
            &digest.window_start,
            &digest.window_end,
            focus_count,
            secondary_count,
            all_sources_failed,
            &output,
            &deliveries,
            run_error.as_deref(),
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
        finished_at,
        status: status.to_string(),
        digest_date,
        window_start: digest.window_start.clone(),
        window_end: digest.window_end.clone(),
        focus_count,
        secondary_count,
        all_sources_failed,
        output,
        digest: Some(digest),
        deliveries,
        error: run_error,
        parent_run_id: None,
        parent_bot_id: None,
        root_run_id: None,
        chain_depth: 0,
    })
}
