use std::sync::OnceLock;

use anyhow::Result;
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde_json::json;

use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};
use crate::normalize::extract_cve_ids;

fn high_risk_kw_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(critical|high|rce|remote code execution|0-day|zero-day|actively exploited)\b|严重|高危|远程代码执行|在野利用").unwrap()
    })
}

fn critical_kw_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(critical|rce|remote code execution)\b|严重|超危").unwrap())
}

fn html_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap())
}

#[derive(Default)]
struct FeedDraft {
    title: String,
    link: String,
    guid: String,
    pub_date: String,
    desc: String,
}

fn local_name(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or(&s).to_lowercase()
}

pub fn parse_rss_or_atom(source_id: &str, xml_text: &str, high_risk_only: bool) -> Vec<RawVulnItem> {
    let mut reader = Reader::from_str(xml_text);
    reader.config_mut().trim_text(true);

    let mut drafts: Vec<FeedDraft> = Vec::new();
    let mut current: Option<FeedDraft> = None;
    let mut active_tag: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "item" || tag == "entry" {
                    current = Some(FeedDraft::default());
                    active_tag = None;
                } else if let Some(draft) = current.as_mut() {
                    if tag == "link" {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"href" {
                                if let Ok(v) = attr.unescape_value() {
                                    if draft.link.is_empty() {
                                        draft.link = v.into_owned();
                                    }
                                }
                            }
                        }
                    }
                    active_tag = Some(tag);
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = local_name(e.name().as_ref());
                if let Some(draft) = current.as_mut() {
                    if tag == "link" {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"href" {
                                if let Ok(v) = attr.unescape_value() {
                                    if draft.link.is_empty() {
                                        draft.link = v.into_owned();
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(e)) => {
                if let (Some(draft), Some(tag)) = (current.as_mut(), active_tag.as_deref()) {
                    let val = e.unescape().map(|c| c.into_owned()).unwrap_or_default();
                    push_tag_text(draft, tag, &val);
                }
            }
            Ok(Event::CData(e)) => {
                if let (Some(draft), Some(tag)) = (current.as_mut(), active_tag.as_deref()) {
                    let val = String::from_utf8_lossy(e.as_ref()).into_owned();
                    push_tag_text(draft, tag, &val);
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_name(e.name().as_ref());
                if tag == "item" || tag == "entry" {
                    if let Some(d) = current.take() {
                        drafts.push(d);
                    }
                }
                active_tag = None;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }

    let mut items = Vec::new();
    for d in drafts {
        let title = d.title.trim().to_string();
        let link = d.link.trim().to_string();
        if title.is_empty() || link.is_empty() {
            continue;
        }
        let desc = html_tag_re().replace_all(&d.desc, " ").replace('\n', " ").trim().to_string();
        let combined = format!("{title}\n{desc}");
        let cves = extract_cve_ids(&combined);
        let has_high_kw = high_risk_kw_re().is_match(&combined);
        if high_risk_only && !has_high_kw && cves.is_empty() {
            continue;
        }
        let sev = if critical_kw_re().is_match(&combined) {
            "CRITICAL"
        } else if has_high_kw {
            "HIGH"
        } else {
            "MEDIUM"
        }
        .to_string();
        let guid = if d.guid.trim().is_empty() {
            link.clone()
        } else {
            d.guid.trim().to_string()
        };
        let pub_date = if d.pub_date.trim().is_empty() {
            None
        } else {
            Some(d.pub_date.trim().to_string())
        };
        items.push(RawVulnItem {
            source_id: source_id.to_string(),
            source_item_id: guid.clone(),
            title: title.clone(),
            url: link.clone(),
            cve_ids: cves,
            aliases: vec![],
            severity: sev,
            cvss_score: None,
            is_kev: false,
            affected_products: vec![],
            disclosed_at: pub_date.clone(),
            summary: desc.chars().take(1000).collect(),
            raw: json!({ "guid": guid, "title": title, "link": link, "published": pub_date }),
        });
    }
    items
}

fn push_tag_text(draft: &mut FeedDraft, tag: &str, val: &str) {
    match tag {
        "title" => draft.title.push_str(val),
        "link" => draft.link.push_str(val),
        "guid" | "id" => draft.guid.push_str(val),
        "pubdate" | "published" | "updated" => {
            if draft.pub_date.is_empty() {
                draft.pub_date.push_str(val);
            }
        }
        "description" | "summary" | "content" => draft.desc.push_str(val),
        _ => {}
    }
}

pub async fn collect(source: &SourceConfig, http: &HttpClient, cursor: Option<String>) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    let url = source
        .config
        .get("url")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("RSS source {} missing config.url", source.id))?;
    let xml = http.get_text(&url, &[]).await?;
    let high_risk_only = source.config.get("high_risk_only").and_then(|v| v.as_bool()).unwrap_or(true);
    Ok((parse_rss_or_atom(&source.id, &xml, high_risk_only), cursor))
}
