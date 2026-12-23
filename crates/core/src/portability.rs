//! Portable Bot & chain configuration export/import (`faro-bots-v1`).
//!
//! Exports redact literal sensitive environment variables to `${KEY}` placeholders
//! while preserving `${VAR}` and `op://` dynamic references, and strip machine-local
//! CLI executable paths so bundles move cleanly across devices.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use crate::models::ChainTrigger;
use crate::config::{format_local_sec, local_now};
use crate::db::Database;
use crate::models::{BotConfig, BotRecord, BotSpec};

pub const EXPORT_SCHEMA_V1: &str = "faro-bots-v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedBot {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub bot_type: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub config: BotConfig,
    #[serde(default)]
    pub spec: BotSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedSchedule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub hour: u32,
    pub minute: u32,
    #[serde(default = "default_weekdays")]
    pub weekdays: Vec<u8>,
    #[serde(default)]
    pub recurrence: String,
    #[serde(default)]
    pub bot_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotExportBundle {
    pub schema: String,
    pub exported_at: String,
    pub bots: Vec<ExportedBot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<ExportedSchedule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOutcome {
    pub bundle: BotExportBundle,
    /// `(bot_id, env_key)` pairs whose literal secret values were replaced with `${KEY}`.
    pub sanitized_env_keys: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportOutcome {
    pub imported_bot_ids: Vec<String>,
    pub imported_schedule_ids: Vec<String>,
    pub id_remaps: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_weekdays() -> Vec<u8> {
    vec![1, 2, 3, 4, 5, 6, 7]
}

fn is_dynamic_secret_ref(val: &str) -> bool {
    let trimmed = val.trim();
    trimmed.starts_with("op://")
        || (trimmed.starts_with("${") && trimmed.ends_with('}') && trimmed.len() > 3)
}

fn sanitize_env_map(
    bot_id: &str,
    env: &mut BTreeMap<String, String>,
    sanitized: &mut Vec<(String, String)>,
) {
    for (key, value) in env.iter_mut() {
        if value.trim().is_empty() || is_dynamic_secret_ref(value) {
            continue;
        }
        let looks_secret = crate::privacy::sensitive(key) || crate::privacy::text(value) != *value;
        if looks_secret {
            *value = format!("${{{}}}", key.trim());
            sanitized.push((bot_id.to_string(), key.clone()));
        }
    }
}

fn expand_chain_ids(all_bots: &[BotRecord], seeds: &[String]) -> HashSet<String> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut parent: HashMap<&str, &str> = HashMap::new();
    for b in all_bots {
        if let Some(t) = b.config.chain_trigger.as_ref().filter(|t| t.enabled) {
            let up = t.upstream_bot_id.trim();
            if !up.is_empty() {
                children.entry(up).or_default().push(b.id.as_str());
                parent.insert(b.id.as_str(), up);
            }
        }
    }
    let mut selected: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for id in seeds {
        if selected.insert(id.clone()) {
            queue.push_back(id.clone());
        }
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(&up) = parent.get(cur.as_str()) {
            if selected.insert(up.to_string()) {
                queue.push_back(up.to_string());
            }
        }
        if let Some(downs) = children.get(cur.as_str()) {
            for &down in downs {
                if selected.insert(down.to_string()) {
                    queue.push_back(down.to_string());
                }
            }
        }
    }
    selected
}

/// Topologically sort Bots so upstream triggers always precede their downstreams.
fn topo_sort_exported(bots: Vec<ExportedBot>) -> Result<Vec<ExportedBot>> {
    let by_id: HashMap<String, usize> = bots
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.clone(), i))
        .collect();
    let mut indegree = vec![0usize; bots.len()];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); bots.len()];
    for (idx, bot) in bots.iter().enumerate() {
        if let Some(up) = bot
            .config
            .chain_trigger
            .as_ref()
            .filter(|t| t.enabled)
            .map(|t| t.upstream_bot_id.trim())
            .filter(|s| !s.is_empty())
        {
            if let Some(&up_idx) = by_id.get(up) {
                if up_idx == idx {
                    bail!("导入包中 Bot '{}' 将自身设为上游触发源", bot.id);
                }
                adj[up_idx].push(idx);
                indegree[idx] += 1;
            }
        }
    }
    let mut queue: VecDeque<usize> = indegree
        .iter()
        .enumerate()
        .filter_map(|(i, &deg)| (deg == 0).then_some(i))
        .collect();
    let mut order = Vec::with_capacity(bots.len());
    while let Some(u) = queue.pop_front() {
        order.push(u);
        for &v in &adj[u] {
            indegree[v] -= 1;
            if indegree[v] == 0 {
                queue.push_back(v);
            }
        }
    }
    if order.len() != bots.len() {
        bail!("导入包中存在联动环路，已拒绝导入");
    }
    let mut slots: Vec<Option<ExportedBot>> = bots.into_iter().map(Some).collect();
    Ok(order
        .into_iter()
        .filter_map(|idx| slots[idx].take())
        .collect())
}

