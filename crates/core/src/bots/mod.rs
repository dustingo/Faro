pub mod agent_task;

use crate::config::{AppSettings, ModelConnection, RuntimePaths};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{BotRecord, BotRunRecord};
use crate::pipeline::{emit_progress, ensure_initialized, BotRunOptions};
use anyhow::Result;
use sha2::{Digest, Sha256};

/// Bot 实际要用的那条模型连接。
pub fn resolve_model_connection<'a>(
    global: &'a AppSettings,
    bot: &BotRecord,
) -> Option<&'a ModelConnection> {
    let mut wanted = bot.config.model_connection_id.trim();
    if wanted.is_empty() {
        wanted = global.default_connection_id.trim();
    }
    global
        .model_connections
        .iter()
        .find(|c| !wanted.is_empty() && c.id == wanted)
        .or_else(|| global.model_connections.first())
}

/// 这个 Bot 实际要用的 Agent 运行时。
pub fn resolve_agent_runtime<'a>(
    global: &'a AppSettings,
    bot: &BotRecord,
) -> Option<&'a crate::config::AgentRuntime> {
    let mut wanted = bot.config.agent_runtime_id.trim();
    if wanted.is_empty() {
        wanted = global.default_agent_runtime_id.trim();
    }
    global
        .agent_runtimes
        .iter()
        .find(|r| !wanted.is_empty() && r.id == wanted)
        .or_else(|| global.agent_runtimes.first())
}

pub fn effective_settings_for_bot(global: &AppSettings, bot: &BotRecord) -> AppSettings {
    let mut s = global.clone();
    let connection = resolve_model_connection(global, bot);
    let mut llm_on = false;
    if let Some(conn) = connection {
        if !conn.base_url.trim().is_empty() {
            s.llm_base_url = conn.base_url.trim().trim_end_matches('/').to_string();
        }
        if !conn.api_key.trim().is_empty() {
            s.llm_api_key = conn.api_key.trim().to_string();
        }
        if !conn.model.trim().is_empty() {
            s.llm_model = conn.model.trim().to_string();
        }
        s.model_provider = conn.provider.trim().to_string();
        llm_on = true;
    } else {
        if !bot.config.llm_base_url.trim().is_empty() {
            s.llm_base_url = bot.config.llm_base_url.clone();
        }
        if !bot.config.llm_api_key.trim().is_empty() {
            s.llm_api_key = bot.config.llm_api_key.clone();
        }
        if !bot.config.llm_model.trim().is_empty() {
            s.llm_model = bot.config.llm_model.clone();
        }
    }

    s.llm_enabled = llm_on || bot.config.llm_enabled || global.llm_enabled;
    s.llm_timeout_seconds = bot.config.llm_timeout_seconds.max(5);
    s.notify_enabled = bot.config.notify_enabled;
    s.notify_channels = if bot.config.notify_channels.is_empty() {
        vec!["file".to_string()]
    } else {
        bot.config.notify_channels.clone()
    };
    s.webhook_feishu = bot.config.webhook_feishu.clone();
    s.webhook_dingtalk = bot.config.webhook_dingtalk.clone();
    s.webhook_wecom = bot.config.webhook_wecom.clone();
    s.webhook_generic = bot.config.webhook_generic.clone();
    s.agent_runtime = bot.config.agent_runtime.clone().or_else(|| {
        let uses_agent = bot.bot_type == "agent_task"
            || bot
                .spec
                .as_ref()
                .is_some_and(|spec| spec.sources.iter().any(|source| source.adapter == "agent"));
        if bot.config.inherit_agent_runtime && uses_agent {
            resolve_agent_runtime(global, bot).map(|r| crate::config::ResolvedAgentRuntime {
                cli_id: r.cli_id.trim().to_string(),
                command: r.command.trim().to_string(),
                model: r.model.trim().to_string(),
                env: r.env.clone(),
            })
        } else {
            None
        }
    });
    s.apply_env_overrides();
    s
}

pub fn build_http_client(settings: &AppSettings) -> Result<HttpClient> {
    let proxy_opt = if settings.egress_proxy_url.trim().is_empty() {
        None
    } else {
        Some(settings.egress_proxy_url.trim())
    };
    HttpClient::with_proxy_policy(
        settings.http_timeout_seconds,
        proxy_opt,
        settings.allow_private_network,
        settings.proxy_filters_destinations,
    )
}

pub fn sha256_hex(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    hex::encode(h.finalize())
}

/// Execute a Bot via the unified Faro `BotSpec` runtime.
pub async fn dispatch_bot_run(
    db: &Database,
    paths: &RuntimePaths,
    bot_id: &str,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    ensure_initialized(db, paths)?;
    let bot = db
        .get_bot(bot_id)?
        .ok_or_else(|| anyhow::anyhow!("Bot '{bot_id}' 不存在"))?;
    let spec = bot.effective_spec();
    if spec
        .sources
        .iter()
        .any(|s| s.enabled && s.adapter == "legacy")
    {
        anyhow::bail!("该 Bot 使用的旧版内置模板已下线，请重新创建为 AI 任务或脚本任务");
    }
    emit_progress(
        &opts.progress,
        &bot.id,
        "prepare",
        format!("开始运行 {}", bot.name),
        None,
    );

    crate::runtime::run(db, paths, &bot, &spec, opts).await
}
