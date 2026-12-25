use crate::config::{format_local_sec, local_now, AppSettings};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{DeliveryResult, Finding, Severity};
use serde_json::{json, Value};
use std::path::Path;
use tuitui_bot::{
    SendImTextOptions, ToTarget, TuituiBotClient, TuituiInteractiveAction, TuituiInteractiveBody,
    TuituiInteractiveBusiness, TuituiInteractiveBusinessData, TuituiInteractiveField,
    TuituiInteractiveFooter, TuituiInteractiveHead, TuituiOutboundInteractiveMessage,
};

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub severity: Severity,
    pub title: String,
    pub subject: String,
    pub summary: String,
    pub url: Option<String>,
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NotificationMessage {
    pub bot_id: String,
    pub bot_name: String,
    pub digest_date: String,
    pub sent_at: String,
    pub summary_line: String,
    pub highest_severity: Severity,
    pub items: Vec<NotificationItem>,
    pub markdown: String,
    pub is_normal_report: bool,
}

#[derive(Clone, Copy)]
struct SeverityStyle {
    emoji: &'static str,
    label: &'static str,
    feishu_template: &'static str,
    tuitui_bgcolor: &'static str,
    wecom_color: &'static str,
}

fn severity_style(severity: Severity) -> SeverityStyle {
    match severity {
        Severity::Critical => SeverityStyle {
            emoji: "🔴",
            label: "严重",
            feishu_template: "red",
            tuitui_bgcolor: "#D93025",
            wecom_color: "warning",
        },
        Severity::High => SeverityStyle {
            emoji: "🟠",
            label: "高危",
            feishu_template: "orange",
            tuitui_bgcolor: "#E67700",
            wecom_color: "warning",
        },
        Severity::Medium => SeverityStyle {
            emoji: "🟡",
            label: "中危",
            feishu_template: "yellow",
            tuitui_bgcolor: "#D97706",
            wecom_color: "warning",
        },
        Severity::Low => SeverityStyle {
            emoji: "🔵",
            label: "低危",
            feishu_template: "blue",
            tuitui_bgcolor: "#2563EB",
            wecom_color: "info",
        },
        Severity::Info => SeverityStyle {
            emoji: "ℹ️",
            label: "提示",
            feishu_template: "wathet",
            tuitui_bgcolor: "#3873FA",
            wecom_color: "info",
        },
    }
}

fn normal_style() -> SeverityStyle {
    SeverityStyle {
        emoji: "✅",
        label: "正常",
        feishu_template: "green",
        tuitui_bgcolor: "#16A34A",
        wecom_color: "info",
    }
}

fn message_style(msg: &NotificationMessage) -> SeverityStyle {
    if msg.is_normal_report {
        normal_style()
    } else {
        severity_style(msg.highest_severity)
    }
}

fn item_style_for(msg: &NotificationMessage, item: &NotificationItem) -> SeverityStyle {
    if msg.is_normal_report && item.severity == Severity::Info {
        normal_style()
    } else {
        severity_style(item.severity)
    }
}

pub(crate) fn severity_badge(severity: Severity) -> String {
    let style = severity_style(severity);
    format!("{} [{}]", style.emoji, style.label)
}

impl NotificationMessage {
    pub fn from_findings(
        bot_id: &str,
        bot_name: &str,
        digest_date: &str,
        sent_at: &str,
        findings: &[&Finding],
    ) -> Self {
        let highest_severity = findings
            .iter()
            .map(|f| f.severity)
            .max()
            .unwrap_or(Severity::Info);
        let summary_line = build_findings_summary_line(findings);
        let items = findings
            .iter()
            .map(|f| NotificationItem {
                severity: f.severity,
                title: f.title.clone(),
                subject: f.subject.clone(),
                summary: f.summary.clone(),
                url: f.url.clone(),
                observed_at: Some(f.last_seen_at.clone()),
            })
            .collect();
        let mut msg = Self {
            bot_id: bot_id.to_string(),
            bot_name: bot_name.to_string(),
            digest_date: digest_date.to_string(),
            sent_at: sent_at.to_string(),
            summary_line,
            highest_severity,
            items,
            markdown: String::new(),
            is_normal_report: false,
        };
        msg.markdown = render_canonical_markdown(&msg);
        msg
    }

    pub fn from_run_report(
        bot_id: &str,
        bot_name: &str,
        digest_date: &str,
        sent_at: &str,
        summary_line: &str,
        items: Vec<NotificationItem>,
    ) -> Self {
        let mut msg = Self {
            bot_id: bot_id.to_string(),
            bot_name: bot_name.to_string(),
            digest_date: digest_date.to_string(),
            sent_at: sent_at.to_string(),
            summary_line: summary_line.to_string(),
            highest_severity: Severity::Info,
            items,
            markdown: String::new(),
            is_normal_report: true,
        };
        msg.markdown = render_canonical_markdown(&msg);
        msg
    }

    pub fn from_markdown(
        bot_id: &str,
        title: &str,
        digest_date: &str,
        summary_line: &str,
        markdown: &str,
        sent_at: &str,
    ) -> Self {
        Self {
            bot_id: bot_id.to_string(),
            bot_name: title.to_string(),
            digest_date: digest_date.to_string(),
            sent_at: sent_at.to_string(),
            summary_line: summary_line.to_string(),
            highest_severity: Severity::Info,
            items: Vec::new(),
            markdown: markdown.to_string(),
            is_normal_report: false,
        }
    }
}

fn build_findings_summary_line(findings: &[&Finding]) -> String {
    if findings.is_empty() {
        return "暂无新发现".to_string();
    }
    let mut crit = 0usize;
    let mut high = 0usize;
    let mut med = 0usize;
    let mut low = 0usize;
    let mut info = 0usize;
    for f in findings {
        match f.severity {
            Severity::Critical => crit += 1,
            Severity::High => high += 1,
            Severity::Medium => med += 1,
            Severity::Low => low += 1,
            Severity::Info => info += 1,
        }
    }
    let mut parts = Vec::new();
    if crit > 0 {
        parts.push(format!("严重 {crit}"));
    }
    if high > 0 {
        parts.push(format!("高危 {high}"));
    }
    if med > 0 {
        parts.push(format!("中危 {med}"));
    }
    if low > 0 {
        parts.push(format!("低危 {low}"));
    }
    if info > 0 {
        parts.push(format!("提示 {info}"));
    }
    if parts.is_empty() {
        format!("共 {} 条新发现", findings.len())
    } else {
        format!("共 {} 条新发现（{}）", findings.len(), parts.join(" · "))
    }
}

fn is_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

fn short_time(sent_at: &str) -> String {
    let trimmed = sent_at.trim();
    let without_tz = trimmed
        .split('+')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches('Z');
    without_tz.replace('T', " ")
}

/// Kani-verified (`proof_inv_notif_01`): guarantees total character length (including suffix) <= `max_chars`.
fn truncate_chars(s: &str, max_chars: usize, suffix: &str) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let suf_len = suffix.chars().count();
    if max_chars <= suf_len {
        return s.chars().take(max_chars).collect();
    }
    let keep = max_chars - suf_len;
    let split_idx = s.char_indices().nth(keep).map(|(idx, _)| idx).unwrap_or(s.len());
    format!("{}{}", s[..split_idx].trim_end(), suffix)
}

fn truncate_bytes(s: &str, max_bytes: usize, suffix: &str) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    if max_bytes <= suffix.len() {
        let mut end = max_bytes;
        while end > 0 && !s.is_char_boundary(end) {
            end -= 1;
        }
        return s[..end].to_string();
    }
    let budget = max_bytes - suffix.len();
    let mut end = budget.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{}", s[..end].trim_end(), suffix)
}

fn show_subject(item: &NotificationItem) -> bool {
    let subj = item.subject.trim();
    if subj.is_empty()
        || subj == item.title.trim()
        || subj == "agent_report"
        || subj == "cli"
        || subj.starts_with("cli#")
        || subj.starts_with("step_")
    {
        return false;
    }
    if let Some(url) = item.url.as_deref() {
        if subj == url.trim() {
            return false;
        }
    }
    true
}

fn plain_text_from_markdown(s: &str) -> String {
    let mut out_lines = Vec::new();
    let mut blank_run = 0usize;
    for raw in s.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out_lines.is_empty() {
                out_lines.push(String::new());
            }
            continue;
        }
        blank_run = 0;
        if trimmed.starts_with("```") {
            continue;
        }
        let line = trimmed.trim_start_matches('#').trim_start();
        let line = line.strip_prefix("> ").unwrap_or(line);
        let line = simplify_markdown_links(line)
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        out_lines.push(line.trim().to_string());
    }
    while out_lines.last().is_some_and(String::is_empty) {
        out_lines.pop();
    }
    out_lines.join("\n")
}

