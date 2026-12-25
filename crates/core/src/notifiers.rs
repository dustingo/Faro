use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{json, Value};
use tuitui_bot::{
    SendImTextOptions, ToTarget, TuituiBotClient, TuituiInteractiveAction, TuituiInteractiveBody,
    TuituiInteractiveBusiness, TuituiInteractiveBusinessData, TuituiInteractiveField,
    TuituiInteractiveFooter, TuituiInteractiveHead, TuituiOutboundInteractiveMessage,
};

use crate::config::{format_local_sec, local_now, AppSettings};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{DeliveryResult, Finding, Severity};

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub severity: Severity, pub title: String, pub subject: String,
    pub summary: String, pub url: Option<String>, pub observed_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NotificationMessage {
    pub bot_id: String, pub bot_name: String, pub digest_date: String, pub sent_at: String,
    pub summary_line: String, pub highest_severity: Severity, pub items: Vec<NotificationItem>,
    pub markdown: String, pub is_normal_report: bool,
}

#[derive(Clone, Copy)]
struct SeverityStyle {
    emoji: &'static str, label: &'static str, feishu: &'static str,
    tuitui_bg: &'static str, wecom: &'static str, discord: u32,
}

const NORMAL_STYLE: SeverityStyle = SeverityStyle {
    emoji: "✅", label: "正常", feishu: "green", tuitui_bg: "#16A34A", wecom: "info", discord: 0x16A34A,
};

fn severity_style(s: Severity) -> SeverityStyle {
    match s {
        Severity::Critical => SeverityStyle { emoji: "🔴", label: "严重", feishu: "red", tuitui_bg: "#D93025", wecom: "warning", discord: 0xD93025 },
        Severity::High => SeverityStyle { emoji: "🟠", label: "高危", feishu: "orange", tuitui_bg: "#E67700", wecom: "warning", discord: 0xE67700 },
        Severity::Medium => SeverityStyle { emoji: "🟡", label: "中危", feishu: "yellow", tuitui_bg: "#D97706", wecom: "warning", discord: 0xD97706 },
        Severity::Low => SeverityStyle { emoji: "🔵", label: "低危", feishu: "blue", tuitui_bg: "#2563EB", wecom: "info", discord: 0x2563EB },
        Severity::Info => SeverityStyle { emoji: "ℹ️", label: "提示", feishu: "wathet", tuitui_bg: "#3873FA", wecom: "info", discord: 0x3873FA },
    }
}

fn msg_style(msg: &NotificationMessage) -> SeverityStyle {
    if msg.is_normal_report { NORMAL_STYLE } else { severity_style(msg.highest_severity) }
}
fn item_style(msg: &NotificationMessage, item: &NotificationItem) -> SeverityStyle {
    if msg.is_normal_report && item.severity == Severity::Info { NORMAL_STYLE } else { severity_style(item.severity) }
}
pub(crate) fn severity_badge(s: Severity) -> String { let st = severity_style(s); format!("{} [{}]", st.emoji, st.label) }

impl NotificationMessage {
    pub fn from_findings(bot_id: &str, bot_name: &str, digest_date: &str, sent_at: &str, findings: &[&Finding]) -> Self {
        let mut counts = [0usize; 5];
        for f in findings {
            counts[match f.severity { Severity::Critical => 0, Severity::High => 1, Severity::Medium => 2, Severity::Low => 3, Severity::Info => 4 }] += 1;
        }
        let labels = ["严重", "高危", "中危", "低危", "提示"];
        let parts: Vec<_> = counts.iter().zip(labels).filter(|(&c, _)| c > 0).map(|(c, l)| format!("{l} {c}")).collect();
        let summary_line = if findings.is_empty() { "暂无新发现".into() }
            else if parts.is_empty() { format!("共 {} 条新发现", findings.len()) }
            else { format!("共 {} 条新发现（{}）", findings.len(), parts.join(" · ")) };
        let mut msg = Self {
            bot_id: bot_id.into(), bot_name: bot_name.into(), digest_date: digest_date.into(), sent_at: sent_at.into(),
            summary_line, highest_severity: findings.iter().map(|f| f.severity).max().unwrap_or(Severity::Info),
            items: findings.iter().map(|f| NotificationItem {
                severity: f.severity, title: f.title.clone(), subject: f.subject.clone(),
                summary: f.summary.clone(), url: f.url.clone(), observed_at: Some(f.last_seen_at.clone()),
            }).collect(),
            markdown: String::new(), is_normal_report: false,
        };
        msg.markdown = render_canonical_markdown(&msg);
        msg
    }

    pub fn from_run_report(bot_id: &str, bot_name: &str, digest_date: &str, sent_at: &str, summary_line: &str, items: Vec<NotificationItem>) -> Self {
        let mut msg = Self {
            bot_id: bot_id.into(), bot_name: bot_name.into(), digest_date: digest_date.into(), sent_at: sent_at.into(),
            summary_line: summary_line.into(), highest_severity: Severity::Info, items,
            markdown: String::new(), is_normal_report: true,
        };
        msg.markdown = render_canonical_markdown(&msg);
        msg
    }

    pub fn from_markdown(bot_id: &str, title: &str, digest_date: &str, summary_line: &str, markdown: &str, sent_at: &str) -> Self {
        Self {
            bot_id: bot_id.into(), bot_name: title.into(), digest_date: digest_date.into(), sent_at: sent_at.into(),
            summary_line: summary_line.into(), highest_severity: Severity::Info, items: Vec::new(),
            markdown: markdown.into(), is_normal_report: false,
        }
    }
}

fn is_http_url(url: &str) -> bool { let t = url.trim(); t.starts_with("http://") || t.starts_with("https://") }
fn item_url(item: &NotificationItem) -> Option<&str> { item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) }
fn short_time(sent_at: &str) -> String { sent_at.trim().split('+').next().unwrap_or(sent_at).trim_end_matches('Z').replace('T', " ") }

/// Kani-verified (`proof_inv_notif_01`): guarantees total char length (including suffix) <= `max_chars`.
fn truncate_chars(s: &str, max_chars: usize, suffix: &str) -> String {
    if max_chars == 0 { return String::new(); }
    if s.chars().count() <= max_chars { return s.to_string(); }
    let suf_len = suffix.chars().count();
    if max_chars <= suf_len { return s.chars().take(max_chars).collect(); }
    let split = s.char_indices().nth(max_chars - suf_len).map_or(s.len(), |(i, _)| i);
    format!("{}{suffix}", s[..split].trim_end())
}

fn truncate_bytes(s: &str, max_bytes: usize, suffix: &str) -> String {
    if s.len() <= max_bytes { return s.to_string(); }
    let (budget, add_suf) = if max_bytes <= suffix.len() { (max_bytes, false) } else { (max_bytes - suffix.len(), true) };
    let mut end = budget.min(s.len());
    while end > 0 && !s.is_char_boundary(end) { end -= 1; }
    if add_suf { format!("{}{suffix}", s[..end].trim_end()) } else { s[..end].to_string() }
}

fn show_subject(item: &NotificationItem) -> bool {
    let s = item.subject.trim();
    !s.is_empty() && s != item.title.trim() && !matches!(s, "agent_report" | "cli")
        && !s.starts_with("cli#") && !s.starts_with("step_")
        && item.url.as_deref().is_none_or(|u| s != u.trim())
}

