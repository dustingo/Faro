use crate::config::{AppSettings, ResolvedAgentRuntime, RuntimePaths};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{BotRecord, BotRunRecord};
use crate::pipeline::{emit_progress, ensure_initialized, BotRunOptions};
use anyhow::Result;
use sha2::{Digest, Sha256};

/// 这个 Bot 实际要用的 Agent 运行时。
pub fn resolve_agent_runtime<'a>(
    global: &'a AppSettings,
    bot: &BotRecord,
) -> Option<&'a crate::config::AgentRuntime> {
    let wanted = match bot.config.agent_runtime_id.trim() {
        "" => global.default_agent_runtime_id.trim(),
        id => id,
    };
    global
        .agent_runtimes
        .iter()
        .find(|r| !wanted.is_empty() && r.id == wanted)
        .or_else(|| global.agent_runtimes.first())
}

pub fn effective_settings_for_bot(global: &AppSettings, bot: &BotRecord) -> AppSettings {
    let mut s = global.clone();
    s.notify_enabled = bot.config.notify_enabled;
    s.notify_channels = if bot.config.notify_channels.is_empty() {
        vec!["file".into()]
    } else {
        bot.config.notify_channels.clone()
    };
    let uses_agent = bot.bot_type == "agent_task"
        || bot.spec.as_ref().is_some_and(|sp| sp.sources.iter().any(|src| src.adapter == "agent"));
    s.agent_runtime = bot.config.agent_runtime.clone().or_else(|| {
        (bot.config.inherit_agent_runtime && uses_agent)
            .then(|| resolve_agent_runtime(global, bot))
            .flatten()
            .map(|r| ResolvedAgentRuntime {
                cli_id: r.cli_id.trim().into(),
                command: r.command.trim().into(),
                model: r.model.trim().into(),
                env: r.env.clone(),
            })
    });
    s.apply_env_overrides();
    s
}

pub fn build_http_client(settings: &AppSettings) -> Result<HttpClient> {
    let proxy = Some(settings.egress_proxy_url.trim()).filter(|s| !s.is_empty());
    HttpClient::with_proxy_policy(
        settings.http_timeout_seconds,
        proxy,
        settings.allow_private_network,
        settings.proxy_filters_destinations,
    )
}

pub fn sha256_hex(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// Execute a Bot via the unified Faro `BotSpec` runtime.
pub async fn dispatch_bot_run(
    db: &Database,
    paths: &RuntimePaths,
    bot_id: &str,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    ensure_initialized(db, paths)?;
    let bot = db.get_bot(bot_id)?.ok_or_else(|| anyhow::anyhow!("Bot '{bot_id}' 不存在"))?;
    let spec = bot.effective_spec();
    if spec.sources.iter().any(|s| s.enabled && s.adapter == "legacy") {
        anyhow::bail!("该 Bot 使用的旧版内置模板已下线，请重新创建为 AI 任务或脚本任务");
    }
    emit_progress(&opts.progress, &bot.id, "prepare", format!("开始运行 {}", bot.name), None);
    crate::runtime::run(db, paths, &bot, &spec, opts).await
}