fn simplify_markdown_links(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 1..];
        if let Some(mid) = after_open.find("](") {
            let label = &after_open[..mid];
            let after_mid = &after_open[mid + 2..];
            if let Some(end) = after_mid.find(')') {
                let url = after_mid[..end].trim();
                if label.is_empty() {
                    out.push_str(url);
                } else if url.is_empty() {
                    out.push_str(label);
                } else {
                    out.push_str(label);
                    out.push_str(" (");
                    out.push_str(url);
                    out.push(')');
                }
                rest = &after_mid[end + 1..];
                continue;
            }
        }
        out.push('[');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

pub fn render_canonical_markdown(msg: &NotificationMessage) -> String {
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);
    let mut md = format!(
        "# {} {}\n\n> **日期**：{} ｜ **时间**：{} ｜ **概览**：{}\n\n---\n\n",
        style.emoji, msg.bot_name, msg.digest_date, time_str, msg.summary_line
    );
    for (idx, item) in msg.items.iter().enumerate() {
        let item_style = item_style_for(msg, item);
        md.push_str(&format!(
            "### {}. {} [{}] {}\n\n",
            idx + 1,
            item_style.emoji,
            item_style.label,
            item.title
        ));
        if show_subject(item) {
            md.push_str(&format!("- **对象**：`{}`\n", item.subject.trim()));
        }
        let summary = item.summary.trim();
        if !summary.is_empty() {
            if summary.contains('\n') {
                md.push_str(&format!("\n{summary}\n\n"));
            } else {
                md.push_str(&format!("- **详情**：{summary}\n"));
            }
        }
        if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
            md.push_str(&format!("- **链接**：[查看原文]({url})\n"));
        }
        md.push('\n');
    }
    md.push_str(&format!("---\n*由 Faro 自动推送 · {time_str}*\n"));
    md
}

pub fn build_feishu_payload(msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);
    let header_title = truncate_chars(&format!("{} {}", style.emoji, msg.bot_name), 60, "…");
    let header_subtitle =
        truncate_chars(&format!("{} ｜ {}", msg.digest_date, msg.summary_line), 80, "…");

    let mut elements: Vec<Value> = Vec::new();

    if msg.items.is_empty() {
        elements.push(json!({
            "tag": "markdown",
            "content": truncate_chars(
                msg.markdown.trim(),
                6000,
                "\n\n……内容较长已截断，完整内容请查看 Faro 收件箱",
            ),
            "text_size": "normal",
            "text_align": "left"
        }));
    } else {
        const MAX_ITEMS: usize = 10;
        const BUDGET_CHARS: usize = 12_000;
        let mut total_chars = 0usize;
        let mut shown = 0usize;

        for (idx, item) in msg.items.iter().take(MAX_ITEMS).enumerate() {
            let item_style = item_style_for(msg, item);
            let mut block = format!(
                "**{}. {} [{}] {}**",
                idx + 1,
                item_style.emoji,
                item_style.label,
                item.title
            );
            if show_subject(item) {
                block.push_str(&format!("\n\n对象：`{}`", item.subject.trim()));
            }
            let summary = item.summary.trim();
            if !summary.is_empty() {
                let clipped = truncate_chars(summary, 1500, "…");
                block.push_str(&format!("\n\n{clipped}"));
            }
            if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
                block.push_str(&format!("\n\n[查看原文]({url})"));
            }
            if total_chars + block.chars().count() > BUDGET_CHARS && shown > 0 {
                break;
            }
            if shown > 0 {
                elements.push(json!({ "tag": "hr" }));
            }
            total_chars += block.chars().count();
            shown += 1;
            elements.push(json!({
                "tag": "markdown",
                "content": block,
                "text_size": "normal",
                "text_align": "left"
            }));
        }

        if msg.items.len() > shown {
            elements.push(json!({
                "tag": "markdown",
                "content": format!(
                    "……其余 {} 条结论未展开，请查看 Faro 收件箱或完整报告",
                    msg.items.len() - shown
                ),
                "text_size": "notation",
                "text_align": "left"
            }));
        }

        if msg.items.len() == 1 {
            if let Some(url) = msg.items[0]
                .url
                .as_deref()
                .map(str::trim)
                .filter(|u| is_http_url(u))
            {
                elements.push(json!({
                    "tag": "button",
                    "text": { "tag": "plain_text", "content": "查看原文" },
                    "type": "primary",
                    "behaviors": [{
                        "type": "open_url",
                        "default_url": url
                    }]
                }));
            }
        }
    }

    if !elements.is_empty() {
        elements.push(json!({ "tag": "hr" }));
    }
    elements.push(json!({
        "tag": "markdown",
        "content": format!("<font color='grey'>Faro 自动推送 · {time_str}</font>"),
        "text_size": "notation",
        "text_align": "left"
    }));

    json!({
        "msg_type": "interactive",
        "card": {
            "schema": "2.0",
            "config": {
                "width_mode": "fill",
                "enable_forward": true
            },
            "header": {
                "template": style.feishu_template,
                "title": {
                    "tag": "plain_text",
                    "content": header_title
                },
                "subtitle": {
                    "tag": "plain_text",
                    "content": header_subtitle
                }
            },
            "body": {
                "elements": elements
            }
        }
    })
}

pub fn build_dingtalk_payload(msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);
    let card_title = truncate_chars(
        &format!("{} {} · {}", style.emoji, msg.bot_name, msg.summary_line),
        80,
        "…",
    );

    let text = if msg.items.is_empty() {
        truncate_chars(msg.markdown.trim(), 6000, "\n\n……内容较长已截断")
    } else {
        const MAX_ITEMS: usize = 10;
        let mut md = format!(
            "### {} {}\n\n> 日期：{} ｜ {}\n\n---\n\n",
            style.emoji, msg.bot_name, msg.digest_date, msg.summary_line
        );
        for (idx, item) in msg.items.iter().take(MAX_ITEMS).enumerate() {
            let item_style = item_style_for(msg, item);
            md.push_str(&format!(
                "**{}. {} [{}] {}**\n\n",
                idx + 1,
                item_style.emoji,
                item_style.label,
                item.title
            ));
            if show_subject(item) {
                md.push_str(&format!("对象：`{}`\n\n", item.subject.trim()));
            }
            let summary = item.summary.trim();
            if !summary.is_empty() {
                md.push_str(&format!("{}\n\n", truncate_chars(summary, 900, "…")));
            }
            if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
                md.push_str(&format!("[查看原文]({url})\n\n"));
            }
        }
        if msg.items.len() > MAX_ITEMS {
            md.push_str(&format!(
                "……其余 {} 条结论未展开，请查看 Faro 收件箱\n\n",
                msg.items.len() - MAX_ITEMS
            ));
        }
        md.push_str(&format!("---\n\n*由 Faro 自动推送 · {time_str}*"));
        truncate_chars(&md, 6000, "\n\n……内容较长已截断")
    };

    let mut btns: Vec<Value> = Vec::new();
    let mut seen_urls = std::collections::BTreeSet::new();
    for item in &msg.items {
        if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
            if seen_urls.insert(url.to_string()) {
                let label = truncate_chars(&format!("查看：{}", item.title), 24, "…");
                btns.push(json!({ "title": label, "actionURL": url }));
                if btns.len() >= 3 {
                    break;
                }
            }
        }
    }
    if btns.len() == 1 {
        btns[0]["title"] = json!("查看原文");
    }

    if !btns.is_empty() {
        json!({
            "msgtype": "actionCard",
            "actionCard": {
                "title": card_title,
                "text": text,
                "btnOrientation": "0",
                "btns": btns
            }
        })
    } else {
        json!({
            "msgtype": "markdown",
            "markdown": {
                "title": card_title,
                "text": text
            }
        })
    }
}

