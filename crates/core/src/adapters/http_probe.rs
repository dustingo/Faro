//! HTTP observations record actual status, latency, and configured check results.

use std::{sync::OnceLock, time::Instant};
use anyhow::Result;
use serde_json::{json, Value};

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{RawObservation, SourceSpec};

struct ProbeTarget { name: String, url: String, expect_status: u16, keyword: String }

fn sanitize_error(raw: &str) -> String {
    static URL_QUERY_RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = URL_QUERY_RE.get_or_init(|| regex::Regex::new(r"(https?://[^\s?]+)\?[^\s]+").unwrap());
    crate::privacy::text(&re.replace_all(raw, "$1"))
}

fn target_from_params(url: &str, params: &Value) -> ProbeTarget {
    let url = url.trim().to_string();
    let name = params.get("name").and_then(Value::as_str).unwrap_or("").trim();
    ProbeTarget {
        name: if name.is_empty() { url.clone() } else { name.to_string() },
        url,
        expect_status: params.get("expect_status").and_then(Value::as_u64).and_then(|s| u16::try_from(s).ok()).unwrap_or(200),
        keyword: params.get("keyword").and_then(Value::as_str).unwrap_or("").trim().to_string(),
    }
}

pub struct HttpProbeAdapter;

impl Adapter for HttpProbeAdapter {
    fn id(&self) -> &'static str { "http-probe" }
    fn describe(&self) -> &'static str { "探测 HTTP 端点的状态码与延迟" }

    fn fetch<'a>(&'a self, ctx: &'a AdapterCtx<'a>, source: &'a SourceSpec) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            let params = &source.params;
            let mut targets: Vec<ProbeTarget> = params.get("targets").and_then(Value::as_array).into_iter().flatten()
                .filter_map(|t| match t.as_str() {
                    Some(url) => Some(target_from_params(url, params)),
                    None => {
                        let url = t.get("url")?.as_str()?;
                        let mut f = params.as_object().cloned().unwrap_or_default();
                        f.extend(t.as_object()?.clone());
                        Some(target_from_params(url, &Value::Object(f)))
                    }
                }).filter(|t| !t.url.is_empty()).collect();
            if targets.is_empty() && !source.target.trim().is_empty() { targets.push(target_from_params(&source.target, params)); }
            if targets.is_empty() { anyhow::bail!("http-probe 未配置任何目标 URL"); }

            let timeout = params.get("timeout_seconds").and_then(Value::as_u64);
            let mut observations = Vec::with_capacity(targets.len());
            for t in targets {
                if ctx.cancel.as_ref().is_some_and(|c| c.is_cancelled()) { anyhow::bail!("任务已手动停止"); }
                let started = Instant::now();
                let resp = match &ctx.cancel {
                    Some(c) => tokio::select! { biased; _ = c.cancelled() => anyhow::bail!("任务已手动停止"), r = ctx.http.get_response(&t.url, &[], timeout) => r },
                    None => ctx.http.get_response(&t.url, &[], timeout).await,
                };
                let (status_code, error) = match resp {
                    Ok(r) => {
                        let actual = r.status().as_u16();
                        let err = if actual != t.expect_status { Some(format!("HTTP {actual}，预期 {}", t.expect_status)) }
                            else if t.keyword.is_empty() { None }
                            else {
                                match ctx.http.read_text(r).await {
                                    Ok(b) if b.contains(&t.keyword) => None,
                                    Ok(_) => Some(format!("未匹配关键字 '{}'", t.keyword)),
                                    Err(e) => Some(sanitize_error(&e.to_string())),
                                }
                            };
                        (Some(actual), err)
                    }
                    Err(e) => (None, Some(sanitize_error(&e.to_string()))),
                };
                let ok = error.is_none();
                observations.push(RawObservation::new(&t.url, "http_probe", json!({
                    "url": t.url, "name": t.name, "ok": ok, "status_code": status_code,
                    "latency_ms": started.elapsed().as_millis() as i64,
                    "failed": if ok { 0.0 } else { 1.0 }, "status_ok": if ok { 1.0 } else { 0.0 },
                    "error": error, "checked_at": ctx.now.to_rfc3339(),
                })));
            }
            Ok(observations)
        })
    }
}
