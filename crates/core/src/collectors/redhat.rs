use std::collections::HashSet;

use anyhow::Result;
use chrono::{DateTime, Duration, FixedOffset};
use serde_json::Value;

use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};

pub fn parse_redhat_payload(source_id: &str, rows: &[Value], allowed: &HashSet<String>) -> Vec<RawVulnItem> {
    let mut out = Vec::new();
    for row in rows {
        let cve_id = row
            .get("CVE")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_uppercase();
        if cve_id.is_empty() {
            continue;
        }
        let raw_sev = row
            .get("severity")
            .and_then(|v| v.as_str())
            .unwrap_or("UNKNOWN")
            .trim()
            .to_uppercase();
        if !allowed.contains(&raw_sev) {
            continue;
        }
        let cvss_score = row
            .get("cvss3_score")
            .or_else(|| row.get("cvss_score"))
            .and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()));

        let packages: Vec<String> = row
            .get("affected_packages")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .take(10)
                    .collect()
            })
            .unwrap_or_default();

        let desc = row
            .get("bugzilla_description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let title: String = if desc.is_empty() {
            cve_id.clone()
        } else {
            desc.chars().take(240).collect()
        };
        let mut url = row
            .get("resource_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if url.is_empty() || url.ends_with(".json") {
            url = format!("https://access.redhat.com/security/cve/{cve_id}");
        }

        out.push(RawVulnItem {
            source_id: source_id.to_string(),
            source_item_id: cve_id.clone(),
            title,
            url,
            cve_ids: vec![cve_id],
            aliases: vec![],
            severity: if raw_sev == "CRITICAL" { "CRITICAL" } else { "HIGH" }.to_string(),
            cvss_score,
            is_kev: false,
            affected_products: packages,
            disclosed_at: row
                .get("public_date")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            summary: desc.chars().take(1200).collect(),
            raw: row.clone(),
        });
    }
    out
}

pub async fn collect(
    source: &SourceConfig,
    http: &HttpClient,
    now: DateTime<FixedOffset>,
    lookback_days: i64,
    cursor: Option<String>,
) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    let days = source.config.get("lookback_days").and_then(|v| v.as_i64()).unwrap_or(lookback_days).max(1);
    let after = (now - Duration::days(days)).format("%Y-%m-%d").to_string();
    let per_page = source.config.get("per_page").and_then(|v| v.as_u64()).unwrap_or(50);
    let allowed: HashSet<String> = source
        .config
        .get("severities")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_uppercase()))
                .collect()
        })
        .filter(|s: &HashSet<String>| !s.is_empty())
        .unwrap_or_else(|| HashSet::from(["CRITICAL".to_string(), "IMPORTANT".to_string()]));

    let url = format!("https://access.redhat.com/hydra/rest/securitydata/cve.json?after={after}&per_page={per_page}");
    let rows: Vec<Value> = http.get_json(&url, &[]).await?;
    let items = parse_redhat_payload(&source.id, &rows, &allowed);
    let latest = items
        .iter()
        .filter_map(|i| i.disclosed_at.as_deref())
        .max()
        .map(ToString::to_string)
        .or(cursor);
    Ok((items, latest))
}
