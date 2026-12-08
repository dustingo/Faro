use std::collections::BTreeSet;
use std::sync::OnceLock;

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, TimeZone};
use regex::Regex;
use sha2::{Digest, Sha256};
use url::Url;

use crate::config::beijing_tz;
use crate::models::{RawVulnItem, Vulnerability};

fn cve_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(CVE-\d{4}-\d{4,7})\b").unwrap())
}

fn avd_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(AVD-\d{4}-\d{4,7})\b").unwrap())
}

fn ghsa_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(GHSA-[0-9a-z]{4}-[0-9a-z]{4}-[0-9a-z]{4})\b").unwrap())
}

fn tracking_param_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(utm_[a-z]+|spm|from|ref|fbclid|gclid)$").unwrap())
}

fn date_only_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{4}[-/]\d{2}[-/]\d{2}$").unwrap())
}

pub fn parse_offset(offset: &str) -> FixedOffset {
    let s = offset.trim();
    if s.len() == 6 && (s.starts_with('+') || s.starts_with('-')) && s.as_bytes()[3] == b':' {
        if let (Ok(h), Ok(m)) = (s[1..3].parse::<i32>(), s[4..6].parse::<i32>()) {
            let secs = (h * 3600 + m * 60) * if s.starts_with('-') { -1 } else { 1 };
            if let Some(off) = FixedOffset::east_opt(secs) {
                return off;
            }
        }
    }
    beijing_tz()
}

/// 解析时间为北京时间 (+08:00)，并标明原始值是否为纯日期 (`date_only = true`)。
pub fn parse_beijing_date_with_precision(value: Option<&str>, default_offset: &str) -> (Option<DateTime<FixedOffset>>, bool) {
    let Some(raw) = value else {
        return (None, false);
    };
    let text = raw.trim();
    if text.is_empty() {
        return (None, false);
    }
    let off = parse_offset(default_offset);

    if date_only_re().is_match(text) {
        let norm = text.replace('/', "-");
        if let Ok(d) = NaiveDate::parse_from_str(&norm, "%Y-%m-%d") {
            if let Some(dt) = d.and_hms_opt(0, 0, 0).and_then(|ndt| off.from_local_datetime(&ndt).single()) {
                return (Some(dt.with_timezone(&beijing_tz())), true);
            }
        }
        return (None, false);
    }

    if let Ok(dt) = DateTime::parse_from_rfc3339(text) {
        return (Some(dt.with_timezone(&beijing_tz())), false);
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(text) {
        return (Some(dt.with_timezone(&beijing_tz())), false);
    }

    for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y/%m/%d %H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(text, fmt) {
            if let Some(dt) = off.from_local_datetime(&ndt).single() {
                return (Some(dt.with_timezone(&beijing_tz())), false);
            }
        }
    }
    (None, false)
}

pub fn extract_cve_ids(text: &str) -> Vec<String> {
    cve_re()
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_uppercase()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn extract_avd_ids(text: &str) -> Vec<String> {
    avd_re()
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_uppercase()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn extract_ghsa_ids(text: &str) -> Vec<String> {
    ghsa_re()
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_lowercase()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn normalize_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return trimmed.to_string();
    };
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return trimmed.to_string();
    }
    let _ = parsed.set_scheme("https");
    if let Some(host) = parsed.host_str().map(|h| h.to_lowercase()) {
        let clean_host = host.strip_prefix("www.").unwrap_or(&host).to_string();
        let _ = parsed.set_host(Some(&clean_host));
    }
    let mut pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| !tracking_param_re().is_match(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.sort();
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            ser.append_pair(&k, &v);
        }
        parsed.set_query(Some(&ser.finish()));
    }
    parsed.set_fragment(None);
    let mut s = parsed.to_string();
    if s.ends_with('/') && parsed.path() != "/" {
        s.pop();
    }
    s
}

