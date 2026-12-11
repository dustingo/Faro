//! Item-level escalation and rule distillation.
//!
//! This is the mechanism the product is built around: deterministic rules
//! handle the bulk, and **only the items a rule could not decide** are handed to
//! a model. The verdict is then cached, so the second occurrence of the same
//! shape costs nothing and the third can be promoted into a hard rule.
//!
//! The model call itself is behind the [`Escalator`] trait so the whole flow is
//! testable without a network or an API key — and so a deployment can swap in a
//! different provider without touching the runtime.

use anyhow::Result;
use serde_json::{json, Value};

use crate::db::Database;
use crate::models::{EscalationCacheEntry, Finding, Observation, Provenance, Severity};

/// What the model is asked to decide about one item.
#[derive(Debug, Clone)]
pub struct EscalationRequest {
    pub signature: String,
    pub bot_id: String,
    pub subject: String,
    pub kind: String,
    pub payload: Value,
}

/// A model's verdict on one item.
#[derive(Debug, Clone)]
pub struct EscalationVerdict {
    pub severity: Severity,
    pub title: String,
    pub reason: String,
    /// 0..1 — how sure the model says it is. Low values keep the finding in the
    /// "needs a human" bucket instead of silently accepting it.
    pub confidence: f32,
}

pub trait Escalator: Send + Sync {
    /// Adjudicate a batch. Must return exactly one verdict per request, in order.
    fn adjudicate<'a>(
        &'a self,
        requests: &'a [EscalationRequest],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<EscalationVerdict>>> + Send + 'a>>;
}

/// Batches larger than this are split: one request per item would make latency
/// and cost both unacceptable.
pub const MAX_BATCH: usize = 20;

/// Build the cache signature for an observation.
///
/// The signature must be stable across runs and narrow enough to be useful:
/// it is `(bot, kind, subject-shape, coarse payload digest)`. We deliberately
/// do **not** include volatile fields like timestamps, or every call would miss.
pub fn signature_for(bot_id: &str, obs: &Observation) -> String {
    use crate::bots::sha256_hex;

    // Take the payload's shape plus any classification-looking fields, but skip
    // anything that changes every run.
    let mut key = serde_json::Map::new();
    if let Some(obj) = obs.payload.as_object() {
        for (k, v) in obj {
            let volatile = matches!(
                k.as_str(),
                "checked_at" | "observed_at" | "timestamp" | "ts" | "duration_ms" | "latency_ms"
                    | "stdout" | "stderr"
            );
            if volatile {
                continue;
            }
            // Keep scalars only; nested blobs would make the signature too unique.
            if v.is_string() || v.is_number() || v.is_boolean() {
                key.insert(k.clone(), v.clone());
            }
        }
    }
    let digest = sha256_hex(&serde_json::to_string(&Value::Object(key)).unwrap_or_default());
    format!("{bot_id}\u{1}{}\u{1}{}\u{1}{}", obs.kind, obs.subject, &digest[..16])
}

/// Decide which observations a rule could not handle and escalate only those.
///
/// An observation is "undecided" when no rule produced a finding for its
/// subject. Those are exactly the items where a deterministic answer does not
/// exist — the honest response is to ask, not to guess.
pub fn undecided<'a>(
    observations: &'a [Observation],
    findings: &[Finding],
) -> Vec<&'a Observation> {
    let decided: std::collections::HashSet<&str> =
        findings.iter().map(|f| f.subject.as_str()).collect();

    // One representative per subject: escalating every 5-minute sample of the
    // same item would be pure waste.
    let mut seen = std::collections::HashSet::new();
    observations
        .iter()
        .filter(|o| !decided.contains(o.subject.as_str()))
        .filter(|o| seen.insert(o.subject.as_str()))
        .collect()
}

