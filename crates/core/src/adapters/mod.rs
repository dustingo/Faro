//! Adapters — the only part of a Bot that knows about a specific vertical.
//!
//! An Adapter answers exactly one question: **"what does the outside world look
//! like right now?"** It must not judge, notify, or write findings. That
//! separation is what makes judgment replayable.
//!
//! Adding a vertical means registering an Adapter, not adding a `bot_type`.

use std::future::Future;
use std::pin::Pin;

use anyhow::Result;
use chrono::{DateTime, FixedOffset};

use crate::config::AppSettings;
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{RawObservation, SourceSpec};
use crate::pipeline::ProgressCallback;
use crate::scheduler::CancelToken;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Everything an adapter is allowed to touch.
pub struct AdapterCtx<'a> {
    pub execution: &'a crate::execution::Execution,
    pub bot_id: &'a str,
    pub tool_ids: &'a [String],
    pub run_dir: &'a std::path::Path,
    pub settings: &'a AppSettings,
    pub http: &'a HttpClient,
    pub db: &'a Database,
    pub now: DateTime<FixedOffset>,
    pub progress: Option<ProgressCallback>,
    pub cancel: Option<CancelToken>,
    pub chain_context: Option<&'a crate::memory::ChainTriggerContext>,
}

pub trait Adapter: Send + Sync {
    /// Registry key, e.g. `http-probe`.
    fn id(&self) -> &'static str;

    /// Human description shown in the GUI.
    fn describe(&self) -> &'static str;

    /// Fetch raw observations. Pure with respect to judgment: no side effects
    /// beyond performing the fetch itself.
    fn fetch<'a>(
        &'a self,
        ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>>;
}

// ---------------------------------------------------------------------------

pub mod agent;
pub mod bot_findings;
pub mod cli;
pub mod http_probe;
pub mod test_source;

/// Resolve an adapter by registry key.
pub fn resolve(id: &str) -> Option<Box<dyn Adapter>> {
    match id.trim() {
        "http-probe" => Some(Box::new(http_probe::HttpProbeAdapter)),
        "cli" => Some(Box::new(cli::CliAdapter)),
        "agent" => Some(Box::new(agent::AgentAdapter)),
        "test" => Some(Box::new(test_source::TestAdapter)),
        "bot-findings" => Some(Box::new(bot_findings::BotFindingsAdapter)),
        // `legacy` is handled before we ever get here — see runtime.
        _ => None,
    }
}

/// Registry listing for the GUI.
pub fn catalog() -> Vec<(&'static str, &'static str)> {
    vec![
        ("http-probe", "探测 HTTP 端点的状态码与延迟"),
        ("cli", "执行已注册的 CLI 工具"),
        ("agent", "交由 Agent 运行时调研"),
        ("test", "内置自检数据源，用于验证规则"),
        ("bot-findings", "读取另一个 Bot 的近期结论（黑板通信）"),
    ]
}
