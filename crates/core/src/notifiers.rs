use crate::config::{beijing_now, format_beijing_sec, AppSettings};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{DailyDigest, DeliveryResult};
use serde_json::{json, Value};
use std::path::Path;

pub async fn deliver_digest(
    digest: &DailyDigest,
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    reports_dir: &Path,
    channels_override: Option<&[String]>,
    dry_run: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    deliver_digest_for_bot(
        digest,
        settings,
        db,
        http,
        reports_dir,
        None,
        channels_override,
        dry_run,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn deliver_digest_for_bot(
    digest: &DailyDigest,
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    reports_dir: &Path,
    bot_id: Option<&str>,
    channels_override: Option<&[String]>,
    dry_run: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    let channels: Vec<String> = match channels_override {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ if !settings.notify_channels.is_empty() => settings.notify_channels.clone(),
        _ => vec!["file".to_string()],
    };

    let mut results = Vec::new();
    let now_iso = format_beijing_sec(beijing_now());
    let scope_key = |ch: &str| match bot_id {
        Some(bid) if !bid.is_empty() => format!("{bid}:{ch}"),
        _ => ch.to_string(),
    };

    for raw_ch in channels {
        let ch = raw_ch.trim().to_ascii_lowercase();
        if ch.is_empty() {
            continue;
        }
        let delivery_channel_key = scope_key(&ch);

        if ch == "file" {
            let target_dir = match bot_id {
                Some(bid) if !bid.is_empty() => reports_dir.join(bid),
                _ => reports_dir.to_path_buf(),
            };
            let file_path = target_dir.join(format!("{}.md", digest.digest_date));
            if dry_run {
                results.push(DeliveryResult {
                    channel_id: "file".to_string(),
                    status: "preview".to_string(),
                    detail: format!("would write {}", file_path.display()),
                });
                continue;
            }
            if let Some(parent) = file_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&file_path, &digest.markdown)?;
            let detail = format!("saved {}", file_path.display());
            db.record_delivery(
                &digest.digest_date,
                &delivery_channel_key,
                "sent",
                &digest.content_hash,
                &detail,
                None,
                &now_iso,
            )?;
            results.push(DeliveryResult {
                channel_id: "file".to_string(),
                status: "sent".to_string(),
                detail,
            });
            continue;
        }

        if !settings.notify_enabled && !dry_run {
            results.push(DeliveryResult {
                channel_id: ch,
                status: "disabled".to_string(),
                detail: "notify_enabled is false (set notify_enabled=true to send webhooks)"
                    .to_string(),
            });
            continue;
        }

        if !dry_run && db.has_sent_delivery(&digest.digest_date, &delivery_channel_key)? {
            results.push(DeliveryResult {
                channel_id: ch,
                status: "skipped_duplicate".to_string(),
                detail: format!("already sent for {}", digest.digest_date),
            });
            continue;
        }

        let webhook_url = match ch.as_str() {
            "feishu" => settings.webhook_feishu.trim(),
            "dingtalk" => settings.webhook_dingtalk.trim(),
            "wecom" => settings.webhook_wecom.trim(),
            "generic" => settings.webhook_generic.trim(),
            _ => "",
        };

        if webhook_url.is_empty() {
            results.push(DeliveryResult {
                channel_id: ch.clone(),
                status: "disabled".to_string(),
                detail: format!("webhook URL for '{ch}' is not configured"),
            });
            continue;
        }

        let payload = build_webhook_payload(&ch, digest);
        let preview = serde_json::to_string(&payload).unwrap_or_default();

        if dry_run {
            results.push(DeliveryResult {
                channel_id: ch,
                status: "preview".to_string(),
                detail: preview.chars().take(240).collect(),
            });
            continue;
        }

        match http.post_json(webhook_url, &payload, &[], None).await {
            Ok(_) => {
                db.record_delivery(
                    &digest.digest_date,
                    &delivery_channel_key,
                    "sent",
                    &digest.content_hash,
                    &preview,
                    None,
                    &now_iso,
                )?;
                results.push(DeliveryResult {
                    channel_id: ch,
                    status: "sent".to_string(),
                    detail: "delivered".to_string(),
                });
            }
            Err(err) => {
                let err_str = err.to_string();
                let _ = db.record_delivery(
                    &digest.digest_date,
                    &delivery_channel_key,
                    "failed",
                    &digest.content_hash,
                    &preview,
                    Some(&err_str),
                    &now_iso,
                );
                results.push(DeliveryResult {
                    channel_id: ch,
                    status: "failed".to_string(),
                    detail: err_str,
                });
            }
        }
    }

    Ok(results)
}

#[allow(clippy::too_many_arguments)]
pub async fn deliver_markdown_for_bot(
    title: &str,
    digest_date: &str,
    summary_line: &str,
    markdown: &str,
    content_hash: &str,
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    reports_dir: &Path,
    bot_id: &str,
    dry_run: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    deliver_markdown(
        title, digest_date, summary_line, markdown, content_hash, settings, db, http,
        reports_dir, bot_id, dry_run, true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn deliver_markdown(
    title: &str,
    digest_date: &str,
    summary_line: &str,
    markdown: &str,
    content_hash: &str,
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    reports_dir: &Path,
    bot_id: &str,
    dry_run: bool,
    daily_webhook_dedupe: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    let channels: Vec<String> = if settings.notify_channels.is_empty() {
        vec!["file".to_string()]
    } else {
        settings.notify_channels.clone()
    };

    let mut results = Vec::new();
    let now_iso = format_beijing_sec(beijing_now());

    for raw_ch in channels {
        let ch = raw_ch.trim().to_ascii_lowercase();
        if ch.is_empty() {
            continue;
        }
        let delivery_channel_key = format!("{bot_id}:{ch}");

        if ch == "file" {
            let file_path = reports_dir.join(bot_id).join(format!("{digest_date}.md"));
            if dry_run {
                results.push(DeliveryResult {
                    channel_id: "file".to_string(),
                    status: "preview".to_string(),
                    detail: format!("would write {}", file_path.display()),
                });
                continue;
            }
            if let Some(parent) = file_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&file_path, markdown)?;
            let detail = format!("saved {}", file_path.display());
            db.record_delivery(
                digest_date,
                &delivery_channel_key,
                "sent",
                content_hash,
                &detail,
                None,
                &now_iso,
            )?;
            results.push(DeliveryResult {
                channel_id: "file".to_string(),
                status: "sent".to_string(),
                detail,
            });
            continue;
        }

        if !settings.notify_enabled && !dry_run {
            results.push(DeliveryResult {
                channel_id: ch,
                status: "disabled".to_string(),
                detail: "notify_enabled is false".to_string(),
            });
            continue;
        }

        if daily_webhook_dedupe && !dry_run && db.has_sent_delivery(digest_date, &delivery_channel_key)? {
            results.push(DeliveryResult {
                channel_id: ch,
                status: "skipped_duplicate".to_string(),
                detail: format!("already sent for {digest_date}"),
            });
            continue;
        }

        let webhook_url = match ch.as_str() {
            "feishu" => settings.webhook_feishu.trim(),
            "dingtalk" => settings.webhook_dingtalk.trim(),
            "wecom" => settings.webhook_wecom.trim(),
            "generic" => settings.webhook_generic.trim(),
            _ => "",
        };

        if webhook_url.is_empty() {
            results.push(DeliveryResult {
                channel_id: ch.clone(),
                status: "disabled".to_string(),
                detail: format!("webhook URL for '{ch}' is not configured"),
            });
            continue;
        }

        let compact = format!("{title} ({digest_date})\n{summary_line}");
        let payload = match ch.as_str() {
            "feishu" => json!({ "msg_type": "text", "content": { "text": compact } }),
            "dingtalk" => json!({ "msgtype": "markdown", "markdown": { "title": title, "text": markdown } }),
            "wecom" => json!({ "msgtype": "markdown", "markdown": { "content": compact } }),
            _ => json!({ "bot_id": bot_id, "digest_date": digest_date, "title": title, "summary": summary_line, "markdown": markdown }),
        };
        let preview = serde_json::to_string(&payload).unwrap_or_default();

        if dry_run {
            results.push(DeliveryResult {
                channel_id: ch,
                status: "preview".to_string(),
                detail: preview.chars().take(240).collect(),
            });
            continue;
        }

        match http.post_json(webhook_url, &payload, &[], None).await {
            Ok(_) => {
                db.record_delivery(
                    digest_date,
                    &delivery_channel_key,
                    "sent",
                    content_hash,
                    &preview,
                    None,
                    &now_iso,
                )?;
                results.push(DeliveryResult {
                    channel_id: ch,
                    status: "sent".to_string(),
                    detail: "delivered".to_string(),
                });
            }
            Err(err) => {
                let err_str = err.to_string();
                let _ = db.record_delivery(
                    digest_date,
                    &delivery_channel_key,
                    "failed",
                    content_hash,
                    &preview,
                    Some(&err_str),
                    &now_iso,
                );
                results.push(DeliveryResult {
                    channel_id: ch,
                    status: "failed".to_string(),
                    detail: err_str,
                });
            }
        }
    }

    Ok(results)
}

pub fn build_webhook_payload(channel: &str, digest: &DailyDigest) -> Value {
    let brief_body = build_compact_message(digest);
    match channel {
        "feishu" => json!({
            "msg_type": "text",
            "content": { "text": brief_body }
        }),
        "dingtalk" => json!({
            "msgtype": "markdown",
            "markdown": {
                "title": format!("Vuln Radar 高危漏洞日报 ({})", digest.digest_date),
                "text": brief_body
            }
        }),
        "wecom" => json!({
            "msgtype": "markdown",
            "markdown": { "content": brief_body }
        }),
        _ => json!({
            "digest_date": digest.digest_date,
            "window_start": digest.window_start,
            "window_end": digest.window_end,
            "focus_count": digest.items.len(),
            "secondary_count": digest.secondary_items.len(),
            "all_sources_failed": digest.all_sources_failed,
            "markdown": digest.markdown,
        }),
    }
}

fn build_compact_message(digest: &DailyDigest) -> String {
    let mut lines = vec![
        format!("Vuln Radar 高危漏洞日报 ({})", digest.digest_date),
        format!("窗口: {} ~ {}", digest.window_start, digest.window_end),
        format!(
            "重点高危: {} 条 | 次要高危: {} 条",
            digest.items.len(),
            digest.secondary_items.len()
        ),
    ];
    if digest.all_sources_failed {
        lines.push("警告: 本次所有已启用信源均抓取失败，请排查网络或信源。".to_string());
    }
    for (idx, entry) in digest.items.iter().take(10).enumerate() {
        let v = &entry.vuln;
        let id = v.cve_id.as_deref().unwrap_or(v.canonical_key.as_str());
        let cvss = v
            .cvss_score
            .map(|c| format!(" CVSS {c:.1}"))
            .unwrap_or_default();
        lines.push(format!(
            "{}. [{}] {}{} - {}",
            idx + 1,
            v.severity,
            id,
            cvss,
            entry.summary.summary_zh
        ));
    }
    lines.join("\n")
}
