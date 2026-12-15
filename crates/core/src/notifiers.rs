use crate::config::{beijing_now, format_beijing_sec, AppSettings};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::DeliveryResult;
use serde_json::{json, Value};
use std::path::Path;
use tuitui_bot::{SendImTextOptions, ToTarget, TuituiBotClient};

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
        title,
        digest_date,
        summary_line,
        markdown,
        content_hash,
        settings,
        db,
        http,
        reports_dir,
        bot_id,
        dry_run,
        true,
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
        let ch = normalize_channel_id(&raw_ch);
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

        let is_tuitui_target = ch == "tuitui"
            || settings.delivery_targets.iter().any(|target| {
                target.id.trim().eq_ignore_ascii_case(&ch)
                    && target.channel.trim().eq_ignore_ascii_case("tuitui")
            });
        if is_tuitui_target {
            results.push(
                send_tuitui(
                    &ch,
                    title,
                    digest_date,
                    summary_line,
                    markdown,
                    content_hash,
                    settings,
                    db,
                    bot_id,
                    dry_run,
                    &now_iso,
                )
                .await?,
            );
            continue;
        }

        let (kind, webhook_url) = match resolve_webhook_ready(
            &ch,
            settings,
            db,
            digest_date,
            &delivery_channel_key,
            dry_run,
            daily_webhook_dedupe,
        )? {
            Ok(v) => v,
            Err(res) => {
                results.push(res);
                continue;
            }
        };

        let compact = format!("{title} ({digest_date})\n{summary_line}");
        let payload = match kind.as_str() {
            "feishu" => json!({ "msg_type": "text", "content": { "text": compact } }),
            "dingtalk" => {
                json!({ "msgtype": "markdown", "markdown": { "title": title, "text": markdown } })
            }
            "wecom" => json!({ "msgtype": "markdown", "markdown": { "content": compact } }),
            _ => {
                json!({ "bot_id": bot_id, "digest_date": digest_date, "title": title, "summary": summary_line, "markdown": markdown })
            }
        };
        results.push(
            post_and_record_webhook(
                http,
                db,
                &ch,
                &delivery_channel_key,
                digest_date,
                content_hash,
                &webhook_url,
                &payload,
                &now_iso,
                dry_run,
            )
            .await,
        );
    }

    Ok(results)
}

enum ResolvedWebhook<'a> {
    Target {
        name: &'a str,
        kind: &'a str,
        url: &'a str,
        enabled: bool,
    },
    Legacy {
        kind: &'a str,
        url: &'a str,
    },
}

fn normalize_channel_id(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "file" | "feishu" | "dingtalk" | "wecom" | "generic" | "tuitui" => lower,
        _ => trimmed.to_string(),
    }
}

async fn send_tuitui(
    channel_id: &str,
    title: &str,
    digest_date: &str,
    summary_line: &str,
    markdown: &str,
    content_hash: &str,
    settings: &AppSettings,
    db: &Database,
    bot_id: &str,
    dry_run: bool,
    now_iso: &str,
) -> anyhow::Result<DeliveryResult> {
    let key = format!("{bot_id}:{channel_id}");
    let target = settings
        .delivery_targets
        .iter()
        .find(|target| target.id.trim().eq_ignore_ascii_case(channel_id) || target.channel.eq_ignore_ascii_case(channel_id));
    let Some(target) = target else {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: "未配置推推投递目标".to_string(),
        });
    };
    if !target.enabled && !dry_run {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: format!("投递目标「{}」已暂停", target.name),
        });
    }
    if target.app_id.trim().is_empty() || target.app_secret.trim().is_empty() || target.target.trim().is_empty() {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: "推推目标缺少 App ID、App Secret 或接收目标".to_string(),
        });
    }
    let text = format!("{title} ({digest_date})\n\n{summary_line}\n\n{markdown}");
    if dry_run {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "preview".to_string(),
            detail: format!("would send to {}", target.target),
        });
    }
    let to = match target.target_kind.trim().to_ascii_lowercase().as_str() {
        "uid" => ToTarget::uid(target.target.trim())?,
        "group" => ToTarget::group(target.target.trim())?,
        _ => ToTarget::account(target.target.trim())?,
    };
    let client = TuituiBotClient::new(target.app_id.trim(), target.app_secret.trim());
    let detail = match client.im().send_text(SendImTextOptions::new(to, text)).await {
        Ok(_) => {
            db.record_delivery(digest_date, &key, "sent", content_hash, "tuitui delivered", None, now_iso)?;
            "delivered".to_string()
        }
        Err(err) => {
            let detail = crate::privacy::text(&err.to_string());
            db.record_delivery(digest_date, &key, "failed", content_hash, "tuitui failed", Some(&detail), now_iso)?;
            return Ok(DeliveryResult { channel_id: channel_id.to_string(), status: "failed".to_string(), detail });
        }
    };
    Ok(DeliveryResult { channel_id: channel_id.to_string(), status: "sent".to_string(), detail })
}