pub fn build_wecom_payload(msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);
    let raw_content = if msg.items.is_empty() {
        msg.markdown.trim().to_string()
    } else {
        const MAX_ITEMS: usize = 10;
        let mut md = format!(
            "### {} {}\n> <font color=\"comment\">{} ｜ {}</font>\n",
            style.emoji, msg.bot_name, time_str, msg.summary_line
        );
        for (idx, item) in msg.items.iter().take(MAX_ITEMS).enumerate() {
            let item_style = item_style_for(msg, item);
            md.push_str(&format!(
                "\n**{}. <font color=\"{}\">[{}]</font> {}**\n",
                idx + 1,
                item_style.wecom_color,
                item_style.label,
                item.title
            ));
            if show_subject(item) {
                md.push_str(&format!("> 对象：{}\n", item.subject.trim()));
            }
            let summary = item.summary.trim();
            if !summary.is_empty() {
                md.push_str(&format!("{}\n", truncate_chars(summary, 600, "…")));
            }
            if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
                md.push_str(&format!("[查看原文]({url})\n"));
            }
        }
        if msg.items.len() > MAX_ITEMS {
            md.push_str(&format!(
                "\n<font color=\"comment\">……其余 {} 条结论未展开，请查看 Faro 收件箱</font>\n",
                msg.items.len() - MAX_ITEMS
            ));
        }
        md.push_str("\n<font color=\"comment\">由 Faro 自动推送</font>");
        md
    };

    let content = truncate_bytes(
        &raw_content,
        4096,
        "\n\n<font color=\"comment\">……内容较长已截断，完整内容请查看 Faro 收件箱</font>",
    );
    json!({
        "msgtype": "markdown",
        "markdown": {
            "content": content
        }
    })
}

pub fn build_generic_payload(msg: &NotificationMessage) -> Value {
    let items: Vec<Value> = msg
        .items
        .iter()
        .map(|item| {
            let item_style = item_style_for(msg, item);
            json!({
                "severity": item.severity.as_str(),
                "severity_label": item_style.label,
                "title": item.title,
                "subject": item.subject,
                "summary": item.summary,
                "url": item.url,
                "observed_at": item.observed_at,
            })
        })
        .collect();

    json!({
        "bot_id": msg.bot_id,
        "digest_date": msg.digest_date,
        "title": msg.bot_name,
        "summary": msg.summary_line,
        "markdown": msg.markdown,
        "sent_at": msg.sent_at,
        "severity": msg.highest_severity.as_str(),
        "mode": if msg.is_normal_report { "always" } else { "alerts" },
        "status": if msg.is_normal_report { "ok" } else { "alert" },
        "item_count": msg.items.len(),
        "items": items,
    })
}