fn simplify_markdown_links(line: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 1..];
        if let Some((label, after_mid)) = after_open.split_once("](") {
            if let Some((url, tail)) = after_mid.split_once(')') {
                let url = url.trim();
                if label.is_empty() { out.push_str(url); }
                else if url.is_empty() { out.push_str(label); }
                else { out.push_str(label); out.push_str(" ("); out.push_str(url); out.push(')'); }
                rest = tail;
                continue;
            }
        }
        out.push('[');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

fn plain_text_from_markdown(s: &str) -> String {
    let (mut out, mut blank_run) = (Vec::new(), 0usize);
    for t in s.lines().map(str::trim) {
        if t.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() { out.push(String::new()); }
            continue;
        }
        blank_run = 0;
        if t.starts_with("```") { continue; }
        let line = t.trim_start_matches('#').trim_start();
        let line = simplify_markdown_links(line.strip_prefix("> ").unwrap_or(line)).replace("**", "").replace("__", "").replace('`', "");
        out.push(line.trim().to_string());
    }
    while out.last().is_some_and(String::is_empty) { out.pop(); }
    out.join("\n")
}

/// INV-NOTIF-02: escape `&`, `<`, `>`, and `"` for Telegram HTML mode.
fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch { '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), '"' => out.push_str("&quot;"), c => out.push(c) }
    }
    out
}

