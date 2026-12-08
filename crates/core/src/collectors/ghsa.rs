use std::collections::{BTreeSet, HashMap};

use anyhow::Result;
use serde_json::{json, Value};

use crate::config::AppSettings;
use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};

pub fn parse_ghsa_payload(source_id: &str, rows: &[Value]) -> Vec<RawVulnItem> {
    let mut out = Vec::new();
    for row in rows {
        let ghsa_id = row.get("ghsa_id").and_then(|v| v.as_str()).unwrap_or("").trim();
        if ghsa_id.is_empty() {
            continue;
        }
        let cve_id = row
            .get("cve_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty());
        let cvss_score = row.get("cvss").and_then(|c| c.get("score")).and_then(|s| s.as_f64());

        let mut prods = BTreeSet::new();
        if let Some(vulns) = row.get("vulnerabilities").and_then(|v| v.as_array()) {
            for v in vulns {
                if let Some(pkg) = v.get("package") {
                    let eco = pkg.get("ecosystem").and_then(|x| x.as_str()).unwrap_or("").trim();
                    let name = pkg.get("name").and_then(|x| x.as_str()).unwrap_or("").trim();
                    if !name.is_empty() {
                        prods.insert(if eco.is_empty() {
                            name.to_string()
                        } else {
                            format!("{eco}:{name}")
                        });
                    }
                }
            }
        }
        let title = row
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or(ghsa_id)
            .trim()
            .to_string();
        let desc: String = row
            .get("description")
            .or_else(|| row.get("summary"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .chars()
            .take(1200)
            .collect();
        let url = row
            .get("html_url")
            .or_else(|| row.get("url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let sev = row
            .get("severity")
            .and_then(|v| v.as_str())
            .unwrap_or("UNKNOWN")
            .trim()
            .to_uppercase();
        let disclosed_at = row
            .get("published_at")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        out.push(RawVulnItem {
            source_id: source_id.to_string(),
            source_item_id: ghsa_id.to_string(),
            title,
            url,
            cve_ids: cve_id.clone().into_iter().collect(),
            aliases: vec![format!("ghsa:{}", ghsa_id.to_lowercase())],
            severity: sev,
            cvss_score,
            is_kev: false,
            affected_products: prods.into_iter().collect(),
            disclosed_at: disclosed_at.clone(),
            summary: desc,
            raw: json!({
                "ghsa_id": ghsa_id,
                "cve_id": cve_id,
                "cvss_score": cvss_score,
                "published_at": disclosed_at,
            }),
        });
    }
    out
}

pub async fn collect(
    source: &SourceConfig,
    settings: &AppSettings,
    http: &HttpClient,
    cursor: Option<String>,
) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    let severities: Vec<String> = source
        .config
        .get("severities")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(ToString::to_string)).collect())
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["critical".to_string(), "high".to_string()]);
    let per_page = source.config.get("per_page").and_then(|v| v.as_u64()).unwrap_or(30);

    let mut headers = vec![("accept", "application/vnd.github+json".to_string())];
    if !settings.github_token.trim().is_empty() {
        headers.push(("authorization", format!("Bearer {}", settings.github_token.trim())));
    }
    let header_refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();

    let mut merged: HashMap<String, RawVulnItem> = HashMap::new();
    for sev in severities {
        let url = format!("https://api.github.com/advisories?severity={sev}&per_page={per_page}&type=reviewed");
        let rows: Vec<Value> = http.get_json(&url, &header_refs).await?;
        for item in parse_ghsa_payload(&source.id, &rows) {
            merged.insert(item.source_item_id.clone(), item);
        }
    }
    let items: Vec<RawVulnItem> = merged.into_values().collect();
    let latest = items
        .iter()
        .filter_map(|i| i.disclosed_at.as_deref())
        .max()
        .map(ToString::to_string)
        .or(cursor);
    Ok((items, latest))
}
