use crate::config::{beijing_now, format_beijing_sec, AppSettings};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{SummaryResult, Vulnerability};
use crate::summarizer::rule::RuleSummarizer;
use crate::summarizer::{load_prompt_and_version_with_override, verify_summary_grounded};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Deserialize)]
struct LlmSummaryPayload {
    #[serde(default)]
    summary_zh: String,
    #[serde(default)]
    impact: String,
    #[serde(default)]
    action_advice: String,
}

pub async fn summarize_with_slot(
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    prompts_dir: Option<&Path>,
    vuln: &Vulnerability,
) -> SummaryResult {
    summarize_with_slot_with_prompt(settings, db, http, prompts_dir, vuln, None).await
}

pub async fn summarize_with_slot_with_prompt(
    settings: &AppSettings,
    db: &Database,
    http: &HttpClient,
    prompts_dir: Option<&Path>,
    vuln: &Vulnerability,
    prompt_override: Option<&str>,
) -> SummaryResult {
    if settings.agent_runtime.is_none()
        && (!settings.llm_enabled || settings.llm_api_key.trim().is_empty())
    {
        return RuleSummarizer::summarize(vuln, "rule", None);
    }

    let (prompt_text, prompt_version) =
        load_prompt_and_version_with_override(prompts_dir, prompt_override);
    let model = if let Some(runtime) = &settings.agent_runtime {
        let model = if runtime.model.is_empty() {
            "default"
        } else {
            &runtime.model
        };
        format!("{}/{model}", runtime.cli_id)
    } else if settings.llm_model.trim().is_empty() {
        "gpt-4o-mini".to_string()
    } else {
        settings.llm_model.trim().to_string()
    };
    let model_key = settings.agent_runtime.as_ref().map(|runtime| {
        let config = serde_json::to_string(runtime).unwrap_or_default();
        format!("cli:{}", crate::bots::sha256_hex(&config))
    });
    let logical_key = format!(
        "summary:{}:{}:{}:{}",
        vuln.canonical_key,
        vuln.content_hash,
        model_key.as_deref().unwrap_or(&model),
        prompt_version
    );

    let fixed_model = settings
        .agent_runtime
        .as_ref()
        .is_none_or(|rt| !rt.model.is_empty() && rt.model != "default");
    let cached = if fixed_model {
        db.get_completed_receipt(&logical_key).ok().flatten()
    } else {
        None
    };
    if let Some((receipt_id, resp_raw)) = cached {
        if let Some(parsed) = parse_and_verify(&resp_raw, vuln) {
            return SummaryResult {
                vuln_key: vuln.canonical_key.clone(),
                summary_zh: parsed.summary_zh,
                impact: parsed.impact,
                action_advice: parsed.action_advice,
                origin: "llm_reused".to_string(),
                model: Some(model),
                prompt_version: Some(prompt_version),
                receipt_id: Some(receipt_id),
                fallback_reason: None,
            };
        }
    }

    let facts = json!({
        "canonical_key": vuln.canonical_key,
        "cve_id": vuln.cve_id,
        "aliases": vuln.aliases,
        "title": vuln.title,
        "severity": vuln.severity,
        "cvss_score": vuln.cvss_score,
        "is_kev": vuln.is_kev,
        "affected_products": vuln.affected_products.iter().take(12).collect::<Vec<_>>(),
        "disclosed_at": vuln.disclosed_at,
        "raw_summary": vuln.raw_summary.chars().take(1800).collect::<String>(),
        "sources": vuln.sightings.iter().map(|s| &s.source_name).collect::<Vec<_>>(),
    });

    let request_obj = json!({
        "model": model,
        "temperature": 0.1,
        "response_format": { "type": "json_object" },
        "messages": [
            { "role": "system", "content": prompt_text },
            { "role": "user", "content": format!("请严格基于以下已验证漏洞事实输出 JSON：\n{}", serde_json::to_string_pretty(&facts).unwrap_or_default()) }
        ]
    });

    let now_iso = format_beijing_sec(beijing_now());

    match crate::summarizer::chat_completion(settings, http, &request_obj).await {
        Ok(resp_json) => {
            let content = resp_json
                .pointer("/choices/0/message/content")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let usage_obj = resp_json.get("usage");

            match parse_and_verify_with_reason(content, vuln) {
                Ok(parsed) => {
                    let stored_resp = json!({
                        "summary_zh": parsed.summary_zh,
                        "impact": parsed.impact,
                        "action_advice": parsed.action_advice,
                    });
                    let receipt_id = db
                        .save_receipt(
                            &logical_key,
                            &model,
                            &prompt_version,
                            "completed",
                            &request_obj,
                            Some(&stored_resp),
                            usage_obj,
                            None,
                            &now_iso,
                        )
                        .ok();
                    SummaryResult {
                        vuln_key: vuln.canonical_key.clone(),
                        summary_zh: parsed.summary_zh,
                        impact: parsed.impact,
                        action_advice: parsed.action_advice,
                        origin: "llm".to_string(),
                        model: Some(model),
                        prompt_version: Some(prompt_version),
                        receipt_id,
                        fallback_reason: None,
                    }
                }
                Err(reason) => {
                    let raw_val = Value::String(content.to_string());
                    let _ = db.save_receipt(
                        &logical_key,
                        &model,
                        &prompt_version,
                        "rejected",
                        &request_obj,
                        Some(&raw_val),
                        usage_obj,
                        Some(&reason),
                        &now_iso,
                    );
                    RuleSummarizer::summarize(vuln, "fallback_rule", Some(reason))
                }
            }
        }
        Err(err) => {
            let reason = format!("llm request error: {err}");
            let _ = db.save_receipt(
                &logical_key,
                &model,
                &prompt_version,
                "failed",
                &request_obj,
                None,
                None,
                Some(&reason),
                &now_iso,
            );
            RuleSummarizer::summarize(vuln, "fallback_rule", Some(reason))
        }
    }
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else {
        trimmed
    }
}

fn parse_and_verify(raw: &str, vuln: &Vulnerability) -> Option<LlmSummaryPayload> {
    parse_and_verify_with_reason(raw, vuln).ok()
}

fn parse_and_verify_with_reason(
    raw: &str,
    vuln: &Vulnerability,
) -> Result<LlmSummaryPayload, String> {
    let clean = strip_code_fences(raw);
    let parsed: LlmSummaryPayload =
        serde_json::from_str(clean).map_err(|e| format!("invalid json response: {e}"))?;
    verify_summary_grounded(
        &parsed.summary_zh,
        &parsed.impact,
        &parsed.action_advice,
        vuln,
    )?;
    Ok(parsed)
}