pub fn build_tuitui_card(
    msg: &NotificationMessage,
    sent_ts: i64,
) -> TuituiOutboundInteractiveMessage {
    const MAX_FIELDS: usize = 8;
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);

    let mut fields = Vec::new();
    for item in msg.items.iter().take(MAX_FIELDS) {
        let item_style = item_style_for(msg, item);
        let mut lines = vec![item.title.clone()];
        if show_subject(item) {
            lines.push(format!("对象：{}", item.subject.trim()));
        }
        let clean_summary = plain_text_from_markdown(item.summary.trim());
        if !clean_summary.is_empty() {
            lines.push(truncate_chars(&clean_summary, 400, "…"));
        }
        fields.push(TuituiInteractiveField {
            name: Some(format!("{} [{}]", item_style.emoji, item_style.label)),
            text: Some(lines.join("\n")),
            ..Default::default()
        });
    }
    if msg.items.len() > MAX_FIELDS {
        fields.push(TuituiInteractiveField {
            name: Some("更多".to_string()),
            text: Some(format!(
                "其余 {} 条结论请查看 Faro 收件箱",
                msg.items.len() - MAX_FIELDS
            )),
            ..Default::default()
        });
    }

    let mut first_url: Option<String> = None;
    let mut actions = Vec::new();
    let mut seen_urls = std::collections::BTreeSet::new();
    for (idx, item) in msg.items.iter().enumerate() {
        if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
            if first_url.is_none() {
                first_url = Some(url.to_string());
            }
            if seen_urls.insert(url.to_string()) && actions.len() < 2 {
                let btn_text = if actions.is_empty() && msg.items.len() == 1 {
                    "查看原文".to_string()
                } else {
                    truncate_chars(&format!("查看：{}", item.title), 16, "…")
                };
                actions.push(TuituiInteractiveAction {
                    text: btn_text,
                    name: format!("open_url_{idx}"),
                    color: Some("#FFFFFF".to_string()),
                    bgcolor: Some("#3873FA".to_string()),
                    business: Some(TuituiInteractiveBusiness {
                        name: "web".to_string(),
                        data: Some(TuituiInteractiveBusinessData {
                            url: Some(url.to_string()),
                            mobile_url: Some(url.to_string()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
        }
    }

    TuituiOutboundInteractiveMessage {
        url: first_url.clone(),
        mobile_url: first_url,
        summary: Some(truncate_chars(
            &format!("[Faro] {} · {}", msg.bot_name, msg.summary_line),
            100,
            "…",
        )),
        head: Some(TuituiInteractiveHead {
            text: format!("{} {}", style.emoji, msg.bot_name),
            bgcolor: Some(style.tuitui_bgcolor.to_string()),
            tcolor: Some("#FFFFFF".to_string()),
            ..Default::default()
        }),
        body: Some(TuituiInteractiveBody {
            title: Some(msg.summary_line.clone()),
            content: Some(format!("日期：{} ｜ 时间：{}", msg.digest_date, time_str)),
            ..Default::default()
        }),
        fields,
        footer: vec![TuituiInteractiveFooter {
            text: Some(format!("Faro · {}", msg.digest_date)),
            ts: Some(sent_ts),
            rtext: Some(if msg.is_normal_report {
                "运行正常".to_string()
            } else {
                format!("{} 条结论", msg.items.len())
            }),
            ..Default::default()
        }],
        action: actions,
        ..Default::default()
    }
}

pub fn tuitui_should_use_interactive(msg: &NotificationMessage) -> bool {
    if msg.items.is_empty() || msg.is_normal_report || msg.items.len() > 3 {
        return false;
    }
    msg.items.iter().all(|item| {
        let trimmed = item.summary.trim();
        let line_count = trimmed.lines().filter(|l| !l.trim().is_empty()).count();
        line_count <= 2 && trimmed.chars().count() <= 120
    })
}

fn format_tuitui_cli_meta(first_line: &str) -> String {
    let parts: Vec<String> = first_line
        .split(" · ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|seg| {
            if let Some((k, v)) = seg.split_once('：') {
                if k == "指标" {
                    format!("**{k}**：`{v}`")
                } else {
                    format!("**{k}**：{v}")
                }
            } else if let Some(v) = seg.strip_prefix("耗时 ") {
                format!("**耗时**：{v}")
            } else if seg.starts_with("退出码 ") {
                format!("**状态**：`{seg}`")
            } else {
                seg.to_string()
            }
        })
        .collect();
    if parts.is_empty() {
        first_line.to_string()
    } else {
        parts.join(" ｜ ")
    }
}

fn looks_like_rich_markdown(text: &str) -> bool {
    text.contains("**")
        || text.lines().any(|line| {
            let t = line.trim_start();
            t.starts_with("```")
                || t.starts_with("# ")
                || t.starts_with("## ")
                || t.starts_with("### ")
                || t.starts_with("- ")
                || t.starts_with("* ")
                || t.starts_with("> ")
        })
}

fn append_tuitui_item_summary(md: &mut String, raw_summary: &str) {
    let summary = raw_summary.trim();
    if summary.is_empty() {
        return;
    }
    let (first_line, rest) = summary.split_once('\n').unwrap_or((summary, ""));
    let is_cli_meta = first_line.starts_with("状态：") || first_line.starts_with("退出码 ");
    if is_cli_meta {
        md.push_str(&format!("- {}\n", format_tuitui_cli_meta(first_line)));
        let body = rest.trim();
        if !body.is_empty() {
            if looks_like_rich_markdown(body) {
                md.push_str(&format!("\n{body}\n\n"));
            } else {
                md.push_str(&format!("\n```text\n{body}\n```\n\n"));
            }
        }
        return;
    }
    if summary.contains('\n') {
        md.push_str(&format!("\n{summary}\n\n"));
    } else {
        md.push_str(&format!("- **详情**：{summary}\n"));
    }
}

pub fn build_tuitui_markdown(msg: &NotificationMessage) -> String {
    if msg.items.is_empty() {
        let trimmed = msg.markdown.trim();
        return if trimmed.starts_with("# ") {
            trimmed.to_string()
        } else if msg.summary_line.trim().is_empty() {
            format!("# {} ({})\n\n{}", msg.bot_name, msg.digest_date, trimmed)
        } else {
            format!(
                "# {} ({})\n\n> {}\n\n{}",
                msg.bot_name, msg.digest_date, msg.summary_line, trimmed
            )
        };
    }

    const MAX_MARKDOWN_ITEMS: usize = 10;
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);
    let mut md = format!(
        "## {} {}\n\n> **概览**：{}\n> **时间**：{}\n\n---\n\n",
        style.emoji, msg.bot_name, msg.summary_line, time_str
    );

    for (idx, item) in msg.items.iter().take(MAX_MARKDOWN_ITEMS).enumerate() {
        let item_style = item_style_for(msg, item);
        if msg.items.len() > 1 {
            md.push_str(&format!(
                "### {}. {} [{}] {}\n\n",
                idx + 1,
                item_style.emoji,
                item_style.label,
                item.title
            ));
        } else {
            md.push_str(&format!(
                "### {} [{}] {}\n\n",
                item_style.emoji, item_style.label, item.title
            ));
        }
        if show_subject(item) {
            md.push_str(&format!("- **对象**：`{}`\n", item.subject.trim()));
        }
        append_tuitui_item_summary(&mut md, &item.summary);
        if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
            md.push_str(&format!("- **链接**：[查看原文]({url})\n"));
        }
        md.push('\n');
    }

    if msg.items.len() > MAX_MARKDOWN_ITEMS {
        md.push_str(&format!(
            "> 其余 {} 条结论请查看 Faro 收件箱\n\n",
            msg.items.len() - MAX_MARKDOWN_ITEMS
        ));
    }
    md.push_str(&format!("---\n*由 Faro 自动推送 · {time_str}*"));
    truncate_chars(
        &md,
        4000,
        "\n\n……内容较长已截断，完整内容请查看 Faro 收件箱",
    )
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn discord_embed_color(msg: &NotificationMessage) -> u32 {
    if msg.is_normal_report {
        0x16A34A
    } else {
        match msg.highest_severity {
            Severity::Critical => 0xD93025,
            Severity::High => 0xE67700,
            Severity::Medium => 0xD97706,
            Severity::Low => 0x2563EB,
            Severity::Info => 0x3873FA,
        }
    }
}

fn build_slack_payload(msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let header_text = truncate_chars(&format!("{} {}", style.emoji, msg.bot_name), 150, "…");
    let time_str = short_time(&msg.sent_at);
    let mut blocks = vec![
        json!({
            "type": "header",
            "text": { "type": "plain_text", "text": header_text, "emoji": true }
        }),
        json!({
            "type": "context",
            "elements": [{
                "type": "mrkdwn",
                "text": format!("*{}*  ·  {}", msg.summary_line, time_str)
            }]
        }),
    ];

    if msg.items.is_empty() {
        let body = truncate_chars(msg.markdown.trim(), 2900, "\n…（更多请查看 Faro 收件箱）");
        blocks.push(json!({
            "type": "section",
            "text": { "type": "mrkdwn", "text": body }
        }));
    } else {
        for item in msg.items.iter().take(8) {
            let item_style = item_style_for(msg, item);
            let mut text = format!("*{} [{}] {}*", item_style.emoji, item_style.label, item.title);
            if show_subject(item) {
                text.push_str(&format!("\n`{}`", item.subject.trim()));
            }
            if !item.summary.trim().is_empty() {
                text.push('\n');
                text.push_str(&truncate_chars(item.summary.trim(), 1200, "…"));
            }
            if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
                text.push_str(&format!("\n<{url}|查看详情>"));
            }
            blocks.push(json!({
                "type": "section",
                "text": { "type": "mrkdwn", "text": truncate_chars(&text, 2900, "…") }
            }));
        }
        if msg.items.len() > 8 {
            blocks.push(json!({
                "type": "context",
                "elements": [{
                    "type": "mrkdwn",
                    "text": format!("其余 {} 条结论请查看 Faro 收件箱", msg.items.len() - 8)
                }]
            }));
        }
    }

    json!({
        "text": format!("{} {} — {}", style.emoji, msg.bot_name, msg.summary_line),
        "blocks": blocks
    })
}

fn build_discord_payload(msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let title = truncate_chars(&format!("{} {}", style.emoji, msg.bot_name), 250, "…");
    let mut description = msg.summary_line.clone();
    let mut fields = Vec::new();

    if msg.items.is_empty() {
        let body = truncate_chars(msg.markdown.trim(), 3800, "\n…（更多请查看 Faro 收件箱）");
        if !body.is_empty() {
            description = body;
        }
    } else if msg.items.len() == 1 {
        let item = &msg.items[0];
        let item_style = item_style_for(msg, item);
        let mut body = format!("**{} [{}] {}**\n", item_style.emoji, item_style.label, item.title);
        if show_subject(item) {
            body.push_str(&format!("`{}`\n", item.subject.trim()));
        }
        if !item.summary.trim().is_empty() {
            body.push_str(item.summary.trim());
        }
        if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
            body.push_str(&format!("\n[查看详情]({url})"));
        }
        description = truncate_chars(&body, 3800, "\n…（更多请查看 Faro 收件箱）");
    } else {
        const TOTAL_EMBED_BUDGET: usize = 5600;
        let mut used = title.chars().count()
            + description.chars().count()
            + 32; // footer reservation
        for item in msg.items.iter().take(10) {
            let remaining = TOTAL_EMBED_BUDGET.saturating_sub(used);
            if remaining < 64 {
                break;
            }
            let item_style = item_style_for(msg, item);
            let name = truncate_chars(
                &format!("{} [{}] {}", item_style.emoji, item_style.label, item.title),
                250.min(remaining / 2),
                "…",
            );
            let val_budget = remaining
                .saturating_sub(name.chars().count())
                .min(1000);
            if val_budget < 16 {
                break;
            }
            let mut val = String::new();
            if show_subject(item) {
                val.push_str(&format!("`{}`\n", item.subject.trim()));
            }
            if !item.summary.trim().is_empty() {
                val.push_str(&truncate_chars(item.summary.trim(), 900, "…"));
            } else {
                val.push('—');
            }
            if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
                val.push_str(&format!("\n[查看详情]({url})"));
            }
            let final_val = truncate_chars(&val, val_budget, "…");
            used += name.chars().count() + final_val.chars().count();
            fields.push(json!({
                "name": name,
                "value": final_val,
                "inline": false
            }));
        }
    }

    let mut embed = json!({
        "title": title,
        "description": description,
        "color": discord_embed_color(msg),
        "footer": { "text": format!("Faro · {}", short_time(&msg.sent_at)) }
    });
    if !fields.is_empty() {
        embed["fields"] = Value::Array(fields);
    }
    json!({
        "embeds": [embed]
    })
}

fn build_telegram_payload(chat_id: &str, msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let time_str = short_time(&msg.sent_at);
    let mut text = format!(
        "<b>{} {}</b>\n<i>{}</i> · {}\n",
        style.emoji,
        escape_html(&msg.bot_name),
        escape_html(&msg.summary_line),
        escape_html(&time_str)
    );

    if msg.items.is_empty() {
        if !msg.markdown.trim().is_empty() {
            text.push('\n');
            text.push_str(&escape_html(&truncate_chars(
                msg.markdown.trim(),
                3200,
                "\n…",
            )));
        }
    } else {
        const TELEGRAM_BUDGET: usize = 3850;
        const FOOTER_RESERVE: usize = 48;
        let mut omitted = 0usize;
        for (idx, item) in msg.items.iter().enumerate() {
            if idx >= 8 {
                omitted = msg.items.len() - idx;
                break;
            }
            let item_style = item_style_for(msg, item);
            let mut block = format!(
                "\n<b>{} [{}] {}</b>",
                item_style.emoji,
                item_style.label,
                escape_html(&item.title)
            );
            if show_subject(item) {
                block.push_str(&format!("\n<code>{}</code>", escape_html(item.subject.trim())));
            }
            let mut link_part = String::new();
            if let Some(url) = item.url.as_deref().map(str::trim).filter(|u| is_http_url(u)) {
                link_part = format!("\n<a href=\"{}\">查看详情</a>", escape_html(url));
            }
            let current_len = text.chars().count();
            let base_len = block.chars().count() + link_part.chars().count() + 1;
            let available = TELEGRAM_BUDGET.saturating_sub(current_len + FOOTER_RESERVE);
            if base_len > available {
                omitted = msg.items.len() - idx;
                break;
            }
            if !item.summary.trim().is_empty() {
                let raw_budget = (available - base_len).min(900);
                if raw_budget > 8 {
                    let mut summary = truncate_chars(item.summary.trim(), raw_budget, "…");
                    while !summary.is_empty()
                        && escape_html(&summary).chars().count() > available - base_len
                    {
                        let next_max = summary.chars().count().saturating_sub(16);
                        if next_max == 0 {
                            summary.clear();
                            break;
                        }
                        summary = truncate_chars(item.summary.trim(), next_max, "…");
                    }
                    if !summary.is_empty() {
                        block.push('\n');
                        block.push_str(&escape_html(&summary));
                    }
                }
            }
            block.push_str(&link_part);
            block.push('\n');
            text.push_str(&block);
        }
        if omitted > 0 {
            text.push_str(&format!(
                "\n<i>其余 {omitted} 条结论请查看 Faro 收件箱</i>"
            ));
        }
    }

    json!({
        "chat_id": chat_id,
        "text": text,
        "parse_mode": "HTML",
        "disable_web_page_preview": true
    })
}

fn build_bark_payload(msg: &NotificationMessage) -> Value {
    let style = message_style(msg);
    let title = format!("{} {}", style.emoji, msg.bot_name);
    let mut body = msg.summary_line.clone();
    if let Some(first) = msg.items.first() {
        let summary = truncate_chars(first.summary.trim(), 600, "…");
        if !summary.is_empty() {
            body = format!("{}\n{}", first.title, summary);
        } else {
            body = first.title.clone();
        }
        if msg.items.len() > 1 {
            body.push_str(&format!("\n（共 {} 条结论）", msg.items.len()));
        }
    } else if !msg.markdown.trim().is_empty() {
        body = truncate_chars(msg.markdown.trim(), 700, "…");
    }

    let level = if !msg.is_normal_report && msg.highest_severity >= Severity::High {
        "timeSensitive"
    } else {
        "active"
    };
    let mut payload = json!({
        "title": truncate_chars(&title, 120, "…"),
        "body": truncate_chars(&body, 1000, "…"),
        "group": "Faro",
        "level": level,
    });
    if let Some(url) = msg
        .items
        .iter()
        .filter_map(|i| i.url.as_deref().map(str::trim))
        .find(|u| is_http_url(u))
    {
        payload["url"] = Value::String(url.to_string());
    }
    payload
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
    let now_iso = format_local_sec(local_now());
    let msg = NotificationMessage::from_markdown(
        bot_id,
        title,
        digest_date,
        summary_line,
        markdown,
        &now_iso,
    );
    deliver_notification(
        &msg,
        content_hash,
        settings,
        db,
        http,
        reports_dir,
        dry_run,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn deliver_notification(
    msg: &NotificationMessage,
    content_hash: &str,
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    reports_dir: &Path,
    dry_run: bool,
    daily_webhook_dedupe: bool,
) -> anyhow::Result<Vec<DeliveryResult>> {
    let channels: Vec<String> = if settings.notify_channels.is_empty() {
        vec!["file".to_string()]
    } else {
        settings.notify_channels.clone()
    };

    let mut results = Vec::new();
    let now_local = local_now();
    let now_iso = if msg.sent_at.trim().is_empty() {
        format_local_sec(now_local)
    } else {
        msg.sent_at.clone()
    };
    let sent_ts = now_local.timestamp();
    let bot_id = msg.bot_id.as_str();
    let digest_date = msg.digest_date.as_str();

    for raw_ch in channels {
        let ch = normalize_channel_id(&raw_ch);
        if ch.is_empty() {
            continue;
        }
        let delivery_channel_key = format!("{bot_id}:{ch}");

        if ch == "file" {
            crate::config::validate_safe_path_segment("Bot ID", bot_id)?;
            crate::config::validate_date_str(digest_date)?;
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
            std::fs::write(&file_path, &msg.markdown)?;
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
                    msg,
                    content_hash,
                    settings,
                    db,
                    bot_id,
                    dry_run,
                    daily_webhook_dedupe,
                    &now_iso,
                    sent_ts,
                )
                .await?,
            );
            continue;
        }

        let is_telegram_target = ch == "telegram"
            || settings.delivery_targets.iter().any(|target| {
                target.id.trim().eq_ignore_ascii_case(&ch)
                    && target.channel.trim().eq_ignore_ascii_case("telegram")
            });
        if is_telegram_target {
            results.push(
                send_telegram(
                    &ch,
                    msg,
                    content_hash,
                    settings,
                    db,
                    http,
                    bot_id,
                    dry_run,
                    daily_webhook_dedupe,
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

        let payload = match kind.as_str() {
            "feishu" => build_feishu_payload(msg),
            "dingtalk" => build_dingtalk_payload(msg),
            "wecom" => build_wecom_payload(msg),
            "slack" => build_slack_payload(msg),
            "discord" => build_discord_payload(msg),
            "bark" => build_bark_payload(msg),
            _ => build_generic_payload(msg),
        };
        results.push(
            post_and_record_webhook(
                http,
                db,
                &ch,
                &kind,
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
}

pub(crate) fn normalize_channel_id(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "file" | "feishu" | "dingtalk" | "wecom" | "slack" | "discord" | "telegram" | "bark"
        | "generic" | "tuitui" => lower,
        _ => trimmed.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_telegram(
    channel_id: &str,
    msg: &NotificationMessage,
    content_hash: &str,
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    bot_id: &str,
    dry_run: bool,
    daily_dedupe: bool,
    now_iso: &str,
) -> anyhow::Result<DeliveryResult> {
    let digest_date = msg.digest_date.as_str();
    let key = format!("{bot_id}:{channel_id}");
    let target = settings.delivery_targets.iter().find(|target| {
        target.id.trim().eq_ignore_ascii_case(channel_id)
            || target.channel.eq_ignore_ascii_case(channel_id)
    });
    let Some(target) = target else {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: "未配置 Telegram 投递目标".to_string(),
        });
    };
    if !target.enabled && !dry_run {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: format!("投递目标「{}」已暂停", target.name),
        });
    }
    let token = target.app_secret.trim();
    let chat_id = target.target.trim();
    if token.is_empty() || chat_id.is_empty() {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: "Telegram 目标缺少 Bot Token 或 Chat ID".to_string(),
        });
    }
    if daily_dedupe && !dry_run && db.has_sent_delivery(digest_date, &key)? {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "skipped_duplicate".to_string(),
            detail: format!("already sent for {digest_date}"),
        });
    }
    let api_base = if target.url.trim().is_empty() {
        "https://api.telegram.org"
    } else {
        target.url.trim().trim_end_matches('/')
    };
    let endpoint = format!("{api_base}/bot{token}/sendMessage");
    let payload = build_telegram_payload(chat_id, msg);
    let preview = serde_json::to_string(&payload).unwrap_or_default();
    if dry_run {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "preview".to_string(),
            detail: truncate_chars(&preview, 240, "…"),
        });
    }

    match http.post_json(&endpoint, &payload, &[], None).await {
        Ok(body) => {
            if let Err(err) = check_webhook_response("telegram", &body) {
                let err_str = crate::privacy::output(&err.to_string(), [token]);
                let _ = db.record_delivery(
                    digest_date,
                    &key,
                    "failed",
                    content_hash,
                    &preview,
                    Some(&err_str),
                    now_iso,
                );
                return Ok(DeliveryResult {
                    channel_id: channel_id.to_string(),
                    status: "failed".to_string(),
                    detail: err_str,
                });
            }
            let _ = db.record_delivery(
                digest_date,
                &key,
                "sent",
                content_hash,
                &preview,
                None,
                now_iso,
            );
            Ok(DeliveryResult {
                channel_id: channel_id.to_string(),
                status: "sent".to_string(),
                detail: "delivered".to_string(),
            })
        }
        Err(err) => {
            let err_str = crate::privacy::output(&err.to_string(), [token]);
            let _ = db.record_delivery(
                digest_date,
                &key,
                "failed",
                content_hash,
                &preview,
                Some(&err_str),
                now_iso,
            );
            Ok(DeliveryResult {
                channel_id: channel_id.to_string(),
                status: "failed".to_string(),
                detail: err_str,
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_tuitui(
    channel_id: &str,
    msg: &NotificationMessage,
    content_hash: &str,
    settings: &AppSettings,
    db: &Database,
    bot_id: &str,
    dry_run: bool,
    daily_dedupe: bool,
    now_iso: &str,
    sent_ts: i64,
) -> anyhow::Result<DeliveryResult> {
    let digest_date = msg.digest_date.as_str();
    let key = format!("{bot_id}:{channel_id}");
    let target = settings.delivery_targets.iter().find(|target| {
        target.id.trim().eq_ignore_ascii_case(channel_id)
            || target.channel.eq_ignore_ascii_case(channel_id)
    });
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
    if target.app_id.trim().is_empty()
        || target.app_secret.trim().is_empty()
        || target.target.trim().is_empty()
    {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "disabled".to_string(),
            detail: "推推目标缺少 App ID、App Secret 或接收目标".to_string(),
        });
    }
    if daily_dedupe && !dry_run && db.has_sent_delivery(digest_date, &key)? {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "skipped_duplicate".to_string(),
            detail: format!("already sent for {digest_date}"),
        });
    }

    let use_interactive = tuitui_should_use_interactive(msg);
    let (card_opt, text_opt, preview) = if use_interactive {
        let card = build_tuitui_card(msg, sent_ts);
        let preview = serde_json::to_string(&card).unwrap_or_default();
        (Some(card), None, preview)
    } else {
        let md = build_tuitui_markdown(msg);
        (None, Some(md.clone()), md)
    };

    if dry_run {
        return Ok(DeliveryResult {
            channel_id: channel_id.to_string(),
            status: "preview".to_string(),
            detail: truncate_chars(&preview, 240, "…"),
        });
    }

    let to = match target.target_kind.trim().to_ascii_lowercase().as_str() {
        "uid" => ToTarget::uid(target.target.trim())?,
        "group" => ToTarget::group(target.target.trim())?,
        _ => ToTarget::account(target.target.trim())?,
    };
    let client = cached_tuitui_client(target.app_id.trim(), target.app_secret.trim());
    let send_res = if let Some(card) = card_opt.as_ref() {
        client.im().send_interactive(&to, card).await
    } else {
        client
            .im()
            .send_text(SendImTextOptions::new(to, text_opt.unwrap_or_default()))
            .await
    };
    let detail = match send_res {
        Ok(_) => {
            db.record_delivery(
                digest_date,
                &key,
                "sent",
                content_hash,
                &preview,
                None,
                now_iso,
            )?;
            "delivered".to_string()
        }
        Err(err) => {
            let detail = crate::privacy::output(&err.to_string(), [target.app_secret.trim()]);
            db.record_delivery(
                digest_date,
                &key,
                "failed",
                content_hash,
                &preview,
                Some(&detail),
                now_iso,
            )?;
            return Ok(DeliveryResult {
                channel_id: channel_id.to_string(),
                status: "failed".to_string(),
                detail,
            });
        }
    };
    Ok(DeliveryResult {
        channel_id: channel_id.to_string(),
        status: "sent".to_string(),
        detail,
    })
}

