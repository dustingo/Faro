//! `http-probe` — checks a set of URLs and reports status + latency.
//!
//! A worked example of what an adapter must NOT do: it records what the
//! endpoint did, and leaves "is 1.8s too slow?" to the Bot's predicates.

use anyhow::Result;
use serde_json::json;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{RawObservation, SourceSpec};
use std::time::Instant;

pub struct HttpProbeAdapter;

impl Adapter for HttpProbeAdapter {
    fn id(&self) -> &'static str {
        "http-probe"
    }

    fn describe(&self) -> &'static str {
        "探测 HTTP 端点的状态码与延迟"
    }

    fn fetch<'a>(
        &'a self,
        ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            // `targets` in params allows one source to cover many URLs;
            // falls back to the single `target` field.
            let mut urls: Vec<String> = source
                .params
                .get("targets")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| {
                            t.as_str()
                                .map(String::from)
                                .or_else(|| t.get("url").and_then(|u| u.as_str()).map(String::from))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if urls.is_empty() && !source.target.trim().is_empty() {
                urls.push(source.target.trim().to_string());
            }

            let expect_status = source
                .params
                .get("expect_status")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as i32;

            let mut out = Vec::new();
            for url in urls {
                let started = Instant::now();
                // We only need to know whether it answered; the body is irrelevant.
                let probe = ctx.http.get_text(&url, &[]).await;
                let latency_ms = started.elapsed().as_millis() as i64;

                let (ok, status_code, error) = match probe {
                    Ok(_) => (true, Some(expect_status), None),
                    Err(e) => {
                        let msg = e.to_string();
                        // Our HttpClient returns the status in the error when
                        // the endpoint answered with a non-2xx.
                        let code = msg
                            .strip_prefix("HTTP ")
                            .and_then(|rest| rest.split_whitespace().next())
                            .and_then(|c| c.parse::<i32>().ok());
                        (false, code, Some(msg))
                    }
                };

                out.push(RawObservation::new(
                    url.clone(),
                    "http_probe",
                    json!({
                        "url": url,
                        "ok": ok,
                        "status_code": status_code,
                        "latency_ms": latency_ms,
                        // 0.0 = reachable, 1.0 = failed. Judged by predicate.
                        "failed": if ok { 0.0 } else { 1.0 },
                        "status_ok": if ok { 0.0 } else { 1.0 },
                        "error": error,
                        "checked_at": ctx.now.to_rfc3339(),
                    }),
                ));
            }

            if out.is_empty() {
                anyhow::bail!("http-probe 未配置任何目标 URL");
            }
            Ok(out)
        })
    }
}