/// Export selected Bots (or all Bots when `bot_ids` is empty) into a sanitized, portable bundle.
pub fn export_bots(
    db: &Database,
    bot_ids: &[String],
    include_chain: bool,
    include_schedules: bool,
) -> Result<ExportOutcome> {
    let all_bots = db.list_bots()?;
    let selected_ids: HashSet<String> = if bot_ids.is_empty() {
        all_bots.iter().map(|b| b.id.clone()).collect()
    } else {
        for id in bot_ids {
            if !all_bots.iter().any(|b| b.id == *id) {
                bail!("Bot '{id}' 不存在");
            }
        }
        if include_chain {
            expand_chain_ids(&all_bots, bot_ids)
        } else {
            bot_ids.iter().cloned().collect()
        }
    };

    let mut sanitized_env_keys = Vec::new();
    let mut exported = Vec::new();
    for bot in all_bots
        .into_iter()
        .filter(|b| selected_ids.contains(&b.id))
    {
        let mut config = bot.config.clone();
        config.execution.cwd.clear();
        config.execution.output_dir.clear();
        sanitize_env_map(&bot.id, &mut config.execution.env, &mut sanitized_env_keys);
        if let Some(rt) = config.agent_runtime.as_mut() {
            rt.command.clear();
            sanitize_env_map(&bot.id, &mut rt.env, &mut sanitized_env_keys);
        }
        let spec = bot.effective_spec();
        exported.push(ExportedBot {
            id: bot.id,
            name: bot.name,
            description: bot.description,
            bot_type: bot.bot_type,
            enabled: bot.enabled,
            config,
            spec,
        });
    }
    let bots = topo_sort_exported(exported)?;

    let schedules = if include_schedules {
        db.list_schedules()?
            .into_iter()
            .filter_map(|sch| {
                let matching: Vec<String> = sch
                    .bot_ids
                    .into_iter()
                    .filter(|id| selected_ids.contains(id))
                    .collect();
                if matching.is_empty() {
                    None
                } else {
                    Some(ExportedSchedule {
                        id: sch.id,
                        name: sch.name,
                        enabled: sch.enabled,
                        hour: sch.hour,
                        minute: sch.minute,
                        weekdays: sch.weekdays,
                        recurrence: sch.recurrence,
                        bot_ids: matching,
                    })
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(ExportOutcome {
        bundle: BotExportBundle {
            schema: EXPORT_SCHEMA_V1.to_string(),
            exported_at: format_local_sec(local_now()),
            bots,
            schedules,
        },
        sanitized_env_keys,
    })
}

fn unique_id(base: &str, existing: &HashSet<String>) -> String {
    let first = format!("{base}_imported");
    if !existing.contains(&first) {
        return first;
    }
    for n in 2..=9999 {
        let cand = format!("{base}_imported_{n}");
        if !existing.contains(&cand) {
            return cand;
        }
    }
    format!("{base}_imported_{}", local_now().timestamp())
}

/// Import a `faro-bots-v1` bundle into the database, validating chains and reporting
/// any missing delivery targets or remapped IDs.
pub fn import_bots(
    db: &Database,
    bundle: &BotExportBundle,
    overwrite: bool,
) -> Result<ImportOutcome> {
    if bundle.schema.trim() != EXPORT_SCHEMA_V1 {
        bail!(
            "不支持的导出格式 '{}'（期望 '{}'）",
            bundle.schema,
            EXPORT_SCHEMA_V1
        );
    }
    if bundle.bots.is_empty() {
        bail!("导入包中不包含任何 Bot");
    }

    let ordered = topo_sort_exported(bundle.bots.clone())?;
    let existing_bots = db.list_bots()?;
    let mut existing_bot_ids: HashSet<String> = existing_bots.iter().map(|b| b.id.clone()).collect();
    let mut simulated_triggers: HashMap<String, Option<ChainTrigger>> = existing_bots
        .into_iter()
        .map(|b| (b.id, b.config.chain_trigger))
        .collect();
    let existing_targets = db.get_settings()?.delivery_targets;
    let now_iso = format_local_sec(local_now());

    let mut id_map: HashMap<String, String> = HashMap::new();
    let mut outcome = ImportOutcome::default();

    for bot in &ordered {
        let orig = bot.id.trim();
        crate::config::validate_safe_path_segment("Bot ID", orig)?;
        let target_id = if !overwrite && existing_bot_ids.contains(orig) {
            let remapped = unique_id(orig, &existing_bot_ids);
            outcome.id_remaps.push((orig.to_string(), remapped.clone()));
            remapped
        } else {
            orig.to_string()
        };
        existing_bot_ids.insert(target_id.clone());
        id_map.insert(orig.to_string(), target_id);
    }

    // Prepare and pre-validate all bots and schedules before mutating SQLite.
    let mut prepared_bots = Vec::with_capacity(ordered.len());
    for bot in ordered {
        let target_id = id_map
            .get(bot.id.trim())
            .cloned()
            .unwrap_or_else(|| bot.id.trim().to_string());
        let mut config = bot.config;
        let cwd = config.execution.cwd.trim().to_string();
        if !cwd.is_empty() && !std::path::Path::new(&cwd).is_dir() {
            config.execution.cwd.clear();
            outcome.warnings.push(format!(
                "Bot「{}」的工作目录 '{}' 在本机不存在，已自动清空",
                bot.name, cwd
            ));
        }
        config.execution.validate()?;
        if let Some(trigger) = config.chain_trigger.as_mut().filter(|t| t.enabled) {
            let up = trigger.upstream_bot_id.trim().to_string();
            if let Some(mapped) = id_map.get(&up) {
                trigger.upstream_bot_id = mapped.clone();
            }
        }
        simulated_triggers.insert(target_id.clone(), config.chain_trigger.clone());
        prepared_bots.push((target_id, bot.name, bot.description, bot.bot_type, bot.enabled, config, bot.spec));
    }

    for (target_id, name, _desc, _bt, _en, config, spec) in &prepared_bots {
        if let Some(trigger) = config.chain_trigger.as_ref() {
            crate::chain::validate_chain_trigger_in_map(&simulated_triggers, target_id, trigger)?;
        }

        // Check whether referenced delivery target IDs exist on this device.
        for route in &spec.routes {
            for ch in &route.channels {
                let norm = crate::notifiers::normalize_channel_id(ch);
                if norm.is_empty() || norm == "file" {
                    continue;
                }
                let found = existing_targets.iter().any(|t| {
                    t.id.trim().eq_ignore_ascii_case(&norm)
                        || t.channel.trim().eq_ignore_ascii_case(&norm)
                });
                if !found {
                    outcome.warnings.push(format!(
                        "Bot「{}」引用的投递目标 '{}' 在本机尚未配置，请在设置中补配或重新绑定",
                        name, ch
                    ));
                }
            }
        }
    }

    let mut existing_sch_ids: HashSet<String> =
        db.list_schedules()?.into_iter().map(|s| s.id).collect();
    let mut prepared_schedules = Vec::new();
    for sch in &bundle.schedules {
        let mapped_bots: Vec<String> = sch
            .bot_ids
            .iter()
            .map(|id| id_map.get(id.trim()).cloned().unwrap_or_else(|| id.clone()))
            .collect();
        if mapped_bots.is_empty() {
            continue;
        }
        crate::recurrence::validate(&sch.recurrence, sch.hour, sch.minute, &now_iso)?;
        let target_sch_id = if !overwrite && existing_sch_ids.contains(sch.id.trim()) {
            unique_id(sch.id.trim(), &existing_sch_ids)
        } else {
            sch.id.trim().to_string()
        };
        existing_sch_ids.insert(target_sch_id.clone());
        prepared_schedules.push((target_sch_id, sch, mapped_bots));
    }

    for (target_id, name, desc, bot_type, enabled, config, spec) in prepared_bots {
        db.upsert_bot_with_spec(
            &target_id,
            name.trim(),
            desc.trim(),
            bot_type.trim(),
            enabled,
            &config,
            Some(&spec),
            &now_iso,
        )?;
        outcome.imported_bot_ids.push(target_id);
    }

    for (target_sch_id, sch, mapped_bots) in prepared_schedules {
        db.upsert_recurring_schedule(
            &target_sch_id,
            sch.name.trim(),
            sch.enabled,
            sch.hour,
            sch.minute,
            &sch.weekdays,
            &mapped_bots,
            &now_iso,
            &sch.recurrence,
        )?;
        outcome.imported_schedule_ids.push(target_sch_id);
    }

    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ChainTrigger, RouteSpec, SourceSpec};

    #[test]
    fn export_sanitizes_secrets_preserves_refs_and_imports_chain_topologically() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db_src = Database::open(dir.path().join("src.db"))?;
        let mut up_cfg = BotConfig::default();
        up_cfg
            .execution
            .env
            .insert("API_TOKEN".into(), "plain-secret-value".into());
        up_cfg
            .execution
            .env
            .insert("OP_SECRET".into(), "op://vault/item/pw".into());
        up_cfg
            .execution
            .env
            .insert("ENV_REF".into(), "${HOST_KEY}".into());
        up_cfg.execution.env.insert("APP_MODE".into(), "prod".into());
        let up_spec = BotSpec {
            sources: vec![SourceSpec {
                id: "cli".into(),
                adapter: "cli".into(),
                params: serde_json::json!({"script_command": "/bin/echo", "script_args": ["hi"]}),
                ..SourceSpec::default()
            }],
            routes: vec![RouteSpec::default()],
            ..BotSpec::default()
        };
        db_src.upsert_bot_with_spec(
            "up",
            "上游脚本",
            "",
            "cli_task",
            true,
            &up_cfg,
            Some(&up_spec),
            "2026-12-23T10:00:00+08:00",
        )?;

        let down_cfg = BotConfig {
            chain_trigger: Some(ChainTrigger {
                enabled: true,
                upstream_bot_id: "up".into(),
                when: "on_attention".into(),
            }),
            agent_runtime: Some(crate::config::ResolvedAgentRuntime {
                cli_id: "claude".into(),
                command: "/opt/homebrew/bin/claude".into(),
                model: "claude-sonnet-4-5".into(),
                env: BTreeMap::new(),
            }),
            ..BotConfig::default()
        };
        let down_spec = BotSpec {
            sources: vec![SourceSpec {
                id: "agent".into(),
                adapter: "agent".into(),
                params: serde_json::json!({"instruction": "分析上游异常"}),
                ..SourceSpec::default()
            }],
            routes: vec![RouteSpec {
                channels: vec!["slack_ops".into()],
                ..RouteSpec::default()
            }],
            ..BotSpec::default()
        };
        db_src.upsert_bot_with_spec(
            "down",
            "下游 AI",
            "",
            "agent_task",
            true,
            &down_cfg,
            Some(&down_spec),
            "2026-12-23T10:00:00+08:00",
        )?;

        // Export starting from downstream with include_chain = true
        let exported = export_bots(&db_src, &["down".into()], true, false)?;
        assert_eq!(exported.bundle.bots.len(), 2);
        assert_eq!(exported.bundle.bots[0].id, "up");
        assert_eq!(exported.bundle.bots[1].id, "down");
        assert_eq!(
            exported.bundle.bots[0].config.execution.env["API_TOKEN"],
            "${API_TOKEN}"
        );
        assert_eq!(
            exported.bundle.bots[0].config.execution.env["OP_SECRET"],
            "op://vault/item/pw"
        );
        assert_eq!(
            exported.bundle.bots[0].config.execution.env["ENV_REF"],
            "${HOST_KEY}"
        );
        assert_eq!(
            exported.bundle.bots[0].config.execution.env["APP_MODE"],
            "prod"
        );
        assert!(exported.bundle.bots[1]
            .config
            .agent_runtime
            .as_ref()
            .unwrap()
            .command
            .is_empty());

        // Import into a fresh DB
        let db_dst = Database::open(dir.path().join("dst.db"))?;
        let res = import_bots(&db_dst, &exported.bundle, false)?;
        assert_eq!(res.imported_bot_ids, vec!["up", "down"]);
        assert!(!res.warnings.is_empty(), "missing slack_ops should warn");

        // Second import without overwrite remaps IDs and preserves chain link
        let res2 = import_bots(&db_dst, &exported.bundle, false)?;
        assert_eq!(res2.imported_bot_ids, vec!["up_imported", "down_imported"]);
        let remapped_down = db_dst.get_bot("down_imported")?.unwrap();
        assert_eq!(
            remapped_down
                .config
                .chain_trigger
                .as_ref()
                .unwrap()
                .upstream_bot_id,
            "up_imported"
        );
        Ok(())
    }
}
