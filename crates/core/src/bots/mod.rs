pub mod agent_task;
pub mod ai_brief;
pub mod rss_digest;
pub mod vuln_radar;

use crate::config::{AppSettings, ModelConnection, RuntimePaths};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{BotRecord, BotRunRecord};
use crate::pipeline::{emit_progress, ensure_initialized, BotRunOptions};
use anyhow::Result;
use sha2::{Digest, Sha256};

/// Bot 实际要用的那条模型连接。
///
/// 优先级：Bot 自己选的 → 系统默认 → 表里第一条（单连接用户不该再被要求
/// 去"设为默认"一次）。找不到就返回 `None`，调用方据此判断"这个 Bot 没有
/// 可用凭据"，而不是拿着空的 base_url 去发请求。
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

/// 这个 Bot 实际生效的提示词。
///
/// 优先级：Bot 自己选的 profile → 系统设置里**同用途**的第一套 → 旧字段
/// `prompt_override`（只为老数据）→ `None`（调用方回落到内置默认）。
/// 提示词和模型连接一样属于工作台，Bot 只存一个引用。
pub fn resolve_prompt(global: &AppSettings, bot: &BotRecord, purpose: &str) -> Option<String> {
    let wanted = bot.config.prompt_profile_id.trim();
    if !wanted.is_empty() {
        if let Some(p) = global.prompt_profiles.iter().find(|p| p.id == wanted) {
            if !p.text.trim().is_empty() {
                return Some(p.text.clone());
            }
        }
    }
    if let Some(p) = global
        .prompt_profiles
        .iter()
        .find(|p| p.purpose.trim() == purpose && !p.text.trim().is_empty())
    {
        return Some(p.text.clone());
    }
    let legacy = bot.config.prompt_override.trim();
    (!legacy.is_empty()).then(|| legacy.to_string())
}

/// 这个 Bot 实际要用的 Agent 运行时。
///
/// 优先级和模型连接一致：Bot 自己选的 → 系统默认 → 表里第一条。找不到就是
/// `None`，调用方据此给出"去全局设置里配一个"的提示，而不是拿空命令去 spawn。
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
    // 选了连接就等于开了模型：这个开关不该需要用户再点一次。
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
        // 兼容：没有连接表的老库仍然可以靠 Bot 上的三个字段跑起来。
        // 只在**没有连接**时才看它们 —— 否则 BotConfig 里那两个非空默认值
        // （deepseek 的 URL 和 model）会盖掉用户刚刚选的连接。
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

    // 旧代码这里是 `s.llm_enabled = bot.config.llm_enabled`，一个默认 false 的
    // Bot 级开关会把全局设置里刚打开的 LLM 又关掉，且界面上看不出来。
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
    // Agent 交付规范：先看用户在工作台里配的那一套，没配才回落到磁盘/内置默认。
    s.agent_system_prompt =
        resolve_prompt(global, bot, crate::config::PURPOSE_AGENT).unwrap_or_default();
    s.agent_runtime = bot.config.agent_runtime.clone().or_else(|| {
        let uses_agent = bot.bot_type == "agent_task"
            || bot.spec.as_ref().is_some_and(|spec| {
                spec.sources.iter().any(|source| source.adapter == "agent")
            });
        if bot.config.inherit_agent_runtime && uses_agent {
            resolve_agent_runtime(global, bot).map(|r| crate::config::ResolvedAgentRuntime {
                cli_id: r.cli_id.trim().to_string(),
                command: r.command.trim().to_string(),
                model: r.model.trim().to_string(),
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

/// Execute a Bot.
///
/// **There is no `match bot.bot_type` here any more.** A Bot is one shape
/// (`BotSpec`); what varies is the adapters it lists. The only remaining branch
/// is the migration bridge for types whose logic has not been ported yet.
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
    let global = db.get_settings()?;
    let spec = bot.effective_spec();
    emit_progress(
        &opts.progress,
        &bot.id,
        "prepare",
        format!("开始运行 {}", bot.name),
        None,
    );

    // Migration bridge: these still run through the pre-unification pipeline
    // until their collectors are ported to first-class adapters.
    let is_legacy = spec.sources.iter().any(|s| s.enabled && s.adapter == "legacy");
    if is_legacy {
        return match bot.bot_type.as_str() {
            "vuln_radar" | "radar" | "sentinel" => {
                vuln_radar::run(db, paths, &bot, &global, opts).await
            }
            "rss_digest" | "rss" => rss_digest::run(db, paths, &bot, &global, opts).await,
            "ai_brief" => ai_brief::run(db, paths, &bot, &global, opts).await,
            other => anyhow::bail!("尚无 adapter 的能力类型: {other}"),
        };
    }

    crate::runtime::run(db, paths, &bot, &spec, opts).await
}
