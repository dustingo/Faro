use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;

use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};

#[derive(Deserialize)]
struct KevFeed {
    #[serde(default)]
    vulnerabilities: Vec<Value>,
}

pub fn parse_cisa_kev_payload(source_id: &str, data: &Value, max_items: usize) -> Vec<RawVulnItem> {
    let mut rows = data
        .get("vulnerabilities")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    rows.sort_by(|a, b| {
        let da = a.get("dateAdded").and_then(|v| v.as_str()).unwrap_or("");
        let db = b.get("dateAdded").and_then(|v| v.as_str()).unwrap_or("");
        db.cmp(da)
    });
    rows.truncate(max_items);

    let mut out = Vec::new();
    for row in rows {
        let cve_id = row
            .get("cveID")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_uppercase();
        if cve_id.is_empty() {
            continue;
        }
        let vendor = row.get("vendorProject").and_then(|v| v.as_str()).unwrap_or("").trim();
        let product = row.get("product").and_then(|v| v.as_str()).unwrap_or("").trim();
        let combined_prod = format!("{vendor} {product}").trim().to_string();
        let affected = if combined_prod.is_empty() { vec![] } else { vec![combined_prod] };
        let title = row
            .get("vulnerabilityName")
            .and_then(|v| v.as_str())
            .unwrap_or(&cve_id)
            .trim()
            .to_string();
        let desc = row.get("shortDescription").and_then(|v| v.as_str()).unwrap_or("").trim();
        let action = row.get("requiredAction").and_then(|v| v.as_str()).unwrap_or("").trim();
        let ransomware = row
            .get("knownRansomwareCampaignUse")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();

        let mut parts = Vec::new();
        if !desc.is_empty() {
            parts.push(desc.to_string());
        }
        if !action.is_empty() {
            parts.push(format!("建议措施：{action}"));
        }
        if ransomware.eq_ignore_ascii_case("known") {
            parts.push("已知被勒索软件利用。".to_string());
        }

        out.push(RawVulnItem {
            source_id: source_id.to_string(),
            source_item_id: cve_id.clone(),
            title,
            url: format!("https://www.cisa.gov/known-exploited-vulnerabilities-catalog?search_api_fulltext={cve_id}"),
            cve_ids: vec![cve_id],
            aliases: vec![],
            severity: if ransomware.eq_ignore_ascii_case("known") {
                "CRITICAL".to_string()
            } else {
                "HIGH".to_string()
            },
            cvss_score: None,
            is_kev: true,
            affected_products: affected,
            disclosed_at: row
                .get("dateAdded")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            summary: parts.join(" "),
            raw: row,
        });
    }
    out
}

pub async fn collect(source: &SourceConfig, http: &HttpClient, cursor: Option<String>) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    let urls: Vec<String> = source
        .config
        .get("urls")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(ToString::to_string))
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            vec![
                "https://raw.githubusercontent.com/cisagov/kev-data/main/known_exploited_vulnerabilities.json".to_string(),
                "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json".to_string(),
            ]
        });
    let max_items = source.config.get("max_items").and_then(|v| v.as_u64()).unwrap_or(200) as usize;
    let (_used, data): (String, KevFeed) = http.get_json_with_fallbacks(&urls, &[]).await?;
    let val = serde_json::json!({ "vulnerabilities": data.vulnerabilities });
    let items = parse_cisa_kev_payload(&source.id, &val, max_items);
    let latest = items
        .iter()
        .filter_map(|i| i.disclosed_at.as_deref())
        .max()
        .map(ToString::to_string)
        .or(cursor);
    Ok((items, latest))
}
