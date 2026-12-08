use crate::bots::{build_http_client, effective_settings_for_bot, sha256_hex};
use crate::config::{beijing_now, beijing_today_str, format_beijing_sec, AppSettings, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRecord, BotRunOutput, BotRunRecord};
use crate::notifiers::deliver_markdown_for_bot;
use crate::pipeline::BotRunOptions;
use anyhow::Result;
use serde_json::json;

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    global: &AppSettings,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let ap = bot.config.ai_brief_params();
    let settings = effective_settings_for_bot(global, bot);
    let http = build_http_client(&settings)?;
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));

    let mut fetched_refs = Vec::new();
    let max_chars = ap.max_context_chars.max(500);
    for url in &ap.reference_urls {
        let u = url.trim();
        if u.is_empty() {
            continue;
        }
        match http.get_text(u, &[]).await {
            Ok(txt) => {
                let snippet: String = strip_html(&txt).chars().take(max_chars).collect();
                fetched_refs.push(json!({ "url": u, "ok": true, "snippet": snippet }));
            }
            Err(err) => {
                fetched_refs.push(json!({ "url": u, "ok": false, "error": err.to_string() }));
            }
        }
    }

    let instruction = if ap.instruction.trim().is_empty() {
        bot.description.clone()
    } else {
        ap.instruction.clone()
    };

    let mut status = "ok";
    let mut err_msg: Option<String> = None;

    let body_md = if settings.llm_enabled && !settings.llm_api_key.trim().is_empty() {
        let system_prompt = if bot.config.prompt_override.trim().is_empty() {
            "你是一个精准的自动化简报助手，请根据任务说明与参考材料输出条理清晰的中文 Markdown 报告。"
        } else {
            bot.config.prompt_override.as_str()
        };
        let context_text = serde_json::to_string_pretty(&fetched_refs).unwrap_or_default();
        let user_msg = format!(
            "日期：{digest_date}\n任务说明：{instruction}\n\n参考资料：\n{context_text}"
        );
        let endpoint = format!(
            "{}/chat/completions",
            settings.llm_base_url.trim_end_matches('/')
        );
        let auth = format!("Bearer {}", settings.llm_api_key.trim());
        let payload = json!({
            "model": settings.llm_model,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": user_msg }
            ]
        });
        match http
            .post_json(
                &endpoint,
                &payload,
                &[("Authorization", auth.as_str())],
                Some(settings.llm_timeout_seconds),
            )
            .await
        {
            Ok(resp) => resp
                .pointer("/choices/0/message/content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            Err(e) => {
                status = "partial";
                err_msg = Some(format!("LLM 调用失败: {e}"));
                format!("> LLM 调用失败 ({e})，以下展示原始任务与参考资料快照。\n\n## 任务说明\n\n{instruction}\n")
            }
        }
    } else {
        format!(
            "> 当前未开启 LLM API Key，以下为简报任务与参考网页抓取预览。\n\n## 任务说明\n\n{instruction}\n\n## 参考资料抓取 ({} 条)\n\n{}",
            fetched_refs.len(),
            fetched_refs
                .iter()
                .map(|r| format!("- {} ({})", r["url"].as_str().unwrap_or(""), if r["ok"].as_bool() == Some(true) { "已抓取" } else { "失败" }))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };

    let md = format!("# {} ({digest_date})\n\n{}", bot.name, body_md);
    let summary_line = format!("AI 简报生成 ({} 条参考资料)", fetched_refs.len());
    let content_hash = sha256_hex(&md);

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

    let finished_at = format_beijing_sec(beijing_now());
    let output = BotRunOutput {
        kind: "ai_brief".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: summary_line,
        item_count: 1,
        markdown: md,
        payload: json!({
            "instruction": instruction,
            "references": fetched_refs,
        }),
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(&bot.id, &finished_at, status, 1, 0, err_msg.as_deref())?;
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
            1,
            0,
            false,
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
        finished_at: finished_at.clone(),
        status: status.to_string(),
        digest_date,
        window_start: started_at,
        window_end: finished_at,
        focus_count: 1,
        secondary_count: 0,
        all_sources_failed: false,
        output,
        digest: None,
        deliveries,
        error: err_msg,
    })
}

fn strip_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(6000));
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
