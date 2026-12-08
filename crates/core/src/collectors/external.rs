use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};
use crate::normalize::{extract_avd_ids, extract_cve_ids, extract_ghsa_ids};

pub fn parse_external_records(source_id: &str, records: &[Value]) -> Vec<RawVulnItem> {
    let mut out = Vec::new();
    for row in records {
        let Some(obj) = row.as_object() else {
            continue;
        };
        let title = obj
            .get("title")
            .or_else(|| obj.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let mut url = obj
            .get("url")
            .or_else(|| obj.get("link"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let avd_raw = obj.get("avd_id").and_then(|v| v.as_str()).unwrap_or("").trim().to_uppercase();
        let mut cve_set = BTreeSet::new();
        if let Some(c) = obj.get("cve_id").or_else(|| obj.get("cve")).and_then(|v| v.as_str()) {
            let clean = c.trim().to_uppercase();
            if !clean.is_empty() {
                cve_set.insert(clean);
            }
        }
        if let Some(arr) = obj.get("cve_ids").and_then(|v| v.as_array()) {
            for c in arr {
                if let Some(s) = c.as_str() {
                    let clean = s.trim().to_uppercase();
                    if !clean.is_empty() {
                        cve_set.insert(clean);
                    }
                }
            }
        }

        let summary = obj
            .get("summary")
            .or_else(|| obj.get("description"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let combined = format!("{avd_raw}\n{title}\n{summary}\n{url}");
        cve_set.extend(extract_cve_ids(&combined));
        let mut avd_set: BTreeSet<String> = extract_avd_ids(&combined).into_iter().collect();
        if !avd_raw.is_empty() {
            avd_set.insert(avd_raw);
        }
        let ghsas = extract_ghsa_ids(&combined);

        let mut aliases: Vec<String> = avd_set.iter().map(|a| format!("avd:{a}")).collect();
        aliases.extend(ghsas.into_iter().map(|g| format!("ghsa:{g}")));

        if title.is_empty() && cve_set.is_empty() && avd_set.is_empty() {
            continue;
        }
        if url.is_empty() {
            if let Some(first_avd) = avd_set.iter().next() {
                url = format!("https://avd.aliyun.com/detail?id={first_avd}");
            }
        }
        let cves: Vec<String> = cve_set.into_iter().collect();
        let item_id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| avd_set.iter().next().cloned())
            .or_else(|| cves.first().cloned())
            .unwrap_or_else(|| url.clone());

        let cvss_score = obj
            .get("cvss")
            .or_else(|| obj.get("cvss_score"))
            .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok())));

        let products: Vec<String> = obj
            .get("affected_products")
            .or_else(|| obj.get("products"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let disclosed_at = obj
            .get("disclosed_at")
            .or_else(|| obj.get("published_at"))
            .or_else(|| obj.get("date"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let severity = obj
            .get("severity")
            .and_then(|v| v.as_str())
            .unwrap_or("UNKNOWN")
            .trim()
            .to_uppercase();

        out.push(RawVulnItem {
            source_id: source_id.to_string(),
            source_item_id: item_id,
            title: if title.is_empty() {
                cves.first().cloned().or_else(|| avd_set.into_iter().next()).unwrap_or_default()
            } else {
                title
            },
            url,
            cve_ids: cves,
            aliases,
            severity,
            cvss_score,
            is_kev: obj.get("is_kev").and_then(|v| v.as_bool()).unwrap_or(false),
            affected_products: products,
            disclosed_at,
            summary: summary.chars().take(1200).collect(),
            raw: row.clone(),
        });
    }
    out
}

pub fn load_records_from_file(path: &Path) -> Result<Vec<Value>> {
    let text = std::fs::read_to_string(path)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(parsed) = serde_json::from_str::<Value>(trimmed) {
            if let Some(arr) = parsed.as_array() {
                return Ok(arr.clone());
            }
            if let Some(arr) = parsed.get("items").or_else(|| parsed.get("data")).and_then(|v| v.as_array()) {
                return Ok(arr.clone());
            }
            return Ok(vec![parsed]);
        }
    }
    let mut records = Vec::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        records.push(serde_json::from_str::<Value>(l)?);
    }
    Ok(records)
}

pub async fn collect(
    source: &SourceConfig,
    http: &HttpClient,
    data_dir: &Path,
    cursor: Option<String>,
) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    if let Some(url) = source.config.get("url").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        let mut hdrs: Vec<(String, String)> = Vec::new();
        if let Some(obj) = source.config.get("headers").and_then(|v| v.as_object()) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    hdrs.push((k.clone(), s.to_string()));
                }
            }
        }
        let refs: Vec<(&str, &str)> = hdrs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let val: Value = http.get_json(url, &refs).await?;
        let records = if let Some(arr) = val.as_array() {
            arr.clone()
        } else {
            val.get("items")
                .or_else(|| val.get("data"))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        };
        return Ok((parse_external_records(&source.id, &records), cursor));
    }
    if let Some(file_cfg) = source.config.get("file").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        let p = Path::new(file_cfg);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            data_dir.join(p)
        };
        if !full.is_file() {
            return Ok((Vec::new(), cursor));
        }
        let records = load_records_from_file(&full)?;
        return Ok((parse_external_records(&source.id, &records), cursor));
    }
    Ok((Vec::new(), cursor))
}
