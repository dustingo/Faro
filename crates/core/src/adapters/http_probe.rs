//! HTTP observations record the actual status and the result of the configured checks.

use anyhow::Result;
use serde_json::{json, Value};
use std::time::Instant;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{RawObservation, SourceSpec};

struct ProbeTarget {
    name: String,
    url: String,
    expect_status: u16,
    keyword: String,
}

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
            let params = &source.params;
            let targets = params.get("targets").and_then(Value::as_array);
            let mut targets: Vec<ProbeTarget> = targets
                .into_iter()
                .flatten()
                .filter_map(|target| {
                    if let Some(url) = target.as_str() {
                        return Some(target_from_params(url, params));
                    }
                    let url = target.get("url")?.as_str()?;
                    let mut fields = params.as_object().cloned().unwrap_or_default();
                    fields.extend(target.as_object()?.clone());
                    Some(target_from_params(url, &Value::Object(fields)))
                })
                .filter(|target| !target.url.is_empty())
                .collect();
            if targets.is_empty() && !source.target.trim().is_empty() {
                targets.push(target_from_params(&source.target, params));
            }
            if targets.is_empty() {
                anyhow::bail!("http-probe 未配置任何目标 URL");
            }

            let timeout = params.get("timeout_seconds").and_then(Value::as_u64);
            let mut observations = Vec::with_capacity(targets.len());
            for target in targets {
                let started = Instant::now();
                let (status_code, error) =
                    match ctx.http.get_response(&target.url, &[], timeout).await {
                        Ok(response) => {
                            let actual = response.status().as_u16();
                            let error = if actual != target.expect_status {
                                Some(format!("HTTP {actual}，预期 {}", target.expect_status))
                            } else if target.keyword.is_empty() {
                                None
                            } else {
                                match ctx.http.read_text(response).await {
                                    Ok(body) if body.contains(&target.keyword) => None,
                                    Ok(_) => Some(format!("未匹配关键字 '{}'", target.keyword)),
                                    Err(err) => Some(err.to_string()),
                                }
                            };
                            (Some(actual), error)
                        }
                        Err(error) => (None, Some(error.to_string())),
                    };
                let ok = error.is_none();
                observations.push(RawObservation::new(
                    &target.url,
                    "http_probe",
                    json!({
                        "url": target.url,
                        "name": target.name,
                        "ok": ok,
                        "status_code": status_code,
                        "latency_ms": started.elapsed().as_millis() as i64,
                        "failed": if ok { 0.0 } else { 1.0 },
                        "status_ok": if ok { 0.0 } else { 1.0 },
                        "error": error,
                        "checked_at": ctx.now.to_rfc3339(),
                    }),
                ));
            }
            Ok(observations)
        })
    }
}

fn target_from_params(url: &str, params: &Value) -> ProbeTarget {
    let url = url.trim().to_string();
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    ProbeTarget {
        name: if name.is_empty() {
            url.clone()
        } else {
            name.to_string()
        },
        url,
        expect_status: params
            .get("expect_status")
            .and_then(Value::as_u64)
            .and_then(|status| u16::try_from(status).ok())
            .unwrap_or(200),
        keyword: params
            .get("keyword")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
    }
}
