pub mod openai;
pub mod rule;

use crate::config::DEFAULT_PROMPT_MD;
use crate::models::Vulnerability;
use crate::normalize::extract_cve_ids;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

fn cvss_mention_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bCVSS(?:\s*v?[234](?:\.[01])?)?[:\s]*(\d{1,2}\.\d)\b").unwrap()
    })
}

pub fn load_prompt_and_version(prompts_dir: Option<&Path>) -> (String, String) {
    load_prompt_and_version_with_override(prompts_dir, None)
}

pub fn load_prompt_and_version_with_override(
    prompts_dir: Option<&Path>,
    override_text: Option<&str>,
) -> (String, String) {
    let text = override_text
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            prompts_dir
                .map(|d| d.join("vuln_summary.md"))
                .and_then(|p| std::fs::read_to_string(p).ok())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_PROMPT_MD.to_string());
    let mut hasher = Sha256::new();
    hasher.update(text.trim().as_bytes());
    let version = hex::encode(hasher.finalize())[..10].to_string();
    (text, version)
}

/// Anti-hallucination guardrail: reject LLM output that invents ungrounded CVE IDs or wrong CVSS scores.
pub fn verify_summary_grounded(
    summary_zh: &str,
    impact: &str,
    action_advice: &str,
    vuln: &Vulnerability,
) -> Result<(), String> {
    if summary_zh.trim().is_empty() {
        return Err("empty summary_zh".to_string());
    }
    let combined = format!("{summary_zh}\n{impact}\n{action_advice}");

    let mut allowed_cves: HashSet<String> = HashSet::new();
    if let Some(cve) = &vuln.cve_id {
        allowed_cves.insert(cve.to_ascii_uppercase());
    }
    for alias in &vuln.aliases {
        for cve in extract_cve_ids(alias) {
            allowed_cves.insert(cve);
        }
    }
    for cve in extract_cve_ids(&vuln.title) {
        allowed_cves.insert(cve);
    }
    for cve in extract_cve_ids(&vuln.raw_summary) {
        allowed_cves.insert(cve);
    }

    for cited in extract_cve_ids(&combined) {
        if !allowed_cves.contains(&cited) {
            return Err(format!("ungrounded CVE reference: {cited}"));
        }
    }

    for cap in cvss_mention_re().captures_iter(&combined) {
        if let Some(raw_num) = cap.get(1) {
            if let Ok(mentioned) = raw_num.as_str().parse::<f64>() {
                match vuln.cvss_score {
                    None => {
                        return Err(format!(
                            "fabricated CVSS score {mentioned:.1} when source has none"
                        ));
                    }
                    Some(expected) if (mentioned - expected).abs() > 0.15 => {
                        return Err(format!(
                            "CVSS mismatch: cited {mentioned:.1} vs verified {expected:.1}"
                        ));
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

/// Use the Bot's local CLI for text prompts, or its existing API connection.
pub(crate) async fn chat_completion(
    settings: &crate::config::AppSettings,
    http: &crate::http::HttpClient,
    payload: &serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    if let Some(runtime) = &settings.agent_runtime {
        let system = payload["messages"][0]["content"]
            .as_str()
            .unwrap_or_default();
        let instruction = payload["messages"][1]["content"]
            .as_str()
            .unwrap_or_default();
        let content = crate::agent_cli::complete_text(
            runtime,
            system,
            instruction,
            settings.llm_timeout_seconds,
        )
        .await?;
        return Ok(serde_json::json!({ "choices": [{ "message": { "content": content } }] }));
    }

    let endpoint = format!(
        "{}/chat/completions",
        settings.llm_base_url.trim_end_matches('/')
    );
    let auth = format!("Bearer {}", settings.llm_api_key.trim());
    http.post_json(
        &endpoint,
        payload,
        &[("Authorization", auth.as_str())],
        Some(settings.llm_timeout_seconds),
    )
    .await
}
