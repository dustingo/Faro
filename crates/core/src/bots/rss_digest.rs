use crate::bots::{build_http_client, effective_settings_for_bot, sha256_hex};
use crate::config::{beijing_now, beijing_today_str, format_beijing_sec, AppSettings, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRecord, BotRunOutput, BotRunRecord};
use crate::normalize::parse_beijing_date_with_precision;
use crate::notifiers::deliver_markdown_for_bot;
use crate::pipeline::BotRunOptions;
use anyhow::Result;
use chrono::Duration;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RssArticle {
    pub title: String,
    pub link: String,
    pub published_at: String,
    pub source_url: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedStat {
    pub url: String,
    pub status: String,
    pub count: usize,
    pub error: Option<String>,
}

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    global: &AppSettings,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let rp = bot.config.rss_params();
    let settings = effective_settings_for_bot(global, bot);
    let http = build_http_client(&settings)?;
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let digest_date = opts
        .date
        .clone()
        .unwrap_or_else(|| beijing_today_str(now));
    let lookback_hours = opts.lookback_hours.unwrap_or(rp.lookback_hours).max(1);
    let cutoff = now - Duration::hours(lookback_hours);
    let window_start = format_beijing_sec(cutoff);
    let window_end = format_beijing_sec(now);

    let mut articles: Vec<RssArticle> = Vec::new();
    let mut feed_stats: Vec<FeedStat> = Vec::new();
    let kw_lower: Vec<String> = rp
        .keywords
        .iter()
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| !k.is_empty())
        .collect();

    for url in &rp.feed_urls {
        let u = url.trim();
        if u.is_empty() {
            continue;
        }
        match http.get_text(u, &[]).await {
            Ok(xml) => {
                let parsed = parse_feed_xml(&xml, u);
                let mut matched = 0usize;
                for art in parsed {
                    let in_window = if art.published_at.is_empty() {
                        true
                    } else {
                        match parse_beijing_date_with_precision(Some(&art.published_at), "+00:00")
                            .0
                        {
                            Some(dt) => dt >= cutoff && dt <= now,
                            None => true,
                        }
                    };
                    if !in_window {
                        continue;
                    }
                    if !kw_lower.is_empty() {
                        let hay = format!("{} {}", art.title, art.summary).to_ascii_lowercase();
                        if !kw_lower.iter().any(|k| hay.contains(k)) {
                            continue;
                        }
                    }
                    matched += 1;
                    articles.push(art);
                }
                feed_stats.push(FeedStat {
                    url: u.to_string(),
                    status: "ok".to_string(),
                    count: matched,
                    error: None,
                });
            }
            Err(err) => {
                feed_stats.push(FeedStat {
                    url: u.to_string(),
                    status: "failed".to_string(),
                    count: 0,
                    error: Some(err.to_string()),
                });
            }
        }
    }

    articles.truncate(rp.max_items.max(1));

    let all_failed = !feed_stats.is_empty() && feed_stats.iter().all(|f| f.status == "failed");
    let any_failed = feed_stats.iter().any(|f| f.status == "failed");

    let mut md = format!("# {} ({digest_date})\n\n", bot.name);
    md.push_str(&format!(
        "- 时间窗口: `{window_start}` 至 `{window_end}` (过去 {}H)\n",
        lookback_hours
    ));
    md.push_str(&format!("- 命中订阅条目: **{}** 条\n\n", articles.len()));
    if all_failed {
        md.push_str("> 告警：所有订阅源均拉取失败。\n\n");
    }
    for (idx, a) in articles.iter().enumerate() {
        md.push_str(&format!("### {}. [{}]({})\n\n", idx + 1, a.title, a.link));
        if !a.published_at.is_empty() {
            md.push_str(&format!("- 发布时间: `{}`\n", a.published_at));
        }
        if !a.summary.is_empty() {
            md.push_str(&format!("- 摘要: {}\n", a.summary));
        }
        md.push('\n');
    }

    let summary_line = format!(
        "拉取 {} 个订阅源，命中 {} 条资讯",
        feed_stats.len(),
        articles.len()
    );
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
    let status = if all_failed {
        "failed"
    } else if any_failed {
        "partial"
    } else {
        "ok"
    };
    let err_msg = if all_failed {
        Some("所有 RSS 订阅源拉取失败".to_string())
    } else {
        None
    };

    let payload = json!({
        "articles": articles,
        "feed_stats": feed_stats,
        "window_start": window_start,
        "window_end": window_end,
    });
    let item_count = articles.len();
    let output = BotRunOutput {
        kind: "rss_digest".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: summary_line,
        item_count,
        markdown: md,
        payload,
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(&bot.id, &finished_at, status, item_count, 0, err_msg.as_deref())?;
        db.save_bot_run(
            &bot.id,
            opts.schedule_id.as_deref(),
            &opts.trigger_type,
            &started_at,
            &finished_at,
            status,
            &digest_date,
            &window_start,
            &window_end,
            item_count,
            0,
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
        finished_at,
        status: status.to_string(),
        digest_date,
        window_start,
        window_end,
        focus_count: item_count,
        secondary_count: 0,
        all_sources_failed: all_failed,
        output,
        digest: None,
        deliveries,
        error: err_msg,
        parent_run_id: None,
        parent_bot_id: None,
        root_run_id: None,
        chain_depth: 0,
    })
}

fn parse_feed_xml(xml: &str, source_url: &str) -> Vec<RssArticle> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut in_entry = false;
    let mut current_tag = String::new();
    let mut title = String::new();
    let mut link = String::new();
    let mut published = String::new();
    let mut summary = String::new();
    let mut items = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_lowercase();
                if name == "item" || name == "entry" {
                    in_entry = true;
                    title.clear();
                    link.clear();
                    published.clear();
                    summary.clear();
                } else if in_entry {
                    if name == "link" {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"href" {
                                link = String::from_utf8_lossy(&attr.value).to_string();
                            }
                        }
                    }
                    current_tag = name;
                }
            }
            Ok(Event::Empty(e)) if in_entry => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_lowercase();
                if name == "link" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"href" {
                            link = String::from_utf8_lossy(&attr.value).to_string();
                        }
                    }
                }
            }
            Ok(Event::Text(e)) if in_entry => {
                let txt = e.unescape().map(|s| s.to_string()).unwrap_or_default();
                match current_tag.as_str() {
                    "title" if title.is_empty() => title = txt,
                    "link" if link.is_empty() => link = txt,
                    "pubdate" | "published" | "updated" | "date" if published.is_empty() => {
                        published = txt
                    }
                    "description" | "summary" | "content" if summary.is_empty() => {
                        summary = strip_html_compact(&txt, 280)
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_lowercase();
                if name == "item" || name == "entry" {
                    if !title.is_empty() {
                        items.push(RssArticle {
                            title: title.trim().to_string(),
                            link: link.trim().to_string(),
                            published_at: published.trim().to_string(),
                            source_url: source_url.to_string(),
                            summary: summary.trim().to_string(),
                        });
                    }
                    in_entry = false;
                }
                current_tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    items
}

fn strip_html_compact(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let clean: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() > max_chars {
        let prefix: String = clean.chars().take(max_chars - 1).collect();
        format!("{prefix}…")
    } else {
        clean
    }
}