pub fn normalize_severity(raw: Option<&str>, cvss: Option<f64>, is_kev: bool) -> String {
    let s = raw.unwrap_or("").trim().to_uppercase();
    let mut sev = match s.as_str() {
        "CRITICAL" | "严重" | "超危" => "CRITICAL",
        "HIGH" | "IMPORTANT" | "高危" => "HIGH",
        "MEDIUM" | "MODERATE" | "中危" => "MEDIUM",
        "LOW" | "低危" => "LOW",
        _ => "UNKNOWN",
    }
    .to_string();

    if sev == "UNKNOWN" {
        if let Some(score) = cvss {
            sev = if score >= 9.0 {
                "CRITICAL"
            } else if score >= 7.0 {
                "HIGH"
            } else if score >= 4.0 {
                "MEDIUM"
            } else {
                "LOW"
            }
            .to_string();
        }
    }
    if is_kev && matches!(sev.as_str(), "UNKNOWN" | "LOW" | "MEDIUM") {
        sev = "HIGH".to_string();
    }
    sev
}

pub fn is_high_risk(severity: &str, cvss: Option<f64>, is_kev: bool) -> bool {
    matches!(severity, "CRITICAL" | "HIGH") || cvss.is_some_and(|s| s >= 7.0) || is_kev
}

pub fn canonical_identity(item: &RawVulnItem) -> (String, Option<String>, Vec<String>) {
    let aliases_joined = item.aliases.join("\n");
    let combined = format!(
        "{}\n{}\n{}\n{}\n{}",
        item.source_item_id, item.title, item.summary, item.url, aliases_joined
    );
    let mut cves: BTreeSet<String> = item
        .cve_ids
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_uppercase())
        .collect();
    cves.extend(extract_cve_ids(&combined));
    let avds = extract_avd_ids(&combined);
    let ghsas = extract_ghsa_ids(&combined);

    let mut aliases: BTreeSet<String> = item.aliases.iter().filter(|s| !s.is_empty()).cloned().collect();
    for c in &cves {
        aliases.insert(format!("cve:{c}"));
    }
    for a in &avds {
        aliases.insert(format!("avd:{a}"));
    }
    for g in &ghsas {
        aliases.insert(format!("ghsa:{g}"));
    }
    let alias_vec: Vec<String> = aliases.into_iter().collect();

    if let Some(primary) = cves.into_iter().next() {
        return (format!("cve:{primary}"), Some(primary), alias_vec);
    }
    if let Some(avd) = avds.into_iter().next() {
        return (format!("avd:{avd}"), None, alias_vec);
    }
    if let Some(ghsa) = ghsas.into_iter().next() {
        return (format!("ghsa:{ghsa}"), None, alias_vec);
    }
    let norm_url = normalize_url(&item.url);
    if !norm_url.is_empty() {
        return (format!("url:{norm_url}"), None, alias_vec);
    }
    (format!("src:{}:{}", item.source_id, item.source_item_id), None, alias_vec)
}

pub fn compute_content_hash(title: &str, severity: &str, cvss: Option<f64>, summary: &str, products: &[String]) -> String {
    let sorted_prods: BTreeSet<&str> = products.iter().map(|s| s.as_str()).collect();
    let prods_str: Vec<&str> = sorted_prods.into_iter().collect();
    let score = cvss.map(|v| format!("{v:.1}")).unwrap_or_default();
    let payload = format!("{}|{}|{}|{}|{}", title.trim(), severity, score, summary.trim(), prods_str.join(","));
    let digest = Sha256::digest(payload.as_bytes());
    hex::encode(digest)[..16].to_string()
}

pub fn is_backfill_item(
    disclosed_at: Option<DateTime<FixedOffset>>,
    is_first_import: bool,
    window_start: DateTime<FixedOffset>,
    date_only: bool,
) -> bool {
    if let Some(dt) = disclosed_at {
        if date_only {
            return dt.date_naive() < window_start.date_naive();
        }
        return dt < window_start;
    }
    is_first_import
}

pub fn is_focus_vulnerability(vuln: &Vulnerability, focus_source_ids: &BTreeSet<String>) -> bool {
    if vuln.is_kev {
        return true;
    }
    if vuln.severity == "CRITICAL" || vuln.cvss_score.is_some_and(|s| s >= 9.0) {
        return true;
    }
    if vuln.sightings.len() >= 2 {
        return true;
    }
    if focus_source_ids.contains(&vuln.primary_source_id) {
        return true;
    }
    vuln.sightings.iter().any(|s| focus_source_ids.contains(&s.source_id))
}