fn resolve_webhook_channel<'a>(ch: &str, settings: &'a AppSettings) -> Option<ResolvedWebhook<'a>> {
    if let Some(target) = settings
        .delivery_targets
        .iter()
        .find(|t| !t.id.trim().is_empty() && t.id.trim().eq_ignore_ascii_case(ch))
    {
        return Some(ResolvedWebhook::Target {
            name: target.name.trim(),
            kind: target.channel.trim(),
            url: target.url.trim(),
            enabled: target.enabled,
        });
    }
    match ch.to_ascii_lowercase().as_str() {
        "feishu" => Some(ResolvedWebhook::Legacy {
            kind: "feishu",
            url: settings.webhook_feishu.trim(),
        }),
        "dingtalk" => Some(ResolvedWebhook::Legacy {
            kind: "dingtalk",
            url: settings.webhook_dingtalk.trim(),
        }),
        "wecom" => Some(ResolvedWebhook::Legacy {
            kind: "wecom",
            url: settings.webhook_wecom.trim(),
        }),
        "generic" => Some(ResolvedWebhook::Legacy {
            kind: "generic",
            url: settings.webhook_generic.trim(),
        }),
        _ => None,
    }
}

fn resolve_webhook_ready(
    ch: &str,
    settings: &AppSettings,
    db: &Database,
    digest_date: &str,
    delivery_channel_key: &str,
    dry_run: bool,
    daily_dedupe: bool,
) -> anyhow::Result<Result<(String, String), DeliveryResult>> {
    let resolved = match resolve_webhook_channel(ch, settings) {
        Some(r) => r,
        None => {
            return Ok(Err(DeliveryResult {
                channel_id: ch.to_string(),
                status: "disabled".to_string(),
                detail: format!("投递目标 '{ch}' 不存在或已删除"),
            }));
        }
    };

    match resolved {
        ResolvedWebhook::Target { name, enabled, .. } if !enabled && !dry_run => {
            let label = if name.is_empty() { ch } else { name };
            return Ok(Err(DeliveryResult {
                channel_id: ch.to_string(),
                status: "disabled".to_string(),
                detail: format!("投递目标「{label}」已暂停"),
            }));
        }
        ResolvedWebhook::Legacy { .. } if !settings.notify_enabled && !dry_run => {
            return Ok(Err(DeliveryResult {
                channel_id: ch.to_string(),
                status: "disabled".to_string(),
                detail: "notify_enabled is false".to_string(),
            }));
        }
        _ => {}
    }

    if daily_dedupe && !dry_run && db.has_sent_delivery(digest_date, delivery_channel_key)? {
        return Ok(Err(DeliveryResult {
            channel_id: ch.to_string(),
            status: "skipped_duplicate".to_string(),
            detail: format!("already sent for {digest_date}"),
        }));
    }

    let (kind, url, target_label) = match resolved {
        ResolvedWebhook::Target {
            name, kind, url, ..
        } => (
            kind.to_ascii_lowercase(),
            url.to_string(),
            Some(if name.is_empty() { ch } else { name }),
        ),
        ResolvedWebhook::Legacy { kind, url } => (kind.to_string(), url.to_string(), None),
    };

    if url.is_empty() {
        let detail = match target_label {
            Some(label) => format!("投递目标「{label}」未配置 Webhook URL"),
            None => format!("webhook URL for '{ch}' is not configured"),
        };
        return Ok(Err(DeliveryResult {
            channel_id: ch.to_string(),
            status: "disabled".to_string(),
            detail,
        }));
    }

    Ok(Ok((kind, url)))
}

#[allow(clippy::too_many_arguments)]
async fn post_and_record_webhook(
    http: &HttpClient,
    db: &Database,
    channel_id: &str,
    delivery_channel_key: &str,
    digest_date: &str,
    content_hash: &str,
    webhook_url: &str,
    payload: &Value,
    now_iso: &str,
    dry_run: bool,
) -> DeliveryResult {
    let preview = serde_json::to_string(payload).unwrap_or_default();
    if dry_run {
        return DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "preview".to_string(),
            detail: preview.chars().take(240).collect(),
        };
    }

    match http.post_json(webhook_url, payload, &[], None).await {
        Ok(_) => {
            let _ = db.record_delivery(
                digest_date,
                delivery_channel_key,
                "sent",
                content_hash,
                &preview,
                None,
                now_iso,
            );
            DeliveryResult {
                channel_id: channel_id.to_string(),
                status: "sent".to_string(),
                detail: "delivered".to_string(),
            }
        }
        Err(err) => {
            let err_str = err.to_string();
            let _ = db.record_delivery(
                digest_date,
                delivery_channel_key,
                "failed",
                content_hash,
                &preview,
                Some(&err_str),
                now_iso,
            );
            DeliveryResult {
                channel_id: channel_id.to_string(),
                status: "failed".to_string(),
                detail: err_str,
            }
        }
    }
}
