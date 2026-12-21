//! `bot-findings` — reads another Bot's recent findings.
//!
//! This is how Bots communicate: **through the database, never by calling each
//! other.** Bot B declares Bot A as a source, and A's findings become B's
//! observations. Three consequences that matter:
//!
//! * the dependency is explicit in configuration, so it can be drawn and checked;
//! * B can be re-judged against the *historic* findings of A, so replay works;
//! * A does not know B exists — no cycles, no deadlocks, no shared failure.

use anyhow::Result;
use serde_json::json;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{RawObservation, SourceSpec};

pub struct BotFindingsAdapter;

impl Adapter for BotFindingsAdapter {
    fn id(&self) -> &'static str {
        "bot-findings"
    }

    fn describe(&self) -> &'static str {
        "读取另一个 Bot 的近期结论（黑板通信）"
    }

    fn fetch<'a>(
        &'a self,
        ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            // `target` names the upstream Bot; params may also carry it.
            let upstream = if !source.target.trim().is_empty() {
                source.target.trim().to_string()
            } else {
                source
                    .params
                    .get("from_bot")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            if upstream.is_empty() {
                anyhow::bail!("bot-findings 需要指定上游 Bot 的 ID");
            }
            if upstream == ctx.bot_id {
                anyhow::bail!("bot-findings 不能把 Bot 自己作为上游（会形成自环）");
            }

            let within_seconds = source
                .params
                .get("within_seconds")
                .and_then(|v| v.as_u64())
                .unwrap_or(source.window_seconds.max(60));

            let limit = source
                .params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as usize;

            let cutoff_dt = ctx.now - chrono::Duration::seconds(within_seconds as i64);
            let cutoff = crate::config::format_local_sec(cutoff_dt);

            let findings = ctx.db.list_findings(&upstream, limit)?;

            let out: Vec<RawObservation> = findings
                .into_iter()
                // Only findings inside the window; the table has no time filter
                // on list_findings because the GUI wants "latest regardless".
                .filter(|f| {
                    chrono::DateTime::parse_from_rfc3339(&f.last_seen_at)
                        .map(|ts| ts >= cutoff_dt)
                        .unwrap_or_else(|_| f.last_seen_at.as_str() >= cutoff.as_str())
                })
                .map(|f| {
                    let sev_rank = match f.severity {
                        crate::models::Severity::Critical => 4.0,
                        crate::models::Severity::High => 3.0,
                        crate::models::Severity::Medium => 2.0,
                        crate::models::Severity::Low => 1.0,
                        crate::models::Severity::Info => 0.0,
                    };
                    RawObservation::new(
                        // Namespaced so an upstream subject never collides with
                        // one of this Bot's own subjects.
                        format!("{}::{}", upstream, f.subject),
                        "upstream_finding",
                        json!({
                            "from_bot": upstream,
                            "upstream_finding_id": f.id,
                            "upstream_severity": f.severity.as_str(),
                            // Numeric view, so predicates can threshold on it.
                            "severity_rank": sev_rank,
                            "title": f.title,
                            "summary": f.summary,
                            "url": f.url,
                            "confidence": f.confidence,
                            "provenance": f.provenance.as_str(),
                            "upstream_last_seen_at": f.last_seen_at,
                            "failed": 0.0,
                        }),
                    )
                })
                .collect();

            Ok(out)
        })
    }
}