/// Run escalation for a batch of observations, consulting and populating the
/// cache. Returns findings for the items that got a verdict.
pub async fn escalate(
    db: &Database,
    bot_id: &str,
    undecided: &[&Observation],
    escalator: &dyn Escalator,
    now_iso: &str,
) -> Result<Vec<Finding>> {
    if undecided.is_empty() {
        return Ok(Vec::new());
    }

    let mut findings = Vec::new();
    let mut misses: Vec<EscalationRequest> = Vec::new();
    let mut hit_for: Vec<(String, EscalationCacheEntry)> = Vec::new();

    for obs in undecided {
        let signature = signature_for(bot_id, obs);
        match db.get_escalation_cache(&signature)? {
            Some(entry) if entry.verdict_for_use().is_some() => {
                hit_for.push((obs.subject.clone(), entry));
            }
            _ => misses.push(EscalationRequest {
                signature,
                bot_id: bot_id.to_string(),
                subject: obs.subject.clone(),
                kind: obs.kind.clone(),
                payload: obs.payload.clone(),
            }),
        }
    }

    // --- cache hits: no model call at all
    for (subject, entry) in hit_for {
        let severity = Severity::parse(&entry.verdict);
        db.touch_escalation_cache(&entry.signature, now_iso)?;
        findings.push(Finding {
            id: format!("esc_{}", &entry.signature[entry.signature.len().saturating_sub(24)..]),
            bot_id: bot_id.to_string(),
            kind: "escalated".to_string(),
            subject,
            severity,
            title: entry.reason.clone(),
            summary: format!("由缓存裁决（{} 次命中）", entry.times_seen),
            url: None,
            attributes: json!({
                "signature": entry.signature,
                "promoted": entry.promoted_at.is_some(),
                "times_seen": entry.times_seen,
            }),
            confidence: entry.confidence_for_use(),
            // A promoted entry is a rule; an unpromoted one is still agent-derived.
            provenance: if entry.promoted_at.is_some() {
                Provenance::Rule
            } else {
                Provenance::Agent
            },
            state: "new".to_string(),
            fingerprint: entry.signature.clone(),
            first_seen_at: now_iso.to_string(),
            last_seen_at: now_iso.to_string(),
        });
    }

    // --- cache misses: call the model in bounded batches
    for chunk in misses.chunks(MAX_BATCH) {
        let verdicts = escalator.adjudicate(chunk).await?;
        if verdicts.len() != chunk.len() {
            // A model that returns the wrong arity is untrustworthy; drop the
            // batch rather than silently mismatching verdicts to items.
            continue;
        }
        for (req, verdict) in chunk.iter().zip(verdicts) {
            db.upsert_escalation_cache(&req.signature, &verdict, now_iso)?;
            findings.push(Finding {
                id: format!("esc_{}", &req.signature[req.signature.len().saturating_sub(24)..]),
                bot_id: bot_id.to_string(),
                kind: "escalated".to_string(),
                subject: req.subject.clone(),
                severity: verdict.severity,
                title: verdict.title.clone(),
                summary: verdict.reason.clone(),
                url: None,
                attributes: json!({
                    "signature": req.signature,
                    "promoted": false,
                    "just_adjudicated": true,
                }),
                confidence: verdict.confidence,
                provenance: Provenance::Agent,
                state: "new".to_string(),
                fingerprint: req.signature.clone(),
                first_seen_at: now_iso.to_string(),
                last_seen_at: now_iso.to_string(),
            });
        }
    }

    Ok(findings)
}

// ---------------------------------------------------------------------------
// Built-in escalator: asks the configured OpenAI-compatible endpoint for a
// JSON verdict per item. Constructed lazily so a Bot without an agent gets no
// escalation at all (rather than failing every run).
// ---------------------------------------------------------------------------

pub struct LlmEscalator {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub timeout_seconds: u64,
    pub runtime: Option<crate::config::ResolvedAgentRuntime>,
}

impl Escalator for LlmEscalator {
    fn adjudicate<'a>(
        &'a self,
        requests: &'a [EscalationRequest],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<EscalationVerdict>>> + Send + 'a>>
    {
        Box::pin(async move {
            let items: Vec<Value> = requests
                .iter()
                .map(|r| json!({"subject": r.subject, "kind": r.kind, "payload": r.payload}))
                .collect();

            let system = "你是一个判定器。对每个条目输出严格 JSON，不要任何解释性文字。\n\
                          格式：{\"verdicts\":[{\"severity\":\"critical|high|medium|low|info\",\
                          \"title\":\"简短标题\",\"reason\":\"依据\",\"confidence\":0.0-1.0}]}\n\
                          条目数量必须与输入一致，顺序必须一致。";

            let instruction = serde_json::to_string(&items)?;
            let content = if let Some(runtime) = &self.runtime {
                crate::agent_cli::complete_text(runtime, system, &instruction, self.timeout_seconds).await?
            } else {
                let http = crate::http::HttpClient::new(self.timeout_seconds, None, false)?;
                let payload = json!({
                    "model": self.model,
                    "temperature": 0.0,
                    "messages": [
                        {"role": "system", "content": system},
                        {"role": "user", "content": instruction}
                    ]
                });
                let endpoint = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
                let auth = format!("Bearer {}", self.api_key.trim());
                let resp = http
                    .post_json(&endpoint, &payload, &[("Authorization", auth.as_str())], Some(self.timeout_seconds))
                    .await?;
                resp.pointer("/choices/0/message/content")
                    .and_then(|value| value.as_str())
                    .ok_or_else(|| anyhow::anyhow!("模型未返回内容"))?
                    .to_owned()
            };

            // The model may wrap JSON in a fence; take the outermost object.
            let json_text = extract_json_object(&content)
                .ok_or_else(|| anyhow::anyhow!("模型输出不是合法 JSON：{}", &content.chars().take(200).collect::<String>()))?;

            let parsed: Value = serde_json::from_str(&json_text)?;
            let arr = parsed
                .get("verdicts")
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow::anyhow!("缺少 verdicts 数组"))?;

            let mut out = Vec::with_capacity(arr.len());
            for v in arr {
                out.push(EscalationVerdict {
                    severity: Severity::parse(
                        v.get("severity").and_then(|x| x.as_str()).unwrap_or("info"),
                    ),
                    title: v
                        .get("title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("模型裁决")
                        .to_string(),
                    reason: v
                        .get("reason")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    confidence: v
                        .get("confidence")
                        .and_then(|x| x.as_f64())
                        .unwrap_or(0.5)
                        .clamp(0.0, 1.0) as f32,
                });
            }
            Ok(out)
        })
    }
}

fn extract_json_object(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end <= start {
        return None;
    }
    Some(raw[start..=end].to_string())
}