/// O(N) HTML-escaped truncation keeping total escaped char length <= `budget` (including suffix).
fn truncate_escaped_html(s: &str, budget: usize) -> String {
    let (mut out, mut used) = (String::new(), 0usize);
    let esc_len = |c: char| match c { '&' => 5, '<' | '>' => 4, '"' => 6, _ => 1 };
    for c in s.chars() {
        let l = esc_len(c);
        if used + l > budget {
            // Trim trailing chars to fit ellipsis "…" (1 char)
            if used >= budget && !out.is_empty() {
                while out.ends_with(' ') { out.pop(); }
                if let Some(last_amp) = out.rfind('&') {
                    if !out[last_amp..].contains(';') { out.truncate(last_amp); }
                }
            }
            if out.chars().count() < budget { out.push('…'); }
            return out;
        }
        match c { '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), '"' => out.push_str("&quot;"), _ => out.push(c) }
        used += l;
    }
    out
}

pub fn render_canonical_markdown(msg: &NotificationMessage) -> String {
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let mut md = format!("# {} {}\n\n> **日期**：{} ｜ **时间**：{time} ｜ **概览**：{}\n\n---\n\n", st.emoji, msg.bot_name, msg.digest_date, msg.summary_line);
    for (idx, item) in msg.items.iter().enumerate() {
        let is = item_style(msg, item);
        md.push_str(&format!("### {}. {} [{}] {}\n\n", idx + 1, is.emoji, is.label, item.title));
        if show_subject(item) { md.push_str(&format!("- **对象**：`{}`\n", item.subject.trim())); }
        let sum = item.summary.trim();
        if !sum.is_empty() { md.push_str(&if sum.contains('\n') { format!("\n{sum}\n\n") } else { format!("- **详情**：{sum}\n") }); }
        if let Some(url) = item_url(item) { md.push_str(&format!("- **链接**：[查看原文]({url})\n")); }
        md.push('\n');
    }
    md.push_str(&format!("---\n*由 Faro 自动推送 · {time}*\n"));
    md
}

pub fn build_feishu_payload(msg: &NotificationMessage) -> Value {
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let mut elements = Vec::new();
    if msg.items.is_empty() {
        elements.push(json!({ "tag": "markdown", "content": truncate_chars(msg.markdown.trim(), 6000, "\n\n……内容较长已截断，完整内容请查看 Faro 收件箱"), "text_size": "normal", "text_align": "left" }));
    } else {
        let (mut used, mut shown) = (0usize, 0usize);
        for (idx, item) in msg.items.iter().take(10).enumerate() {
            let is = item_style(msg, item);
            let mut block = format!("**{}. {} [{}] {}**", idx + 1, is.emoji, is.label, item.title);
            if show_subject(item) { block.push_str(&format!("\n\n对象：`{}`", item.subject.trim())); }
            if !item.summary.trim().is_empty() { block.push_str(&format!("\n\n{}", truncate_chars(item.summary.trim(), 1500, "…"))); }
            if let Some(url) = item_url(item) { block.push_str(&format!("\n\n[查看原文]({url})")); }
            let len = block.chars().count();
            if used + len > 12_000 && shown > 0 { break; }
            if shown > 0 { elements.push(json!({ "tag": "hr" })); }
            used += len; shown += 1;
            elements.push(json!({ "tag": "markdown", "content": block, "text_size": "normal", "text_align": "left" }));
        }
        if msg.items.len() > shown {
            elements.push(json!({ "tag": "markdown", "content": format!("……其余 {} 条结论未展开，请查看 Faro 收件箱或完整报告", msg.items.len() - shown), "text_size": "notation", "text_align": "left" }));
        }
        if msg.items.len() == 1 {
            if let Some(url) = item_url(&msg.items[0]) {
                elements.push(json!({ "tag": "button", "text": { "tag": "plain_text", "content": "查看原文" }, "type": "primary", "behaviors": [{ "type": "open_url", "default_url": url }] }));
            }
        }
    }
    if !elements.is_empty() { elements.push(json!({ "tag": "hr" })); }
    elements.push(json!({ "tag": "markdown", "content": format!("<font color='grey'>Faro 自动推送 · {time}</font>"), "text_size": "notation", "text_align": "left" }));
    json!({
        "msg_type": "interactive",
        "card": {
            "schema": "2.0", "config": { "width_mode": "fill", "enable_forward": true },
            "header": {
                "template": st.feishu,
                "title": { "tag": "plain_text", "content": truncate_chars(&format!("{} {}", st.emoji, msg.bot_name), 60, "…") },
                "subtitle": { "tag": "plain_text", "content": truncate_chars(&format!("{} ｜ {}", msg.digest_date, msg.summary_line), 80, "…") },
            },
            "body": { "elements": elements },
        }
    })
}

pub fn build_dingtalk_payload(msg: &NotificationMessage) -> Value {
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let title = truncate_chars(&format!("{} {} · {}", st.emoji, msg.bot_name, msg.summary_line), 80, "…");
    let text = if msg.items.is_empty() {
        truncate_chars(msg.markdown.trim(), 6000, "\n\n……内容较长已截断")
    } else {
        let mut md = format!("### {} {}\n\n> 日期：{} ｜ {}\n\n---\n\n", st.emoji, msg.bot_name, msg.digest_date, msg.summary_line);
        for (idx, item) in msg.items.iter().take(10).enumerate() {
            let is = item_style(msg, item);
            md.push_str(&format!("**{}. {} [{}] {}**\n\n", idx + 1, is.emoji, is.label, item.title));
            if show_subject(item) { md.push_str(&format!("对象：`{}`\n\n", item.subject.trim())); }
            if !item.summary.trim().is_empty() { md.push_str(&format!("{}\n\n", truncate_chars(item.summary.trim(), 900, "…"))); }
            if let Some(url) = item_url(item) { md.push_str(&format!("[查看原文]({url})\n\n")); }
        }
        if msg.items.len() > 10 { md.push_str(&format!("……其余 {} 条结论未展开，请查看 Faro 收件箱\n\n", msg.items.len() - 10)); }
        md.push_str(&format!("---\n\n*由 Faro 自动推送 · {time}*"));
        truncate_chars(&md, 6000, "\n\n……内容较长已截断")
    };
    let (mut btns, mut seen) = (Vec::new(), BTreeSet::new());
    for item in &msg.items {
        if let Some(url) = item_url(item) {
            if seen.insert(url.to_string()) && btns.len() < 3 {
                btns.push(json!({ "title": truncate_chars(&format!("查看：{}", item.title), 24, "…"), "actionURL": url }));
            }
        }
    }
    if btns.len() == 1 { btns[0]["title"] = json!("查看原文"); }
    if btns.is_empty() { json!({ "msgtype": "markdown", "markdown": { "title": title, "text": text } }) }
    else { json!({ "msgtype": "actionCard", "actionCard": { "title": title, "text": text, "btnOrientation": "0", "btns": btns } }) }
}

pub fn build_wecom_payload(msg: &NotificationMessage) -> Value {
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let raw = if msg.items.is_empty() { msg.markdown.trim().to_string() } else {
        let mut md = format!("### {} {}\n> <font color=\"comment\">{time} ｜ {}</font>\n", st.emoji, msg.bot_name, msg.summary_line);
        for (idx, item) in msg.items.iter().take(10).enumerate() {
            let is = item_style(msg, item);
            md.push_str(&format!("\n**{}. <font color=\"{}\">[{}]</font> {}**\n", idx + 1, is.wecom, is.label, item.title));
            if show_subject(item) { md.push_str(&format!("> 对象：{}\n", item.subject.trim())); }
            if !item.summary.trim().is_empty() { md.push_str(&format!("{}\n", truncate_chars(item.summary.trim(), 600, "…"))); }
            if let Some(url) = item_url(item) { md.push_str(&format!("[查看原文]({url})\n")); }
        }
        if msg.items.len() > 10 { md.push_str(&format!("\n<font color=\"comment\">……其余 {} 条结论未展开，请查看 Faro 收件箱</font>\n", msg.items.len() - 10)); }
        md.push_str("\n<font color=\"comment\">由 Faro 自动推送</font>");
        md
    };
    json!({ "msgtype": "markdown", "markdown": { "content": truncate_bytes(&raw, 4096, "\n\n<font color=\"comment\">……内容较长已截断，完整内容请查看 Faro 收件箱</font>") } })
}

pub fn build_generic_payload(msg: &NotificationMessage) -> Value {
    let items: Vec<Value> = msg.items.iter().map(|i| json!({
        "severity": i.severity.as_str(), "severity_label": item_style(msg, i).label,
        "title": i.title, "subject": i.subject, "summary": i.summary, "url": i.url, "observed_at": i.observed_at,
    })).collect();
    json!({
        "bot_id": msg.bot_id, "digest_date": msg.digest_date, "title": msg.bot_name, "summary": msg.summary_line,
        "markdown": msg.markdown, "sent_at": msg.sent_at, "severity": msg.highest_severity.as_str(),
        "mode": if msg.is_normal_report { "always" } else { "alerts" },
        "status": if msg.is_normal_report { "ok" } else { "alert" },
        "item_count": msg.items.len(), "items": items,
    })
}

pub fn build_tuitui_card(msg: &NotificationMessage, sent_ts: i64) -> TuituiOutboundInteractiveMessage {
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let mut fields: Vec<_> = msg.items.iter().take(8).map(|item| {
        let is = item_style(msg, item);
        let mut lines = vec![item.title.clone()];
        if show_subject(item) { lines.push(format!("对象：{}", item.subject.trim())); }
        let clean = plain_text_from_markdown(item.summary.trim());
        if !clean.is_empty() { lines.push(truncate_chars(&clean, 400, "…")); }
        TuituiInteractiveField { name: Some(format!("{} [{}]", is.emoji, is.label)), text: Some(lines.join("\n")), ..Default::default() }
    }).collect();
    if msg.items.len() > 8 {
        fields.push(TuituiInteractiveField { name: Some("更多".into()), text: Some(format!("其余 {} 条结论请查看 Faro 收件箱", msg.items.len() - 8)), ..Default::default() });
    }
    let (mut first_url, mut actions, mut seen) = (None, Vec::new(), BTreeSet::new());
    for (idx, item) in msg.items.iter().enumerate() {
        if let Some(url) = item_url(item) {
            first_url.get_or_insert_with(|| url.to_string());
            if seen.insert(url.to_string()) && actions.len() < 2 {
                let text = if actions.is_empty() && msg.items.len() == 1 { "查看原文".into() } else { truncate_chars(&format!("查看：{}", item.title), 16, "…") };
                actions.push(TuituiInteractiveAction {
                    text, name: format!("open_url_{idx}"), color: Some("#FFFFFF".into()), bgcolor: Some("#3873FA".into()),
                    business: Some(TuituiInteractiveBusiness { name: "web".into(), data: Some(TuituiInteractiveBusinessData { url: Some(url.into()), mobile_url: Some(url.into()), ..Default::default() }), ..Default::default() }),
                    ..Default::default()
                });
            }
        }
    }
    TuituiOutboundInteractiveMessage {
        url: first_url.clone(), mobile_url: first_url,
        summary: Some(truncate_chars(&format!("[Faro] {} · {}", msg.bot_name, msg.summary_line), 100, "…")),
        head: Some(TuituiInteractiveHead { text: format!("{} {}", st.emoji, msg.bot_name), bgcolor: Some(st.tuitui_bg.into()), tcolor: Some("#FFFFFF".into()), ..Default::default() }),
        body: Some(TuituiInteractiveBody { title: Some(msg.summary_line.clone()), content: Some(format!("日期：{} ｜ 时间：{time}", msg.digest_date)), ..Default::default() }),
        fields,
        footer: vec![TuituiInteractiveFooter { text: Some(format!("Faro · {}", msg.digest_date)), ts: Some(sent_ts), rtext: Some(if msg.is_normal_report { "运行正常".into() } else { format!("{} 条结论", msg.items.len()) }), ..Default::default() }],
        action: actions, ..Default::default()
    }
}

pub fn tuitui_should_use_interactive(msg: &NotificationMessage) -> bool {
    !msg.items.is_empty() && !msg.is_normal_report && msg.items.len() <= 3
        && msg.items.iter().all(|i| { let t = i.summary.trim(); t.lines().filter(|l| !l.trim().is_empty()).count() <= 2 && t.chars().count() <= 120 })
}

fn format_tuitui_cli_meta(line: &str) -> String {
    let parts: Vec<String> = line.split(" · ").map(str::trim).filter(|s| !s.is_empty()).map(|seg| {
        if let Some((k, v)) = seg.split_once('：') { if k == "指标" { format!("**{k}**：`{v}`") } else { format!("**{k}**：{v}") } }
        else if let Some(v) = seg.strip_prefix("耗时 ") { format!("**耗时**：{v}") }
        else if seg.starts_with("退出码 ") { format!("**状态**：`{seg}`") }
        else { seg.to_string() }
    }).collect();
    if parts.is_empty() { line.into() } else { parts.join(" ｜ ") }
}

fn looks_like_rich_markdown(text: &str) -> bool {
    text.contains("**") || text.lines().any(|l| {
        let t = l.trim_start();
        ["```", "# ", "## ", "### ", "- ", "* ", "> "].iter().any(|p| t.starts_with(p))
    })
}

pub fn build_tuitui_markdown(msg: &NotificationMessage) -> String {
    if msg.items.is_empty() {
        let t = msg.markdown.trim();
        return if t.starts_with("# ") { t.into() }
            else if msg.summary_line.trim().is_empty() { format!("# {} ({})\n\n{t}", msg.bot_name, msg.digest_date) }
            else { format!("# {} ({})\n\n> {}\n\n{t}", msg.bot_name, msg.digest_date, msg.summary_line) };
    }
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let mut md = format!("## {} {}\n\n> **概览**：{}\n> **时间**：{time}\n\n---\n\n", st.emoji, msg.bot_name, msg.summary_line);
    for (idx, item) in msg.items.iter().take(10).enumerate() {
        let is = item_style(msg, item);
        if msg.items.len() > 1 { md.push_str(&format!("### {}. {} [{}] {}\n\n", idx + 1, is.emoji, is.label, item.title)); }
        else { md.push_str(&format!("### {} [{}] {}\n\n", is.emoji, is.label, item.title)); }
        if show_subject(item) { md.push_str(&format!("- **对象**：`{}`\n", item.subject.trim())); }
        let sum = item.summary.trim();
        if !sum.is_empty() {
            let (first, rest) = sum.split_once('\n').unwrap_or((sum, ""));
            if first.starts_with("状态：") || first.starts_with("退出码 ") {
                md.push_str(&format!("- {}\n", format_tuitui_cli_meta(first)));
                let body = rest.trim();
                if !body.is_empty() {
                    md.push_str(&if looks_like_rich_markdown(body) { format!("\n{body}\n\n") } else { format!("\n```text\n{body}\n```\n\n") });
                }
            } else {
                md.push_str(&if sum.contains('\n') { format!("\n{sum}\n\n") } else { format!("- **详情**：{sum}\n") });
            }
        }
        if let Some(url) = item_url(item) { md.push_str(&format!("- **链接**：[查看原文]({url})\n")); }
        md.push('\n');
    }
    if msg.items.len() > 10 { md.push_str(&format!("> 其余 {} 条结论请查看 Faro 收件箱\n\n", msg.items.len() - 10)); }
    md.push_str(&format!("---\n*由 Faro 自动推送 · {time}*"));
    truncate_chars(&md, 4000, "\n\n……内容较长已截断，完整内容请查看 Faro 收件箱")
}

fn build_slack_payload(msg: &NotificationMessage) -> Value {
    let (st, time) = (msg_style(msg), short_time(&msg.sent_at));
    let mut blocks = vec![
        json!({ "type": "header", "text": { "type": "plain_text", "text": truncate_chars(&format!("{} {}", st.emoji, msg.bot_name), 150, "…"), "emoji": true } }),
        json!({ "type": "context", "elements": [{ "type": "mrkdwn", "text": format!("*{}*  ·  {time}", msg.summary_line) }] }),
    ];
    if msg.items.is_empty() {
        blocks.push(json!({ "type": "section", "text": { "type": "mrkdwn", "text": truncate_chars(msg.markdown.trim(), 2900, "\n…（更多请查看 Faro 收件箱）") } }));
    } else {
        for item in msg.items.iter().take(8) {
            let is = item_style(msg, item);
            let mut text = format!("*{} [{}] {}*", is.emoji, is.label, item.title);
            if show_subject(item) { text.push_str(&format!("\n`{}`", item.subject.trim())); }
            if !item.summary.trim().is_empty() { text.push('\n'); text.push_str(&truncate_chars(item.summary.trim(), 1200, "…")); }
            if let Some(url) = item_url(item) { text.push_str(&format!("\n<{url}|查看详情>")); }
            blocks.push(json!({ "type": "section", "text": { "type": "mrkdwn", "text": truncate_chars(&text, 2900, "…") } }));
        }
        if msg.items.len() > 8 {
            blocks.push(json!({ "type": "context", "elements": [{ "type": "mrkdwn", "text": format!("其余 {} 条结论请查看 Faro 收件箱", msg.items.len() - 8) }] }));
        }
    }
    json!({ "text": format!("{} {} — {}", st.emoji, msg.bot_name, msg.summary_line), "blocks": blocks })
}

fn build_discord_payload(msg: &NotificationMessage) -> Value {
    let st = msg_style(msg);
    let title = truncate_chars(&format!("{} {}", st.emoji, msg.bot_name), 250, "…");
    let (mut description, mut fields) = (msg.summary_line.clone(), Vec::new());
    if msg.items.is_empty() {
        let body = truncate_chars(msg.markdown.trim(), 3800, "\n…（更多请查看 Faro 收件箱）");
        if !body.is_empty() { description = body; }
    } else if msg.items.len() == 1 {
        let item = &msg.items[0];
        let is = item_style(msg, item);
        let mut body = format!("**{} [{}] {}**\n", is.emoji, is.label, item.title);
        if show_subject(item) { body.push_str(&format!("`{}`\n", item.subject.trim())); }
        if !item.summary.trim().is_empty() { body.push_str(item.summary.trim()); }
        if let Some(url) = item_url(item) { body.push_str(&format!("\n[查看详情]({url})")); }
        description = truncate_chars(&body, 3800, "\n…（更多请查看 Faro 收件箱）");
    } else {
        let mut used = title.chars().count() + description.chars().count() + 32;
        for item in msg.items.iter().take(10) {
            let rem = 5600usize.saturating_sub(used);
            if rem < 64 { break; }
            let is = item_style(msg, item);
            let name = truncate_chars(&format!("{} [{}] {}", is.emoji, is.label, item.title), 250.min(rem / 2), "…");
            let val_budget = rem.saturating_sub(name.chars().count()).min(1000);
            if val_budget < 16 { break; }
            let mut val = if show_subject(item) { format!("`{}`\n", item.subject.trim()) } else { String::new() };
            val.push_str(&if item.summary.trim().is_empty() { "—".into() } else { truncate_chars(item.summary.trim(), 900, "…") });
            if let Some(url) = item_url(item) { val.push_str(&format!("\n[查看详情]({url})")); }
            let final_val = truncate_chars(&val, val_budget, "…");
            used += name.chars().count() + final_val.chars().count();
            fields.push(json!({ "name": name, "value": final_val, "inline": false }));
        }
    }
    let mut embed = json!({ "title": title, "description": description, "color": st.discord, "footer": { "text": format!("Faro · {}", short_time(&msg.sent_at)) } });
    if !fields.is_empty() { embed["fields"] = Value::Array(fields); }
    json!({ "embeds": [embed] })
}

fn build_telegram_payload(chat_id: &str, msg: &NotificationMessage) -> Value {
    let st = msg_style(msg);
    let mut text = format!("<b>{} {}</b>\n<i>{}</i> · {}\n", st.emoji, escape_html(&msg.bot_name), escape_html(&msg.summary_line), escape_html(&short_time(&msg.sent_at)));
    let mut text_chars = text.chars().count();
    if msg.items.is_empty() {
        if !msg.markdown.trim().is_empty() { text.push('\n'); text.push_str(&truncate_escaped_html(msg.markdown.trim(), 3200)); }
    } else {
        let mut omitted = 0usize;
        for (idx, item) in msg.items.iter().enumerate() {
            if idx >= 8 { omitted = msg.items.len() - idx; break; }
            let is = item_style(msg, item);
            let mut head = format!("\n<b>{} [{}] {}</b>", is.emoji, is.label, escape_html(&item.title));
            if show_subject(item) { head.push_str(&format!("\n<code>{}</code>", escape_html(item.subject.trim()))); }
            let link = item_url(item).map(|u| format!("\n<a href=\"{}\">查看详情</a>", escape_html(u))).unwrap_or_default();
            let avail = 3850usize.saturating_sub(text_chars + 48);
            let base_len = head.chars().count() + link.chars().count() + 1;
            if base_len > avail { omitted = msg.items.len() - idx; break; }
            let mut block = head;
            let sum = item.summary.trim();
            if !sum.is_empty() && avail - base_len > 8 {
                let esc = truncate_escaped_html(sum, (avail - base_len).min(900));
                if !esc.is_empty() { block.push('\n'); block.push_str(&esc); }
            }
            block.push_str(&link);
            block.push('\n');
            text_chars += block.chars().count();
            text.push_str(&block);
        }
        if omitted > 0 { text.push_str(&format!("\n<i>其余 {omitted} 条结论请查看 Faro 收件箱</i>")); }
    }
    json!({ "chat_id": chat_id, "text": text, "parse_mode": "HTML", "disable_web_page_preview": true })
}

fn build_bark_payload(msg: &NotificationMessage) -> Value {
    let st = msg_style(msg);
    let mut body = if let Some(first) = msg.items.first() {
        let sum = truncate_chars(first.summary.trim(), 600, "…");
        let mut b = if sum.is_empty() { first.title.clone() } else { format!("{}\n{sum}", first.title) };
        if msg.items.len() > 1 { b.push_str(&format!("\n（共 {} 条结论）", msg.items.len())); }
        b
    } else if !msg.markdown.trim().is_empty() {
        truncate_chars(msg.markdown.trim(), 700, "…")
    } else { msg.summary_line.clone() };
    body = truncate_chars(&body, 1000, "…");
    let mut p = json!({
        "title": truncate_chars(&format!("{} {}", st.emoji, msg.bot_name), 120, "…"),
        "body": body, "group": "Faro",
        "level": if !msg.is_normal_report && msg.highest_severity >= Severity::High { "timeSensitive" } else { "active" },
    });
    if let Some(url) = msg.items.iter().find_map(item_url) { p["url"] = Value::String(url.into()); }
    p
}

pub(crate) fn normalize_channel_id(raw: &str) -> String {
    let t = raw.trim();
    let lower = t.to_ascii_lowercase();
    if matches!(lower.as_str(), "file" | "feishu" | "dingtalk" | "wecom" | "slack" | "discord" | "telegram" | "bark" | "generic" | "tuitui") { lower } else { t.to_string() }
}

/// INV-NOTIF-03: Prefer exact target `id` match over generic `channel` type match.
fn find_target<'a>(ch: &str, settings: &'a AppSettings) -> Option<&'a crate::config::DeliveryTarget> {
    settings.delivery_targets.iter().find(|t| !t.id.trim().is_empty() && t.id.trim().eq_ignore_ascii_case(ch))
        .or_else(|| settings.delivery_targets.iter().find(|t| !t.channel.trim().is_empty() && t.channel.trim().eq_ignore_ascii_case(ch)))
}

