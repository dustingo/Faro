//! Learning uses task identity, not the mutable Bot name or the time of its last update.
use crate::{bots::sha256_hex, memory::truncate_chars, privacy, BotRecord, Database};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Serialize)]
pub struct LearningStat {
    pub bot_id: String,
    pub bot_name: String,
    pub bot_type: String,
    pub runs: i64,
    pub successful_runs: i64,
    pub active_days: i64,
    pub average_seconds: Option<f64>,
    pub version: String,
    pub matched: i64,
    pub matched_ok: i64,
    pub matched_days: i64,
}

pub fn task_version(bot: &BotRecord) -> String {
    let spec = bot.effective_spec();
    let sources = spec
        .sources
        .iter()
        .filter(|s| s.enabled)
        .collect::<Vec<_>>();
    sha256_hex(
        &json!([
            bot.created_at,
            bot.bot_type,
            sources,
            spec.judge,
            bot.config.execution.cwd,
            bot.config.tool_ids,
            bot.config.chain_trigger
        ])
        .to_string(),
    )
}

/// Only extract the fields the user can review before sending. Never include environment,
/// entire raw payloads, session IDs or configured tool arguments.
pub fn evidence(db: &Database, bot_id: &str, version: &str, ids: &[i64]) -> Result<String> {
    ensure!((1..=10).contains(&ids.len()), "请选择 1 至 10 条记录");
    let bot = db.get_bot(bot_id)?.context("Bot 已删除")?;
    ensure!(task_version(&bot) == version, "任务已修改，请刷新学习中心");
    let clean = |s: &str, n| {
        truncate_chars(
            &privacy::output(
                s,
                bot.config
                    .execution
                    .env
                    .iter()
                    .filter(|(k, _)| privacy::sensitive(k))
                    .map(|(_, v)| v.as_str()),
            ),
            n,
        )
    };
    let mut samples = Vec::new();
    let mut current = false;
    for id in ids {
        let r = db.get_bot_run(bot_id, *id)?.context("记录不存在或已清理")?;
        let payload = &r.output.payload;
        let known = payload["task_version"].as_str();
        ensure!(known.is_none_or(|v| v == version), "不能混用不同任务版本");
        current |= known.is_some();
        let mut events = vec![];
        let mut result = String::new();
        for obs in payload["observations"]
            .as_array()
            .into_iter()
            .flatten()
            .take(5)
        {
            let fields = &obs["payload"];
            for event in fields["tool_events"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .take(12)
            {
                events.push(clean(event, 64));
            }
            for key in ["text", "stdout", "stderr", "error"] {
                if let Some(s) = fields[key].as_str() {
                    result.push_str(&clean(s, 1200));
                    result.push('\n');
                }
            }
        }
        if result.trim().is_empty() {
            result = clean(&r.output.markdown, 1200);
        }
        samples.push(json!({"run":id,"version":if known.is_some(){"current"}else{"unknown"},"status":r.status,"events":events.into_iter().take(12).collect::<Vec<_>>(),"result":truncate_chars(&result,1200),"error":clean(r.error.as_deref().unwrap_or(""),300)}));
    }
    let spec = bot.effective_spec();
    let goals = spec
        .sources
        .iter()
        .filter(|s| s.enabled && current)
        .filter_map(|s| s.params["instruction"].as_str())
        .take(3)
        .map(|s| clean(s, 1000))
        .collect::<Vec<_>>();
    Ok(serde_json::to_string_pretty(
        &json!({"current_goals":goals,"samples":samples}),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{beijing_now, format_beijing_sec},
        BotConfig, BotRunOutput,
    };
    #[test]
    fn versioned_history_is_scoped_and_redacted() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("faro.db"))?;
        let now = beijing_now();
        let stamp = format_beijing_sec(now);
        let mut cfg = BotConfig {
            params: json!({"instruction":"summarize"}),
            ..Default::default()
        };
        let bot = db.upsert_bot("a", "A", "", "agent_task", true, &cfg, &stamp)?;
        let version = task_version(&bot);
        assert_eq!(db.learning_stats()?[0].runs, 0);
        let mut ids = vec![];
        for days in [1, 2, 3, 4, 5, 6, 40] {
            let time = format_beijing_sec(now - chrono::Duration::days(days));
            let output = BotRunOutput {
                kind: "observation".into(),
                title: "".into(),
                summary: "".into(),
                item_count: 0,
                markdown: "token=hiddenvalue".into(),
                payload: if days == 6 {
                    json!({})
                } else {
                    json!({"task_version":version})
                },
            };
            ids.push(db.save_bot_run(
                "a",
                None,
                "manual",
                &time,
                &time,
                if days == 1 { "failed" } else { "ok" },
                "",
                "",
                "",
                0,
                0,
                false,
                &output,
                &[],
                None,
            )?);
        }
        let r = db.learning_stats()?.remove(0);
        assert_eq!(
            (r.runs, r.matched, r.matched_ok, r.matched_days),
            (6, 5, 4, 5)
        );
        assert!(!evidence(&db, "a", &version, &ids)?.contains("hiddenvalue"));
        assert!(evidence(&db, "b", &version, &ids).is_err());
        cfg.params = json!({"instruction":"different"});
        let edited = db.upsert_bot("a", "A", "", "agent_task", true, &cfg, &stamp)?;
        assert_eq!(db.learning_stats()?[0].matched, 0);
        assert!(evidence(&db, "a", &task_version(&edited), &ids).is_err());
        assert!(!evidence(&db, "a", &task_version(&edited), &ids[5..6])?.contains("different"));
        Ok(())
    }
}
