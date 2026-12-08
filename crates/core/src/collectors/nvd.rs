use anyhow::Result;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde_json::{json, Value};

use crate::config::AppSettings;
use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};
use crate::normalize::{is_high_risk, normalize_severity};

fn extract_nvd_cvss(metrics: &Value) -> (Option<f64>, String) {
    for key in ["cvssMetricV40", "cvssMetricV31", "cvssMetricV30", "cvssMetricV2"] {
        let Some(entries) = metrics.get(key).and_then(|v| v.as_array()) else {
            continue;
        };
        if entries.is_empty() {
            continue;
        }
        let primary = entries
            .iter()
            .find(|e| e.get("type").and_then(|t| t.as_str()) == Some("Primary"))
            .unwrap_or(&entries[0]);
        let cvss_data = primary.get("cvssData").unwrap_or(&Value::Null);
        let score = cvss_data.get("baseScore").and_then(|s| s.as_f64());
        let sev = cvss_data
            .get("baseSeverity")
            .or_else(|| primary.get("baseSeverity"))
            .and_then(|s| s.as_str())
            .unwrap_or("UNKNOWN")
            .to_string();
        return (score, sev);
    }
    (None, "UNKNOWN".to_string())
}

pub fn parse_nvd_payload(source_id: &str, data: &Value) -> Vec<RawVulnItem> {
    let Some(entries) = data.get("vulnerabilities").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries {
        let cve = entry.get("cve").unwrap_or(&Value::Null);
        let cve_id = cve
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_uppercase();
        if cve_id.is_empty() {
            continue;
        }
        let metrics = cve.get("metrics").unwrap_or(&Value::Null);
        let (cvss_score, raw_sev) = extract_nvd_cvss(metrics);
        let sev = normalize_severity(Some(&raw_sev), cvss_score, false);
        if !is_high_risk(&sev, cvss_score, false) {
            continue;
        }
        let descs = cve.get("descriptions").and_then(|v| v.as_array());
        let desc = descs
            .and_then(|arr| {
                arr.iter()
                    .find(|d| d.get("lang").and_then(|l| l.as_str()) == Some("en"))
                    .or_else(|| arr.first())
            })
            .and_then(|d| d.get("value"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let title: String = if desc.is_empty() {
            cve_id.clone()
        } else {
            desc.split(". ").next().unwrap_or(desc).chars().take(200).collect()
        };
        let refs: Vec<String> = cve
            .get("references")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| r.get("url").and_then(|u| u.as_str()).map(|s| s.trim().to_string()))
                    .take(3)
                    .collect()
            })
            .unwrap_or_default();

        out.push(RawVulnItem {
            source_id: source_id.to_string(),
            source_item_id: cve_id.clone(),
            title,
            url: format!("https://nvd.nist.gov/vuln/detail/{cve_id}"),
            cve_ids: vec![cve_id.clone()],
            aliases: vec![],
            severity: sev.clone(),
            cvss_score,
            is_kev: false,
            affected_products: vec![],
            disclosed_at: cve
                .get("published")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            summary: desc.chars().take(1200).collect(),
            raw: json!({
                "id": cve_id,
                "cvss": cvss_score,
                "severity": sev,
                "references": refs,
            }),
        });
    }
    out
}

pub async fn collect(
    source: &SourceConfig,
    settings: &AppSettings,
    http: &HttpClient,
    now: DateTime<FixedOffset>,
    lookback_days: i64,
    cursor: Option<String>,
) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    let days = source.config.get("lookback_days").and_then(|v| v.as_i64()).unwrap_or(lookback_days).max(1);
    let end_utc = now.with_timezone(&Utc);
    let start_utc = end_utc - Duration::days(days);
    let per_page = source.config.get("results_per_page").and_then(|v| v.as_u64()).unwrap_or(40);
    let url = format!(
        "https://services.nvd.nist.gov/rest/json/cves/2.0?pubStartDate={}&pubEndDate={}&resultsPerPage={}",
        start_utc.format("%Y-%m-%dT%H:%M:%S.000Z"),
        end_utc.format("%Y-%m-%dT%H:%M:%S.000Z"),
        per_page
    );
    let mut headers = Vec::new();
    let api_key = settings.nvd_api_key.trim().to_string();
    if !api_key.is_empty() {
        headers.push(("apiKey", api_key.as_str()));
    }
    let data: Value = http.get_json(&url, &headers).await?;
    let items = parse_nvd_payload(&source.id, &data);
    let latest = items
        .iter()
        .filter_map(|i| i.disclosed_at.as_deref())
        .max()
        .map(ToString::to_string)
        .or(cursor);
    Ok((items, latest))
}