type TuituiClientCache = Mutex<HashMap<(String, String), Arc<TuituiBotClient>>>;

fn cached_tuitui_client(app_id: &str, app_secret: &str) -> Arc<TuituiBotClient> {
    static CACHE: OnceLock<TuituiClientCache> = OnceLock::new();
    let mut g = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(g.entry((app_id.into(), app_secret.into())).or_insert_with(|| Arc::new(TuituiBotClient::new(app_id, app_secret))))
}

pub fn check_webhook_response(channel_kind: &str, body: &Value) -> anyhow::Result<()> {
    let Some(obj) = body.as_object() else { return Ok(()) };
    let kind = channel_kind.trim().to_ascii_lowercase();
    let checks: &[(&str, &str, i64, &str)] = match kind.as_str() {
        "feishu" => &[("code", "msg", 0, "code"), ("StatusCode", "StatusMessage", 0, "StatusCode")],
        "dingtalk" | "wecom" => &[("errcode", "errmsg", 0, "errcode")],
        "bark" => &[("code", "message", 200, "code")],
        _ => &[],
    };
    for &(code_k, msg_k, ok_val, label) in checks {
        if let Some(code) = obj.get(code_k).and_then(Value::as_i64).filter(|&c| c != ok_val) {
            anyhow::bail!("{kind} rejected message ({label} {code}): {}", obj.get(msg_k).and_then(Value::as_str).unwrap_or("unknown error"));
        }
    }
    if kind == "telegram" && obj.get("ok").and_then(Value::as_bool) == Some(false) {
        anyhow::bail!("telegram rejected message: {}", obj.get("description").and_then(Value::as_str).unwrap_or("unknown error"));
    }
    Ok(())
}