fn cached_tuitui_client(app_id: &str, app_secret: &str) -> std::sync::Arc<TuituiBotClient> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<(String, String), Arc<TuituiBotClient>>>> = OnceLock::new();
    let key = (app_id.to_string(), app_secret.to_string());
    let mut guard = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(
        guard
            .entry(key)
            .or_insert_with(|| Arc::new(TuituiBotClient::new(app_id, app_secret))),
    )
}

fn resolve_webhook_channel<'a>(ch: &str, settings: &'a AppSettings) -> Option<ResolvedWebhook<'a>> {
    // INV-NOTIF-03: Prefer exact target `id` match over generic `channel` type match.
    let target = settings
        .delivery_targets
        .iter()
        .find(|t| !t.id.trim().is_empty() && t.id.trim().eq_ignore_ascii_case(ch))
        .or_else(|| {
            settings
                .delivery_targets
                .iter()
                .find(|t| !t.channel.trim().is_empty() && t.channel.trim().eq_ignore_ascii_case(ch))
        })?;
    Some(ResolvedWebhook::Target {
        name: target.name.trim(),
        kind: target.channel.trim(),
        url: target.url.trim(),
        enabled: target.enabled,
    })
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

    let ResolvedWebhook::Target {
        name,
        kind,
        url,
        enabled,
    } = resolved;

    if !enabled && !dry_run {
        let label = if name.is_empty() { ch } else { name };
        return Ok(Err(DeliveryResult {
            channel_id: ch.to_string(),
            status: "disabled".to_string(),
            detail: format!("投递目标「{label}」已暂停"),
        }));
    }

    if daily_dedupe && !dry_run && db.has_sent_delivery(digest_date, delivery_channel_key)? {
        return Ok(Err(DeliveryResult {
            channel_id: ch.to_string(),
            status: "skipped_duplicate".to_string(),
            detail: format!("already sent for {digest_date}"),
        }));
    }

    if url.is_empty() {
        let label = if name.is_empty() { ch } else { name };
        return Ok(Err(DeliveryResult {
            channel_id: ch.to_string(),
            status: "disabled".to_string(),
            detail: format!("投递目标「{label}」未配置 Webhook URL"),
        }));
    }

    Ok(Ok((kind.to_ascii_lowercase(), url.to_string())))
}

