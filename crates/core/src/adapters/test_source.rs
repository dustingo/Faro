//! `test` — a deterministic adapter used to prove the observe/judge split.
//!
//! It emits whatever values the source params declare, so a rule can be
//! exercised end to end without touching the network. This is what makes
//! replay and threshold tuning testable.

use anyhow::Result;
use serde_json::json;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{RawObservation, SourceSpec};

pub struct TestAdapter;

impl Adapter for TestAdapter {
    fn id(&self) -> &'static str {
        "test"
    }

    fn describe(&self) -> &'static str {
        "内置自检数据源，用于验证规则"
    }

    fn fetch<'a>(
        &'a self,
        _ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            // params.samples: [{ subject, metric, value }]
            let samples = source
                .params
                .get("samples")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            if samples.is_empty() {
                // Default: one sample the built-in test rules understand.
                return Ok(vec![RawObservation::new(
                    "sample",
                    "test",
                    json!({ "metric": "value", "value": 0.0 }),
                )]);
            }

            Ok(samples
                .into_iter()
                .enumerate()
                .map(|(i, s)| {
                    let subject = s
                        .get("subject")
                        .and_then(|v| v.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| format!("sample_{i}"));
                    RawObservation::new(subject, "test", s.clone())
                })
                .collect())
        })
    }
}