fn delivery_res(ch: &str, status: &str, detail: impl Into<String>) -> DeliveryResult {
    DeliveryResult { channel_id: ch.into(), status: status.into(), detail: detail.into() }
}

#[allow(clippy::too_many_arguments)]
async fn post_webhook(
    http: &HttpClient, db: &Database, ch: &str, kind: &str, key: &str, digest_date: &str,
    content_hash: &str, url: &str, payload: &Value, secret: &str, now_iso: &str, dry_run: bool,
) -> DeliveryResult {
    let preview = serde_json::to_string(payload).unwrap_or_default();
    if dry_run { return delivery_res(ch, "preview", truncate_chars(&preview, 240, "…")); }
    let outcome = match http.post_json(url, payload, &[], None).await {
        Ok(body) => check_webhook_response(kind, &body),
        Err(err) => Err(err),
    };
    match outcome {
        Ok(()) => {
            let _ = db.record_delivery(digest_date, key, "sent", content_hash, &preview, None, now_iso);
            delivery_res(ch, "sent", "delivered")
        }
        Err(err) => {
            let err_str = crate::privacy::output(&err.to_string(), [secret]);
            let _ = db.record_delivery(digest_date, key, "failed", content_hash, &preview, Some(&err_str), now_iso);
            delivery_res(ch, "failed", err_str)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn deliver_one(
    ch: String, msg: NotificationMessage, content_hash: String, settings: AppSettings,
    db: Database, http: HttpClient, reports_dir: std::path::PathBuf,
    dry_run: bool, daily_dedupe: bool, now_iso: String, sent_ts: i64,
) -> anyhow::Result<DeliveryResult> {
    let (bot_id, digest_date) = (msg.bot_id.as_str(), msg.digest_date.as_str());
    let key = format!("{bot_id}:{ch}");

    if ch == "file" {
        crate::config::validate_safe_path_segment("Bot ID", bot_id)?;
        crate::config::validate_date_str(digest_date)?;
        let path = reports_dir.join(bot_id).join(format!("{digest_date}.md"));
        if dry_run { return Ok(delivery_res("file", "preview", format!("would write {}", path.display()))); }
        if let Some(p) = path.parent() { std::fs::create_dir_all(p)?; }
        std::fs::write(&path, &msg.markdown)?;
        let detail = format!("saved {}", path.display());
        db.record_delivery(digest_date, &key, "sent", &content_hash, &detail, None, &now_iso)?;
        return Ok(delivery_res("file", "sent", detail));
    }

    let Some(target) = find_target(&ch, &settings) else {
        return Ok(delivery_res(&ch, "disabled", format!("投递目标 '{ch}' 不存在或已删除")));
    };
    let label = if target.name.trim().is_empty() { ch.as_str() } else { target.name.trim() };
    if !target.enabled && !dry_run { return Ok(delivery_res(&ch, "disabled", format!("投递目标「{label}」已暂停"))); }
    if daily_dedupe && !dry_run && db.has_sent_delivery(digest_date, &key)? {
        return Ok(delivery_res(&ch, "skipped_duplicate", format!("already sent for {digest_date}")));
    }
    let kind = target.channel.trim().to_ascii_lowercase();

    if kind == "tuitui" {
        if target.app_id.trim().is_empty() || target.app_secret.trim().is_empty() || target.target.trim().is_empty() {
            return Ok(delivery_res(&ch, "disabled", "推推目标缺少 App ID、App Secret 或接收目标"));
        }
        let (card, text, preview) = if tuitui_should_use_interactive(&msg) {
            let c = build_tuitui_card(&msg, sent_ts);
            let p = serde_json::to_string(&c).unwrap_or_default();
            (Some(c), None, p)
        } else {
            let m = build_tuitui_markdown(&msg);
            (None, Some(m.clone()), m)
        };
        if dry_run { return Ok(delivery_res(&ch, "preview", truncate_chars(&preview, 240, "…"))); }
        let to = match target.target_kind.trim().to_ascii_lowercase().as_str() {
            "uid" => ToTarget::uid(target.target.trim())?,
            "group" => ToTarget::group(target.target.trim())?,
            _ => ToTarget::account(target.target.trim())?,
        };
        let client = cached_tuitui_client(target.app_id.trim(), target.app_secret.trim());
        let res = match card.as_ref() {
            Some(c) => client.im().send_interactive(&to, c).await,
            None => client.im().send_text(SendImTextOptions::new(to, text.unwrap_or_default())).await,
        };
        return match res {
            Ok(_) => { db.record_delivery(digest_date, &key, "sent", &content_hash, &preview, None, &now_iso)?; Ok(delivery_res(&ch, "sent", "delivered")) }
            Err(err) => {
                // INV-NOTIF-03: always redact app_secret on Tuitui errors.
                let detail = crate::privacy::output(&err.to_string(), [target.app_secret.trim()]);
                db.record_delivery(digest_date, &key, "failed", &content_hash, &preview, Some(&detail), &now_iso)?;
                Ok(delivery_res(&ch, "failed", detail))
            }
        };
    }

    if kind == "telegram" {
        let (token, chat_id) = (target.app_secret.trim(), target.target.trim());
        if token.is_empty() || chat_id.is_empty() { return Ok(delivery_res(&ch, "disabled", "Telegram 目标缺少 Bot Token 或 Chat ID")); }
        let base = if target.url.trim().is_empty() { "https://api.telegram.org" } else { target.url.trim().trim_end_matches('/') };
        let endpoint = format!("{base}/bot{token}/sendMessage");
        let payload = build_telegram_payload(chat_id, &msg);
        return Ok(post_webhook(&http, &db, &ch, "telegram", &key, digest_date, &content_hash, &endpoint, &payload, token, &now_iso, dry_run).await);
    }

    let url = target.url.trim();
    if url.is_empty() { return Ok(delivery_res(&ch, "disabled", format!("投递目标「{label}」未配置 Webhook URL"))); }
    let payload = match kind.as_str() {
        "feishu" => build_feishu_payload(&msg), "dingtalk" => build_dingtalk_payload(&msg),
        "wecom" => build_wecom_payload(&msg), "slack" => build_slack_payload(&msg),
        "discord" => build_discord_payload(&msg), "bark" => build_bark_payload(&msg),
        _ => build_generic_payload(&msg),
    };
    Ok(post_webhook(&http, &db, &ch, &kind, &key, digest_date, &content_hash, url, &payload, url, &now_iso, dry_run).await)
}

#[allow(clippy::too_many_arguments)]
pub async fn deliver_markdown_for_bot(
    title: &str, digest_date: &str, summary_line: &str, markdown: &str, content_hash: &str,
    settings: &AppSettings, db: &Database, http: &HttpClient, reports_dir: &Path, bot_id: &str, dry_run: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    let msg = NotificationMessage::from_markdown(bot_id, title, digest_date, summary_line, markdown, &format_local_sec(local_now()));
    deliver_notification(&msg, content_hash, settings, db, http, reports_dir, dry_run, true).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn deliver_notification(
    msg: &NotificationMessage, content_hash: &str, settings: &AppSettings, db: &Database,
    http: &HttpClient, reports_dir: &Path, dry_run: bool, daily_webhook_dedupe: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    let raw_channels = if settings.notify_channels.is_empty() { vec!["file".to_string()] } else { settings.notify_channels.clone() };
    let channels: Vec<String> = raw_channels.into_iter().map(|c| normalize_channel_id(&c)).filter(|c| !c.is_empty()).collect();
    if channels.is_empty() { return Ok(Vec::new()); }
    let now_local = local_now();
    let now_iso = if msg.sent_at.trim().is_empty() { format_local_sec(now_local) } else { msg.sent_at.clone() };
    let sent_ts = now_local.timestamp();

    if channels.len() == 1 {
        let r = deliver_one(
            channels[0].clone(), msg.clone(), content_hash.into(), settings.clone(),
            db.clone(), http.clone(), reports_dir.to_path_buf(), dry_run, daily_webhook_dedupe, now_iso, sent_ts,
        ).await?;
        return Ok(vec![r]);
    }
    // Concurrent multi-channel dispatch via JoinSet, preserving input target order.
    let mut set = tokio::task::JoinSet::new();
    for (idx, ch) in channels.into_iter().enumerate() {
        let (msg, hash, settings, db, http, dir, now_iso) = (
            msg.clone(), content_hash.to_string(), settings.clone(), db.clone(),
            http.clone(), reports_dir.to_path_buf(), now_iso.clone(),
        );
        set.spawn(async move {
            (idx, deliver_one(ch, msg, hash, settings, db, http, dir, dry_run, daily_webhook_dedupe, now_iso, sent_ts).await)
        });
    }
    let mut ordered = Vec::new();
    while let Some(joined) = set.join_next().await {
        let (idx, res) = joined.map_err(|e| anyhow::anyhow!("notification task failed: {e}"))?;
        ordered.push((idx, res?));
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    Ok(ordered.into_iter().map(|(_, r)| r).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Provenance;

    fn sample_finding(severity: Severity, title: &str, subject: &str, summary: &str, url: Option<&str>) -> Finding {
        Finding {
            id: format!("f_{title}"), bot_id: "bot_1".into(), kind: "http_probe".into(), subject: subject.into(),
            severity, title: title.into(), summary: summary.into(), url: url.map(str::to_string),
            attributes: json!({}), confidence: 1.0, provenance: Provenance::Rule, state: "new".into(),
            fingerprint: "fp_1".into(), first_seen_at: "2026-12-16T11:20:00+08:00".into(), last_seen_at: "2026-12-16T11:20:00+08:00".into(),
        }
    }

    #[test]
    fn feishu_card_uses_interactive_template_and_action_button() {
        let f1 = sample_finding(Severity::Critical, "核心接口中断", "https://api.example.com/health", "目标：核心 API · 状态码 503 · 原因：HTTP 503，预期 200", Some("https://api.example.com/health"));
        let msg = NotificationMessage::from_findings("bot_site", "官网可用性巡检", "2026-12-16", "2026-12-16T11:20:00+08:00", &[&f1]);
        let payload = build_feishu_payload(&msg);
        assert_eq!(payload["msg_type"], "interactive");
        assert_eq!(payload["card"]["schema"], "2.0");
        assert_eq!(payload["card"]["config"]["width_mode"], "fill");
        assert_eq!(payload["card"]["header"]["template"], "red");
        assert!(payload["card"]["header"]["title"]["content"].as_str().unwrap().contains("官网可用性巡检"));
        assert!(payload["card"]["header"]["subtitle"]["content"].as_str().unwrap().contains("2026-12-16"));
        let elements = payload["card"]["body"]["elements"].as_array().unwrap();
        assert!(elements.iter().any(|el| el["tag"] == "markdown" && el["content"].as_str().is_some_and(|c| c.contains("核心接口中断") && c.contains("状态码 503"))));
        assert!(elements.iter().any(|el| el["tag"] == "button" && el["behaviors"][0]["type"] == "open_url" && el["behaviors"][0]["default_url"] == "https://api.example.com/health"));
        assert!(elements.iter().all(|el| el["tag"] != "note" && el["tag"] != "action"));
        assert_eq!(elements.last().unwrap()["tag"], "markdown");
        assert_eq!(elements.last().unwrap()["text_size"], "notation");

        let many: Vec<Finding> = (0..12).map(|i| sample_finding(Severity::High, &format!("告警 {i}"), &format!("svc-{i}"), "触发条件", None)).collect();
        let refs: Vec<&Finding> = many.iter().collect();
        let many_payload = build_feishu_payload(&NotificationMessage::from_findings("bot_site", "批量巡检", "2026-12-16", "2026-12-16T11:20:00+08:00", &refs));
        assert_eq!(many_payload["card"]["header"]["template"], "orange");
        assert!(many_payload["card"]["body"]["elements"].as_array().unwrap().iter().any(|el| el["tag"] == "markdown" && el["content"].as_str().is_some_and(|c| c.contains("其余 2 条结论未展开"))));
    }

    #[test]
    fn dingtalk_uses_action_card_with_links_and_markdown_without_links() {
        let with_url = sample_finding(Severity::High, "接口不可用", "api", "目标：核心 API · 状态码 503", Some("https://api.example.com/health"));
        let card_payload = build_dingtalk_payload(&NotificationMessage::from_findings("bot_site", "官网巡检", "2026-12-16", "2026-12-16T11:20:00+08:00", &[&with_url]));
        assert_eq!(card_payload["msgtype"], "actionCard");
        assert_eq!(card_payload["actionCard"]["btns"][0]["title"], "查看原文");
        assert_eq!(card_payload["actionCard"]["btns"][0]["actionURL"], "https://api.example.com/health");
        assert!(card_payload["actionCard"]["text"].as_str().unwrap().contains("状态码 503"));

        let no_url = sample_finding(Severity::Medium, "延迟升高", "web", "耗时 1200ms", None);
        let md_payload = build_dingtalk_payload(&NotificationMessage::from_findings("bot_site", "官网巡检", "2026-12-16", "2026-12-16T11:20:00+08:00", &[&no_url]));
        assert_eq!(md_payload["msgtype"], "markdown");
        assert!(md_payload["markdown"]["text"].as_str().unwrap().contains("延迟升高"));
    }

    #[test]
    fn wecom_markdown_uses_color_tags_and_enforces_4096_byte_limit() {
        let f = sample_finding(Severity::High, "磁盘告警", "prod-node-1", &"中文异常详情".repeat(400), Some("https://ops.example.com/1"));
        let payload = build_wecom_payload(&NotificationMessage::from_findings("bot_ops", "服务器巡检", "2026-12-16", "2026-12-16T11:20:00+08:00", &[&f]));
        let content = payload["markdown"]["content"].as_str().unwrap();
        assert_eq!(payload["msgtype"], "markdown");
        assert!(content.len() <= 4096 && content.contains("<font color=\"warning\">[高危]</font>") && content.contains("prod-node-1"));
    }

    #[test]
    fn tuitui_card_builds_head_fields_web_action_and_strips_markdown() {
        let f = sample_finding(Severity::High, "竞品周报", "agent_report", "### 本周重点\n**发布新功能**，详见 [公告](https://example.com/post) 与 `api/v2`。\n```text\nstderr line\n```", Some("https://example.com/post"));
        let value = serde_json::to_value(build_tuitui_card(&NotificationMessage::from_findings("bot_agent", "竞品动态日报", "2026-12-16", "2026-12-16T11:20:00+08:00", &[&f]), 1_797_391_200)).unwrap();
        assert_eq!(value["head"]["bgcolor"], "#E67700");
        assert!(value["head"]["text"].as_str().unwrap().contains("竞品动态日报"));
        assert_eq!(value["body"]["title"], "共 1 条新发现（高危 1）");
        let ft = value["fields"][0]["text"].as_str().unwrap();
        assert!(!ft.contains("**") && !ft.contains("###") && !ft.contains("```") && ft.lines().all(|l| l.trim() != "text"));
        assert!(ft.contains("stderr line") && ft.contains("发布新功能") && ft.contains("公告 (https://example.com/post)"));
        assert_eq!(value["action"][0]["business"]["name"], "web");
        assert_eq!(value["action"][0]["business"]["data"]["url"], "https://example.com/post");
        assert_eq!(value["footer"][0]["ts"], 1_797_391_200);
    }

    #[test]
    fn tuitui_markdown_fallback_does_not_duplicate_heading() {
        let msg = NotificationMessage::from_markdown("bot_1", "每日摘要", "2026-12-16", "1 条新发现", "# 每日摘要 (2026-12-16)\n\n正文内容", "2026-12-16T11:20:00+08:00");
        assert_eq!(build_tuitui_markdown(&msg), "# 每日摘要 (2026-12-16)\n\n正文内容");
    }

    #[test]
    fn generic_payload_preserves_legacy_fields_and_adds_structured_items() {
        let f = sample_finding(Severity::Medium, "延迟偏高", "https://www.example.com/", "耗时 1280ms", Some("https://www.example.com/"));
        let p = build_generic_payload(&NotificationMessage::from_findings("bot_site", "官网巡检", "2026-12-16", "2026-12-16T11:20:00+08:00", &[&f]));
        assert_eq!(p["bot_id"], "bot_site"); assert_eq!(p["severity"], "medium"); assert_eq!(p["item_count"], 1);
        assert_eq!(p["items"][0]["severity_label"], "中危");
        assert!(p["markdown"].as_str().unwrap().contains("### 1. 🟡 [中危] 延迟偏高"));
    }

    #[test]
    fn normal_run_report_uses_green_card_templates() {
        let msg = NotificationMessage::from_run_report(
            "bot_disk", "每日磁盘巡检", "2026-12-16", "2026-12-16T09:00:00+08:00", "运行正常 · 共完成 1 项检查（无告警）",
            vec![NotificationItem { severity: Severity::Info, title: "disk-check".into(), subject: String::new(), summary: "状态：正常 · 指标：disk_pct = 45\n/dev/disk3s1 45% used".into(), url: None, observed_at: Some("2026-12-16T09:00:00+08:00".into()) }],
        );
        let feishu = build_feishu_payload(&msg);
        assert_eq!(feishu["card"]["header"]["template"], "green");
        assert!(feishu["card"]["header"]["title"]["content"].as_str().unwrap().contains('✅'));
        assert!(feishu["card"]["body"]["elements"].as_array().unwrap().iter().any(|el| el["tag"] == "markdown" && el["content"].as_str().is_some_and(|c| c.contains("disk_pct = 45"))));
        let card_json = serde_json::to_value(build_tuitui_card(&msg, 1_797_382_800)).unwrap();
        assert_eq!(card_json["head"]["bgcolor"], "#16A34A");
        assert_eq!(card_json["footer"][0]["rtext"], "运行正常");
        assert!(build_wecom_payload(&msg)["markdown"]["content"].as_str().unwrap().contains("<font color=\"info\">[正常]</font>"));
        assert_eq!(build_generic_payload(&msg)["mode"], "always");
        assert_eq!(build_generic_payload(&msg)["status"], "ok");
    }

    #[test]
    fn internal_subjects_are_hidden_while_meaningful_subjects_stay() {
        let internal = sample_finding(Severity::High, "执行失败", "cli#0", "退出码 1 · 耗时 44ms", None);
        let m1 = NotificationMessage::from_findings("bot_push", "Faro 仓库推送", "2026-12-16", "2026-12-16T16:05:28+08:00", &[&internal]);
        assert!(!m1.markdown.contains("cli#0") && !build_feishu_payload(&m1).to_string().contains("cli#0"));
        let meaningful = sample_finding(Severity::High, "磁盘告警", "prod-node-1", "使用率 92%", None);
        let m2 = NotificationMessage::from_findings("bot_ops", "服务器巡检", "2026-12-16", "2026-12-16T16:05:28+08:00", &[&meaningful]);
        assert!(m2.markdown.contains("prod-node-1") && build_feishu_payload(&m2).to_string().contains("prod-node-1"));
    }

    #[test]
    fn tuitui_routes_short_alerts_to_card_and_reports_to_rich_markdown() {
        let short_alert = sample_finding(Severity::Critical, "服务异常", "svc-1", "连接超时", None);
        assert!(tuitui_should_use_interactive(&NotificationMessage::from_findings("b1", "服务探测", "2026-12-16", "2026-12-16T18:00:00+08:00", &[&short_alert])));
        let push_body = format!("状态：正常 · 耗时 8.2s · 指标：ahead_commits = 1\n分支: main | 领先远端: 1 个提交\n\n待推送提交：\nf7b99d7 feat(learning): {}\n\n已成功推送 1 个提交到 origin/main", "detail ".repeat(80));
        let normal_msg = NotificationMessage::from_run_report("faro_push", "Faro 仓库推送", "2026-12-16", "2026-12-16T18:11:40+08:00", "运行正常 · 共完成 1 项检查（无告警）", vec![NotificationItem { severity: Severity::Info, title: "执行结果".into(), subject: String::new(), summary: push_body, url: None, observed_at: Some("2026-12-16T18:11:40+08:00".into()) }]);
        assert!(!tuitui_should_use_interactive(&normal_msg));
        let md = build_tuitui_markdown(&normal_msg);
        assert!(md.contains("## ✅ Faro 仓库推送") && md.contains("**状态**：正常 ｜ **耗时**：8.2s ｜ **指标**：`ahead_commits = 1`") && md.contains("```text\n分支: main") && md.chars().count() > 600);
        let multiline_alert = sample_finding(Severity::High, "执行失败", "cli#0", "退出码 1 · 耗时 44ms\nfatal: error line 1\nfatal: error line 2", None);
        let am = NotificationMessage::from_findings("b_fail", "构建任务", "2026-12-16", "2026-12-16T18:00:00+08:00", &[&multiline_alert]);
        assert!(!tuitui_should_use_interactive(&am));
        let amd = build_tuitui_markdown(&am);
        assert!(amd.contains("**状态**：`退出码 1` ｜ **耗时**：44ms") && amd.contains("```text\nfatal: error line 1"));
        let ai_msg = NotificationMessage::from_run_report("ai_daily", "AI 日报", "2026-12-16", "2026-12-16T18:00:00+08:00", "运行正常", vec![NotificationItem { severity: Severity::Info, title: "AI 分析报告".into(), subject: String::new(), summary: "### 今日要点\n- **完成重构**：学习中心上线\n- 新增 CLI 脚本能力".into(), url: None, observed_at: None }]);
        let aimd = build_tuitui_markdown(&ai_msg);
        assert!(aimd.contains("### 今日要点") && !aimd.contains("```text"));
    }

    #[test]
    fn slack_discord_telegram_bark_payloads_format_cleanly() {
        let f = sample_finding(Severity::Critical, "数据库连接失败 <prod>", "pg-main", "timeout & retry exhausted", Some("https://status.example.com/db"));
        let msg = NotificationMessage::from_findings("db_guard", "数据库哨兵", "2026-12-23", "2026-12-23T11:00:00+08:00", &[&f]);
        assert!(build_slack_payload(&msg)["text"].as_str().unwrap().contains("数据库哨兵"));
        assert_eq!(build_discord_payload(&msg)["embeds"][0]["color"], 0xD93025);
        let tg = build_telegram_payload("-100123456", &msg);
        assert!(tg["text"].as_str().unwrap().contains("&lt;prod&gt;") && tg["text"].as_str().unwrap().contains("timeout &amp; retry exhausted"));
        let bark = build_bark_payload(&msg);
        assert_eq!(bark["group"], "Faro"); assert_eq!(bark["level"], "timeSensitive"); assert_eq!(bark["url"], "https://status.example.com/db");
    }

    #[test]
    fn check_webhook_response_catches_business_errors_and_accepts_plain_ok() {
        assert!(check_webhook_response("slack", &json!("ok")).is_ok());
        assert!(check_webhook_response("discord", &Value::Null).is_ok());
        assert!(check_webhook_response("feishu", &json!({"code": 0})).is_ok());
        assert!(check_webhook_response("feishu", &json!({"code": 19024, "msg": "sign fail"})).is_err());
        assert!(check_webhook_response("feishu", &json!({"StatusCode": 1, "StatusMessage": "bad"})).is_err());
        assert!(check_webhook_response("dingtalk", &json!({"errcode": 0})).is_ok());
        assert!(check_webhook_response("dingtalk", &json!({"errcode": 310000, "errmsg": "keywords"})).is_err());
        assert!(check_webhook_response("wecom", &json!({"errcode": 93000, "errmsg": "invalid webhook"})).is_err());
        assert!(check_webhook_response("bark", &json!({"code": 200})).is_ok());
        assert!(check_webhook_response("bark", &json!({"code": 400, "message": "bad key"})).is_err());
        assert!(check_webhook_response("telegram", &json!({"ok": true})).is_ok());
        assert!(check_webhook_response("telegram", &json!({"ok": false, "description": "Forbidden"})).is_err());
    }

    #[test]
    fn telegram_and_discord_payloads_stay_within_limits_and_keep_html_balanced() {
        let items: Vec<Finding> = (0..10).map(|i| Finding {
            id: format!("f-{i}"), bot_id: "b".into(), kind: "cli".into(), subject: format!("node-{i}"),
            severity: Severity::High, title: format!("Alert {i} <tag> & detail"), summary: "x".repeat(900),
            url: Some(format!("https://example.com/{i}")), attributes: json!({}), confidence: 1.0,
            provenance: Provenance::Rule, state: "new".into(), fingerprint: format!("fp-{i}"),
            first_seen_at: "2026-12-23T11:00:00+08:00".into(), last_seen_at: "2026-12-23T11:00:00+08:00".into(),
        }).collect();
        let refs: Vec<&Finding> = items.iter().collect();
        let msg = NotificationMessage::from_findings("b", "Monitor", "2026-12-23", "2026-12-23T11:00:00+08:00", &refs);
        let tg_text = build_telegram_payload("123", &msg)["text"].as_str().unwrap().to_string();
        assert!(tg_text.chars().count() <= 3900);
        assert_eq!(tg_text.matches("<b>").count(), tg_text.matches("</b>").count());
        assert_eq!(tg_text.matches("<i>").count(), tg_text.matches("</i>").count());
        assert_eq!(tg_text.matches("<a ").count(), tg_text.matches("</a>").count());
        let embed = &build_discord_payload(&msg)["embeds"][0];
        let mut total = embed["title"].as_str().unwrap_or("").chars().count()
            + embed["description"].as_str().unwrap_or("").chars().count()
            + embed["footer"]["text"].as_str().unwrap_or("").chars().count();
        for field in embed["fields"].as_array().unwrap() {
            total += field["name"].as_str().unwrap_or("").chars().count() + field["value"].as_str().unwrap_or("").chars().count();
        }
        assert!(total <= 6000, "discord embed total {total} exceeds 6000");
    }
}