pub fn check_webhook_response(channel_kind: &str, body: &Value) -> anyhow::Result<()> {
    let Some(obj) = body.as_object() else {
        return Ok(());
    };
    match channel_kind.trim().to_ascii_lowercase().as_str() {
        "feishu" => {
            if let Some(code) = obj.get("code").and_then(Value::as_i64) {
                if code != 0 {
                    let msg = obj
                        .get("msg")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    anyhow::bail!("feishu rejected message (code {code}): {msg}");
                }
            }
            if let Some(code) = obj.get("StatusCode").and_then(Value::as_i64) {
                if code != 0 {
                    let msg = obj
                        .get("StatusMessage")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    anyhow::bail!("feishu rejected message (StatusCode {code}): {msg}");
                }
            }
        }
        "dingtalk" | "wecom" => {
            if let Some(code) = obj.get("errcode").and_then(Value::as_i64) {
                if code != 0 {
                    let msg = obj
                        .get("errmsg")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    anyhow::bail!("{channel_kind} rejected message (errcode {code}): {msg}");
                }
            }
        }
        "bark" => {
            if let Some(code) = obj.get("code").and_then(Value::as_i64) {
                if code != 200 {
                    let msg = obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown error");
                    anyhow::bail!("bark rejected message (code {code}): {msg}");
                }
            }
        }
        "telegram" if obj.get("ok").and_then(Value::as_bool) == Some(false) => {
            let desc = obj
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            anyhow::bail!("telegram rejected message: {desc}");
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn post_and_record_webhook(
    http: &HttpClient,
    db: &Database,
    channel_id: &str,
    channel_kind: &str,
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
        Ok(body) => {
            if let Err(err) = check_webhook_response(channel_kind, &body) {
                let err_str = crate::privacy::output(&err.to_string(), [webhook_url]);
                let _ = db.record_delivery(
                    digest_date,
                    delivery_channel_key,
                    "failed",
                    content_hash,
                    &preview,
                    Some(&err_str),
                    now_iso,
                );
                return DeliveryResult {
                    channel_id: channel_id.to_string(),
                    status: "failed".to_string(),
                    detail: err_str,
                };
            }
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
            let err_str = crate::privacy::output(&err.to_string(), [webhook_url]);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Provenance;

    fn sample_finding(
        severity: Severity,
        title: &str,
        subject: &str,
        summary: &str,
        url: Option<&str>,
    ) -> Finding {
        Finding {
            id: format!("f_{title}"),
            bot_id: "bot_1".to_string(),
            kind: "http_probe".to_string(),
            subject: subject.to_string(),
            severity,
            title: title.to_string(),
            summary: summary.to_string(),
            url: url.map(str::to_string),
            attributes: json!({}),
            confidence: 1.0,
            provenance: Provenance::Rule,
            state: "new".to_string(),
            fingerprint: "fp_1".to_string(),
            first_seen_at: "2026-12-16T11:20:00+08:00".to_string(),
            last_seen_at: "2026-12-16T11:20:00+08:00".to_string(),
        }
    }

    #[test]
    fn feishu_card_uses_interactive_template_and_action_button() {
        let f1 = sample_finding(
            Severity::Critical,
            "核心接口中断",
            "https://api.example.com/health",
            "目标：核心 API · 状态码 503 · 原因：HTTP 503，预期 200",
            Some("https://api.example.com/health"),
        );
        let msg = NotificationMessage::from_findings(
            "bot_site",
            "官网可用性巡检",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &[&f1],
        );
        let payload = build_feishu_payload(&msg);
        assert_eq!(payload["msg_type"], "interactive");
        assert_eq!(payload["card"]["schema"], "2.0");
        assert_eq!(payload["card"]["config"]["width_mode"], "fill");
        assert_eq!(payload["card"]["header"]["template"], "red");
        let title = payload["card"]["header"]["title"]["content"]
            .as_str()
            .unwrap();
        assert!(title.contains("官网可用性巡检"));
        let subtitle = payload["card"]["header"]["subtitle"]["content"]
            .as_str()
            .unwrap();
        assert!(subtitle.contains("2026-12-16"));
        let elements = payload["card"]["body"]["elements"].as_array().unwrap();
        assert!(elements.iter().any(|el| {
            el["tag"] == "markdown"
                && el["content"]
                    .as_str()
                    .is_some_and(|c| c.contains("核心接口中断") && c.contains("状态码 503"))
        }));
        assert!(elements.iter().any(|el| {
            el["tag"] == "button"
                && el["behaviors"][0]["type"] == "open_url"
                && el["behaviors"][0]["default_url"] == "https://api.example.com/health"
        }));
        assert!(elements
            .iter()
            .all(|el| el["tag"] != "note" && el["tag"] != "action"));
        assert_eq!(elements.last().unwrap()["tag"], "markdown");
        assert_eq!(elements.last().unwrap()["text_size"], "notation");

        // >10 items adds overflow note and respects cap.
        let many: Vec<Finding> = (0..12)
            .map(|i| {
                sample_finding(
                    Severity::High,
                    &format!("告警 {i}"),
                    &format!("svc-{i}"),
                    "触发条件",
                    None,
                )
            })
            .collect();
        let refs: Vec<&Finding> = many.iter().collect();
        let many_msg = NotificationMessage::from_findings(
            "bot_site",
            "批量巡检",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &refs,
        );
        let many_payload = build_feishu_payload(&many_msg);
        assert_eq!(many_payload["card"]["schema"], "2.0");
        assert_eq!(many_payload["card"]["header"]["template"], "orange");
        let many_elements = many_payload["card"]["body"]["elements"].as_array().unwrap();
        assert!(many_elements.iter().any(|el| {
            el["tag"] == "markdown"
                && el["content"]
                    .as_str()
                    .is_some_and(|c| c.contains("其余 2 条结论未展开"))
        }));
    }

    #[test]
    fn dingtalk_uses_action_card_with_links_and_markdown_without_links() {
        let with_url = sample_finding(
            Severity::High,
            "接口不可用",
            "api",
            "目标：核心 API · 状态码 503",
            Some("https://api.example.com/health"),
        );
        let msg_url = NotificationMessage::from_findings(
            "bot_site",
            "官网巡检",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &[&with_url],
        );
        let card_payload = build_dingtalk_payload(&msg_url);
        assert_eq!(card_payload["msgtype"], "actionCard");
        assert_eq!(card_payload["actionCard"]["btns"][0]["title"], "查看原文");
        assert_eq!(
            card_payload["actionCard"]["btns"][0]["actionURL"],
            "https://api.example.com/health"
        );
        assert!(card_payload["actionCard"]["text"]
            .as_str()
            .unwrap()
            .contains("状态码 503"));

        let no_url = sample_finding(Severity::Medium, "延迟升高", "web", "耗时 1200ms", None);
        let msg_no_url = NotificationMessage::from_findings(
            "bot_site",
            "官网巡检",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &[&no_url],
        );
        let md_payload = build_dingtalk_payload(&msg_no_url);
        assert_eq!(md_payload["msgtype"], "markdown");
        assert!(md_payload["markdown"]["text"]
            .as_str()
            .unwrap()
            .contains("延迟升高"));
    }

    #[test]
    fn wecom_markdown_uses_color_tags_and_enforces_4096_byte_limit() {
        let long_summary = "中文异常详情".repeat(400);
        let f = sample_finding(
            Severity::High,
            "磁盘告警",
            "prod-node-1",
            &long_summary,
            Some("https://ops.example.com/1"),
        );
        let msg = NotificationMessage::from_findings(
            "bot_ops",
            "服务器巡检",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &[&f],
        );
        let payload = build_wecom_payload(&msg);
        assert_eq!(payload["msgtype"], "markdown");
        let content = payload["markdown"]["content"].as_str().unwrap();
        assert!(content.len() <= 4096);
        assert!(content.contains("<font color=\"warning\">[高危]</font>"));
        assert!(content.contains("prod-node-1"));
    }

    #[test]
    fn tuitui_card_builds_head_fields_web_action_and_strips_markdown() {
        let f = sample_finding(
            Severity::High,
            "竞品周报",
            "agent_report",
            "### 本周重点\n**发布新功能**，详见 [公告](https://example.com/post) 与 `api/v2`。\n```text\nstderr line\n```",
            Some("https://example.com/post"),
        );
        let msg = NotificationMessage::from_findings(
            "bot_agent",
            "竞品动态日报",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &[&f],
        );
        let card = build_tuitui_card(&msg, 1_797_391_200);
        let value = serde_json::to_value(&card).unwrap();
        assert_eq!(value["head"]["bgcolor"], "#E67700");
        assert!(value["head"]["text"]
            .as_str()
            .unwrap()
            .contains("竞品动态日报"));
        assert_eq!(value["body"]["title"], "共 1 条新发现（高危 1）");
        let field_text = value["fields"][0]["text"].as_str().unwrap();
        assert!(!field_text.contains("**"));
        assert!(!field_text.contains("###"));
        assert!(!field_text.contains("```"));
        assert!(!field_text.lines().any(|l| l.trim() == "text"));
        assert!(field_text.contains("stderr line"));
        assert!(field_text.contains("发布新功能"));
        assert!(field_text.contains("公告 (https://example.com/post)"));
        assert_eq!(value["action"][0]["business"]["name"], "web");
        assert_eq!(
            value["action"][0]["business"]["data"]["url"],
            "https://example.com/post"
        );
        assert_eq!(value["footer"][0]["ts"], 1_797_391_200);
    }

    #[test]
    fn tuitui_markdown_fallback_does_not_duplicate_heading() {
        let msg = NotificationMessage::from_markdown(
            "bot_1",
            "每日摘要",
            "2026-12-16",
            "1 条新发现",
            "# 每日摘要 (2026-12-16)\n\n正文内容",
            "2026-12-16T11:20:00+08:00",
        );
        let out = build_tuitui_markdown(&msg);
        assert_eq!(out.matches("# 每日摘要").count(), 1);
        assert_eq!(out, "# 每日摘要 (2026-12-16)\n\n正文内容");
    }

    #[test]
    fn generic_payload_preserves_legacy_fields_and_adds_structured_items() {
        let f = sample_finding(
            Severity::Medium,
            "延迟偏高",
            "https://www.example.com/",
            "耗时 1280ms",
            Some("https://www.example.com/"),
        );
        let msg = NotificationMessage::from_findings(
            "bot_site",
            "官网巡检",
            "2026-12-16",
            "2026-12-16T11:20:00+08:00",
            &[&f],
        );
        let payload = build_generic_payload(&msg);
        assert_eq!(payload["bot_id"], "bot_site");
        assert_eq!(payload["digest_date"], "2026-12-16");
        assert_eq!(payload["title"], "官网巡检");
        assert_eq!(payload["summary"], "共 1 条新发现（中危 1）");
        assert_eq!(payload["severity"], "medium");
        assert_eq!(payload["item_count"], 1);
        assert_eq!(payload["items"][0]["severity_label"], "中危");
        assert!(payload["markdown"]
            .as_str()
            .unwrap()
            .contains("### 1. 🟡 [中危] 延迟偏高"));
    }

    #[test]
    fn normal_run_report_uses_green_card_templates() {
        let msg = NotificationMessage::from_run_report(
            "bot_disk",
            "每日磁盘巡检",
            "2026-12-16",
            "2026-12-16T09:00:00+08:00",
            "运行正常 · 共完成 1 项检查（无告警）",
            vec![NotificationItem {
                severity: Severity::Info,
                title: "disk-check".to_string(),
                subject: String::new(),
                summary: "状态：正常 · 指标：disk_pct = 45\n/dev/disk3s1 45% used".to_string(),
                url: None,
                observed_at: Some("2026-12-16T09:00:00+08:00".to_string()),
            }],
        );
        let feishu = build_feishu_payload(&msg);
        assert_eq!(feishu["card"]["schema"], "2.0");
        assert_eq!(feishu["card"]["header"]["template"], "green");
        assert!(feishu["card"]["header"]["title"]["content"]
            .as_str()
            .unwrap()
            .contains('✅'));
        assert!(feishu["card"]["body"]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|el| el["tag"] == "markdown"
                && el["content"]
                    .as_str()
                    .is_some_and(|c| c.contains("disk_pct = 45"))));

        let card = build_tuitui_card(&msg, 1_797_382_800);
        let card_json = serde_json::to_value(&card).unwrap();
        assert_eq!(card_json["head"]["bgcolor"], "#16A34A");
        assert_eq!(card_json["footer"][0]["rtext"], "运行正常");

        let wecom = build_wecom_payload(&msg);
        assert!(wecom["markdown"]["content"]
            .as_str()
            .unwrap()
            .contains("<font color=\"info\">[正常]</font>"));

        let generic = build_generic_payload(&msg);
        assert_eq!(generic["mode"], "always");
        assert_eq!(generic["status"], "ok");
    }

    #[test]
    fn internal_subjects_are_hidden_while_meaningful_subjects_stay() {
        let internal = sample_finding(
            Severity::High,
            "执行失败",
            "cli#0",
            "退出码 1 · 耗时 44ms",
            None,
        );
        let msg_internal = NotificationMessage::from_findings(
            "bot_push",
            "Faro 仓库推送",
            "2026-12-16",
            "2026-12-16T16:05:28+08:00",
            &[&internal],
        );
        assert!(!msg_internal.markdown.contains("cli#0"));
        assert!(!build_feishu_payload(&msg_internal).to_string().contains("cli#0"));

        let meaningful = sample_finding(
            Severity::High,
            "磁盘告警",
            "prod-node-1",
            "使用率 92%",
            None,
        );
        let msg_meaningful = NotificationMessage::from_findings(
            "bot_ops",
            "服务器巡检",
            "2026-12-16",
            "2026-12-16T16:05:28+08:00",
            &[&meaningful],
        );
        assert!(msg_meaningful.markdown.contains("prod-node-1"));
        assert!(build_feishu_payload(&msg_meaningful)
            .to_string()
            .contains("prod-node-1"));
    }

    #[test]
    fn tuitui_routes_short_alerts_to_card_and_reports_to_rich_markdown() {
        let short_alert = sample_finding(Severity::Critical, "服务异常", "svc-1", "连接超时", None);
        let short_msg = NotificationMessage::from_findings(
            "b1",
            "服务探测",
            "2026-12-16",
            "2026-12-16T18:00:00+08:00",
            &[&short_alert],
        );
        assert!(tuitui_should_use_interactive(&short_msg));

        let push_body = format!(
            "状态：正常 · 耗时 8.2s · 指标：ahead_commits = 1\n分支: main | 领先远端: 1 个提交\n\n待推送提交：\nf7b99d7 feat(learning): {}\n\n已成功推送 1 个提交到 origin/main",
            "detail ".repeat(80)
        );
        let normal_msg = NotificationMessage::from_run_report(
            "faro_push",
            "Faro 仓库推送",
            "2026-12-16",
            "2026-12-16T18:11:40+08:00",
            "运行正常 · 共完成 1 项检查（无告警）",
            vec![NotificationItem {
                severity: Severity::Info,
                title: "执行结果".into(),
                subject: String::new(),
                summary: push_body,
                url: None,
                observed_at: Some("2026-12-16T18:11:40+08:00".into()),
            }],
        );
        assert!(!tuitui_should_use_interactive(&normal_msg));
        let md = build_tuitui_markdown(&normal_msg);
        assert!(md.contains("## ✅ Faro 仓库推送"));
        assert!(md.contains("> **概览**：运行正常"));
        assert!(md.contains("**状态**：正常 ｜ **耗时**：8.2s ｜ **指标**：`ahead_commits = 1`"));
        assert!(md.contains("```text\n分支: main"));
        assert!(md.contains("已成功推送 1 个提交到 origin/main"));
        assert!(md.chars().count() > 600);

        let multiline_alert = sample_finding(
            Severity::High,
            "执行失败",
            "cli#0",
            "退出码 1 · 耗时 44ms\nfatal: error line 1\nfatal: error line 2",
            None,
        );
        let alert_msg = NotificationMessage::from_findings(
            "b_fail",
            "构建任务",
            "2026-12-16",
            "2026-12-16T18:00:00+08:00",
            &[&multiline_alert],
        );
        assert!(!tuitui_should_use_interactive(&alert_msg));
        let alert_md = build_tuitui_markdown(&alert_msg);
        assert!(alert_md.contains("**状态**：`退出码 1` ｜ **耗时**：44ms"));
        assert!(alert_md.contains("```text\nfatal: error line 1"));

        let ai_report = NotificationMessage::from_run_report(
            "ai_daily",
            "AI 日报",
            "2026-12-16",
            "2026-12-16T18:00:00+08:00",
            "运行正常",
            vec![NotificationItem {
                severity: Severity::Info,
                title: "AI 分析报告".into(),
                subject: String::new(),
                summary: "### 今日要点\n- **完成重构**：学习中心上线\n- 新增 CLI 脚本能力".into(),
                url: None,
                observed_at: None,
            }],
        );
        let ai_md = build_tuitui_markdown(&ai_report);
        assert!(ai_md.contains("### 今日要点"));
        assert!(!ai_md.contains("```text"));
    }

    #[test]
    fn slack_discord_telegram_bark_payloads_format_cleanly() {
        let f = sample_finding(
            Severity::Critical,
            "数据库连接失败 <prod>",
            "pg-main",
            "timeout & retry exhausted",
            Some("https://status.example.com/db"),
        );
        let msg = NotificationMessage::from_findings(
            "db_guard",
            "数据库哨兵",
            "2026-12-23",
            "2026-12-23T11:00:00+08:00",
            &[&f],
        );

        let slack = build_slack_payload(&msg);
        assert!(slack["text"].as_str().unwrap().contains("数据库哨兵"));
        assert_eq!(slack["blocks"][0]["type"], "header");

        let discord = build_discord_payload(&msg);
        assert_eq!(discord["embeds"][0]["color"], 0xD93025);
        assert!(discord["embeds"][0]["description"]
            .as_str()
            .unwrap()
            .contains("数据库连接失败"));

        let tg = build_telegram_payload("-100123456", &msg);
        assert_eq!(tg["chat_id"], "-100123456");
        assert_eq!(tg["parse_mode"], "HTML");
        let tg_text = tg["text"].as_str().unwrap();
        assert!(tg_text.contains("&lt;prod&gt;"));
        assert!(tg_text.contains("timeout &amp; retry exhausted"));

        let bark = build_bark_payload(&msg);
        assert_eq!(bark["group"], "Faro");
        assert_eq!(bark["level"], "timeSensitive");
        assert_eq!(bark["url"], "https://status.example.com/db");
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
        let items: Vec<Finding> = (0..10)
            .map(|i| Finding {
                id: format!("f-{i}"),
                bot_id: "b".to_string(),
                kind: "cli".to_string(),
                subject: format!("node-{i}"),
                severity: Severity::High,
                title: format!("Alert {i} <tag> & detail"),
                summary: "x".repeat(900),
                url: Some(format!("https://example.com/{i}")),
                attributes: json!({}),
                confidence: 1.0,
                provenance: Provenance::Rule,
                state: "new".to_string(),
                fingerprint: format!("fp-{i}"),
                first_seen_at: "2026-12-23T11:00:00+08:00".to_string(),
                last_seen_at: "2026-12-23T11:00:00+08:00".to_string(),
            })
            .collect();
        let refs: Vec<&Finding> = items.iter().collect();
        let msg = NotificationMessage::from_findings(
            "b",
            "Monitor",
            "2026-12-23",
            "2026-12-23T11:00:00+08:00",
            &refs,
        );

        let tg = build_telegram_payload("123", &msg);
        let tg_text = tg["text"].as_str().unwrap();
        assert!(tg_text.chars().count() <= 3900);
        assert_eq!(tg_text.matches("<b>").count(), tg_text.matches("</b>").count());
        assert_eq!(tg_text.matches("<i>").count(), tg_text.matches("</i>").count());
        assert_eq!(tg_text.matches("<a ").count(), tg_text.matches("</a>").count());

        let discord = build_discord_payload(&msg);
        let embed = &discord["embeds"][0];
        let mut total = embed["title"].as_str().unwrap_or("").chars().count()
            + embed["description"].as_str().unwrap_or("").chars().count()
            + embed["footer"]["text"].as_str().unwrap_or("").chars().count();
        for field in embed["fields"].as_array().unwrap() {
            total += field["name"].as_str().unwrap_or("").chars().count()
                + field["value"].as_str().unwrap_or("").chars().count();
        }
        assert!(total <= 6000, "discord embed total {total} exceeds 6000");
    }
}
