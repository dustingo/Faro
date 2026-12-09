pub mod agent_task;
pub mod ai_brief;
pub mod cli_task;
pub mod http_monitor;
pub mod rss_digest;
pub mod vuln_radar;

use crate::config::{AppSettings, RuntimePaths};
use crate::db::Database;
use crate::http::HttpClient;
use crate::models::{BotRecord, BotRunRecord};
use crate::pipeline::{ensure_initialized, BotRunOptions};
use anyhow::Result;
use sha2::{Digest, Sha256};

pub fn effective_settings_for_bot(global: &AppSettings, bot: &BotRecord) -> AppSettings {
    let mut s = global.clone();
    s.llm_enabled = bot.config.llm_enabled;
    if !bot.config.llm_base_url.trim().is_empty() {
        s.llm_base_url = bot.config.llm_base_url.clone();
    }
    if !bot.config.llm_api_key.trim().is_empty() {
        s.llm_api_key = bot.config.llm_api_key.clone();
    }
    if !bot.config.llm_model.trim().is_empty() {
        s.llm_model = bot.config.llm_model.clone();
    }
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
    s.apply_env_overrides();
    s
}

pub fn build_http_client(settings: &AppSettings) -> Result<HttpClient> {
    let proxy_opt = if settings.egress_proxy_url.trim().is_empty() {
        None
    } else {
        Some(settings.egress_proxy_url.trim())
    };
    HttpClient::new(
        settings.http_timeout_seconds,
        proxy_opt,
        settings.allow_private_network,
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
