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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedule_id_remaps: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewBotItem {
    pub id: String,
    pub original_id: String,
    pub name: String,
    pub bot_type: String,
    pub adapters: Vec<String>,
    pub upstream_bot_id: Option<String>,
    pub will_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewScheduleItem {
    pub id: String,
    pub name: String,
    pub recurrence: String,
    pub hour: u32,
    pub minute: u32,
    pub weekdays: Vec<u8>,
    pub bot_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportPreview {
    pub bots: Vec<PreviewBotItem>,
    pub schedules: Vec<PreviewScheduleItem>,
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
    if trimmed.starts_with("op://") && trimmed.len() > 5 && !trimmed.chars().any(char::is_whitespace) {
        return true;
    }
    // Strict single `${ENV_VAR}` placeholder (INV-PORT-03: rejects `${A}literal-secret${B}`).
    if let Some(inner) = trimmed.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        return !inner.is_empty()
            && inner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    false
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

struct PreparedBot {
    target_id: String,
    original_id: String,
    name: String,
    desc: String,
    bot_type: String,
    enabled: bool,
    config: BotConfig,
    spec: BotSpec,
    will_update: bool,
}

struct PreparedSchedule<'a> {
    target_id: String,
    sch: &'a ExportedSchedule,
    mapped_bots: Vec<String>,
}

struct PreparedImport<'a> {
    bots: Vec<PreparedBot>,
    schedules: Vec<PreparedSchedule<'a>>,
    id_remaps: Vec<(String, String)>,
    schedule_id_remaps: Vec<(String, String)>,
    warnings: Vec<String>,
    now_iso: String,
}

#[allow(clippy::too_many_arguments)]
fn prepare_import<'a>(
    db: &Database,
    bundle: &'a BotExportBundle,
    overwrite_all: bool,
    allowed_overwrite_bots: &HashSet<String>,
    allowed_overwrite_schedules: &HashSet<String>,
    prior_bot_remaps: &HashMap<String, String>,
    prior_schedule_remaps: &HashMap<String, String>,
) -> Result<PreparedImport<'a>> {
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
    let mut id_remaps: Vec<(String, String)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut will_update_map: HashMap<String, bool> = HashMap::new();

    for bot in &ordered {
        let orig = bot.id.trim();
        crate::config::validate_safe_path_segment("Bot ID", orig)?;
        let (target_id, will_update) = if let Some(prev_target) =
            prior_bot_remaps.get(orig).filter(|t| allowed_overwrite_bots.contains(*t))
        {
            (prev_target.clone(), existing_bot_ids.contains(prev_target))
        } else if (overwrite_all || allowed_overwrite_bots.contains(orig))
            && existing_bot_ids.contains(orig)
        {
            (orig.to_string(), true)
        } else if existing_bot_ids.contains(orig) {
            let remapped = unique_id(orig, &existing_bot_ids);
            id_remaps.push((orig.to_string(), remapped.clone()));
            (remapped, false)
        } else {
            (orig.to_string(), false)
        };
        existing_bot_ids.insert(target_id.clone());
        id_map.insert(orig.to_string(), target_id.clone());
        will_update_map.insert(target_id, will_update);
    }

    // Prepare and pre-validate all bots and schedules before mutating SQLite.
    let mut prepared_bots = Vec::with_capacity(ordered.len());
    for bot in ordered {
        let orig_id = bot.id.trim().to_string();
        let target_id = id_map
            .get(&orig_id)
            .cloned()
            .unwrap_or_else(|| orig_id.clone());
        let will_update = will_update_map.get(&target_id).copied().unwrap_or(false);
        let mut config = bot.config;
        let cwd = config.execution.cwd.trim().to_string();
        if !cwd.is_empty() && !std::path::Path::new(&cwd).is_dir() {
            config.execution.cwd.clear();
            warnings.push(format!(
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
        prepared_bots.push(PreparedBot {
            target_id,
            original_id: orig_id,
            name: bot.name,
            desc: bot.description,
            bot_type: bot.bot_type,
            enabled: bot.enabled,
            config,
            spec: bot.spec,
            will_update,
        });
    }

    for pb in &prepared_bots {
        if let Some(trigger) = pb.config.chain_trigger.as_ref() {
            crate::chain::validate_chain_trigger_in_map(
                &simulated_triggers,
                &pb.target_id,
                trigger,
            )?;
        }

        // Check whether referenced delivery target IDs exist on this device.
        for route in &pb.spec.routes {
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
                    warnings.push(format!(
                        "Bot「{}」引用的投递目标 '{}' 在本机尚未配置，请在设置中补配或重新绑定",
                        pb.name, ch
                    ));
                }
            }
        }
    }

    let mut existing_sch_ids: HashSet<String> =
        db.list_schedules()?.into_iter().map(|s| s.id).collect();
    let mut prepared_schedules = Vec::new();
    let mut schedule_id_remaps: Vec<(String, String)> = Vec::new();
    for sch in &bundle.schedules {
        let orig_sch = sch.id.trim();
        let mapped_bots: Vec<String> = sch
            .bot_ids
            .iter()
            .map(|id| id_map.get(id.trim()).cloned().unwrap_or_else(|| id.clone()))
            .collect();
        if mapped_bots.is_empty() {
            continue;
        }
        crate::recurrence::validate(&sch.recurrence, sch.hour, sch.minute, &now_iso)?;
        let target_sch_id = if let Some(prev_target) = prior_schedule_remaps
            .get(orig_sch)
            .filter(|t| allowed_overwrite_schedules.contains(*t))
        {
            prev_target.clone()
        } else if (overwrite_all || allowed_overwrite_schedules.contains(orig_sch))
            && existing_sch_ids.contains(orig_sch)
        {
            orig_sch.to_string()
        } else if existing_sch_ids.contains(orig_sch) {
            let remapped = unique_id(orig_sch, &existing_sch_ids);
            schedule_id_remaps.push((orig_sch.to_string(), remapped.clone()));
            remapped
        } else {
            orig_sch.to_string()
        };
        existing_sch_ids.insert(target_sch_id.clone());
        prepared_schedules.push(PreparedSchedule {
            target_id: target_sch_id,
            sch,
            mapped_bots,
        });
    }

    Ok(PreparedImport {
        bots: prepared_bots,
        schedules: prepared_schedules,
        id_remaps,
        schedule_id_remaps,
        warnings,
        now_iso,
    })
}

/// Read-only pre-validation and summary preview for a `faro-bots-v1` bundle.
/// Shares the exact validation pipeline as `import_bots_scoped` without mutating SQLite.
pub fn preview_import_bots(
    db: &Database,
    bundle: &BotExportBundle,
    allowed_overwrite_bots: &HashSet<String>,
    allowed_overwrite_schedules: &HashSet<String>,
    prior_bot_remaps: &HashMap<String, String>,
    prior_schedule_remaps: &HashMap<String, String>,
) -> Result<ImportPreview> {
    let prepared = prepare_import(
        db,
        bundle,
        false,
        allowed_overwrite_bots,
        allowed_overwrite_schedules,
        prior_bot_remaps,
        prior_schedule_remaps,
    )?;
    let bots = prepared
        .bots
        .into_iter()
        .map(|pb| {
            let upstream_bot_id = pb
                .config
                .chain_trigger
                .as_ref()
                .filter(|t| t.enabled)
                .map(|t| t.upstream_bot_id.trim().to_string())
                .filter(|s| !s.is_empty());
            let mut adapters = Vec::new();
            for s in &pb.spec.sources {
                if !s.adapter.trim().is_empty() && !adapters.contains(&s.adapter) {
                    adapters.push(s.adapter.clone());
                }
            }
            PreviewBotItem {
                id: pb.target_id,
                original_id: pb.original_id,
                name: pb.name,
                bot_type: pb.bot_type,
                adapters,
                upstream_bot_id,
                will_update: pb.will_update,
            }
        })
        .collect();
    let schedules = prepared
        .schedules
        .into_iter()
        .map(|ps| PreviewScheduleItem {
            id: ps.target_id,
            name: ps.sch.name.clone(),
            recurrence: ps.sch.recurrence.clone(),
            hour: ps.sch.hour,
            minute: ps.sch.minute,
            weekdays: ps.sch.weekdays.clone(),
            bot_ids: ps.mapped_bots,
        })
        .collect();
    Ok(ImportPreview {
        bots,
        schedules,
        id_remaps: prepared.id_remaps,
        warnings: prepared.warnings,
    })
}

/// Import a `faro-bots-v1` bundle, allowing overwrite only for explicitly permitted
/// Bot/Schedule IDs (used by the AI Bot Builder session to update its own created Bots
/// in place without clobbering unrelated pre-existing Bots).
#[allow(clippy::too_many_arguments)]
pub fn import_bots_scoped(
    db: &Database,
    bundle: &BotExportBundle,
    overwrite_all: bool,
    allowed_overwrite_bots: &HashSet<String>,
    allowed_overwrite_schedules: &HashSet<String>,
    prior_bot_remaps: &HashMap<String, String>,
    prior_schedule_remaps: &HashMap<String, String>,
) -> Result<ImportOutcome> {
    let prepared = prepare_import(
        db,
        bundle,
        overwrite_all,
        allowed_overwrite_bots,
        allowed_overwrite_schedules,
        prior_bot_remaps,
        prior_schedule_remaps,
    )?;

    let mut outcome = ImportOutcome {
        id_remaps: prepared.id_remaps,
        schedule_id_remaps: prepared.schedule_id_remaps,
        warnings: prepared.warnings,
        ..ImportOutcome::default()
    };

    for pb in prepared.bots {
        db.upsert_bot_with_spec(
            &pb.target_id,
            pb.name.trim(),
            pb.desc.trim(),
            pb.bot_type.trim(),
            pb.enabled,
            &pb.config,
            Some(&pb.spec),
            &prepared.now_iso,
        )?;
        outcome.imported_bot_ids.push(pb.target_id);
    }

    for ps in prepared.schedules {
        db.upsert_recurring_schedule(
            &ps.target_id,
            ps.sch.name.trim(),
            ps.sch.enabled,
            ps.sch.hour,
            ps.sch.minute,
            &ps.sch.weekdays,
            &ps.mapped_bots,
            &prepared.now_iso,
            &ps.sch.recurrence,
        )?;
        outcome.imported_schedule_ids.push(ps.target_id);
    }

    Ok(outcome)
}

/// Import a `faro-bots-v1` bundle into the database, validating chains and reporting
/// any missing delivery targets or remapped IDs.
pub fn import_bots(
    db: &Database,
    bundle: &BotExportBundle,
    overwrite: bool,
) -> Result<ImportOutcome> {
    let empty_set = HashSet::new();
    let empty_map = HashMap::new();
    import_bots_scoped(
        db,
        bundle,
        overwrite,
        &empty_set,
        &empty_set,
        &empty_map,
        &empty_map,
    )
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

    #[test]
    fn preview_rejects_cycles_and_invalid_cron_and_scoped_import_updates_in_place() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path().join("faro.db"))?;
        let now = "2026-12-25T14:00:00+08:00";

        // Pre-existing unrelated Bot that shares the ID "alpha"
        db.upsert_bot_with_spec(
            "alpha",
            "原有 Bot",
            "不要被覆盖",
            "cli_task",
            true,
            &BotConfig::default(),
            Some(&BotSpec::default()),
            now,
        )?;
        db.upsert_recurring_schedule(
            "sch_alpha",
            "原有计划",
            true,
            8,
            0,
            &[1, 2, 3, 4, 5],
            &["alpha".into()],
            now,
            "",
        )?;

        let empty_set = HashSet::new();
        let empty_map = HashMap::new();

        // Cycle rejected
        let cycle = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(),
            exported_at: now.into(),
            bots: vec![
                ExportedBot {
                    id: "c1".into(),
                    name: "C1".into(),
                    description: "".into(),
                    bot_type: "cli_task".into(),
                    enabled: true,
                    config: BotConfig {
                        chain_trigger: Some(ChainTrigger {
                            enabled: true,
                            upstream_bot_id: "c2".into(),
                            when: "on_success".into(),
                        }),
                        ..BotConfig::default()
                    },
                    spec: BotSpec::default(),
                },
                ExportedBot {
                    id: "c2".into(),
                    name: "C2".into(),
                    description: "".into(),
                    bot_type: "cli_task".into(),
                    enabled: true,
                    config: BotConfig {
                        chain_trigger: Some(ChainTrigger {
                            enabled: true,
                            upstream_bot_id: "c1".into(),
                            when: "on_success".into(),
                        }),
                        ..BotConfig::default()
                    },
                    spec: BotSpec::default(),
                },
            ],
            schedules: vec![],
        };
        assert!(preview_import_bots(&db, &cycle, &empty_set, &empty_set, &empty_map, &empty_map).is_err());

        // Invalid cron rejected
        let bad_cron = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(),
            exported_at: now.into(),
            bots: vec![ExportedBot {
                id: "cron_bot".into(),
                name: "Cron".into(),
                description: "".into(),
                bot_type: "cli_task".into(),
                enabled: true,
                config: BotConfig::default(),
                spec: BotSpec::default(),
            }],
            schedules: vec![ExportedSchedule {
                id: "s1".into(),
                name: "坏 Cron".into(),
                enabled: true,
                hour: 9,
                minute: 0,
                weekdays: vec![1],
                recurrence: "cron:99 * * * *".into(),
                bot_ids: vec!["cron_bot".into()],
            }],
        };
        assert!(preview_import_bots(&db, &bad_cron, &empty_set, &empty_set, &empty_map, &empty_map).is_err());

        // First scoped import remaps colliding "alpha" -> "alpha_imported"
        let mut bundle = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(),
            exported_at: now.into(),
            bots: vec![ExportedBot {
                id: "alpha".into(),
                name: "AI 新建 v1".into(),
                description: "".into(),
                bot_type: "cli_task".into(),
                enabled: true,
                config: BotConfig::default(),
                spec: BotSpec::default(),
            }],
            schedules: vec![ExportedSchedule {
                id: "sch_alpha".into(),
                name: "AI 计划 v1".into(),
                enabled: true,
                hour: 9,
                minute: 0,
                weekdays: vec![1, 2, 3, 4, 5, 6, 7],
                recurrence: "interval:15".into(),
                bot_ids: vec!["alpha".into()],
            }],
        };
        let first = import_bots_scoped(&db, &bundle, false, &empty_set, &empty_set, &empty_map, &empty_map)?;
        assert_eq!(first.imported_bot_ids, vec!["alpha_imported"]);
        assert_eq!(first.imported_schedule_ids, vec!["sch_alpha_imported"]);
        assert_eq!(db.get_bot("alpha")?.unwrap().name, "原有 Bot");

        // Second scoped import updates "alpha_imported" in place without creating "alpha_imported_2"
        // and still preserves unrelated "alpha"
        bundle.bots[0].name = "AI 新建 v2".into();
        bundle.schedules[0].name = "AI 计划 v2".into();
        let allowed_bots: HashSet<String> = first.imported_bot_ids.into_iter().collect();
        let allowed_schs: HashSet<String> = first.imported_schedule_ids.into_iter().collect();
        let bot_remaps: HashMap<String, String> = first.id_remaps.into_iter().collect();
        let sch_remaps: HashMap<String, String> = first.schedule_id_remaps.into_iter().collect();

        let preview = preview_import_bots(&db, &bundle, &allowed_bots, &allowed_schs, &bot_remaps, &sch_remaps)?;
        assert_eq!(preview.bots[0].id, "alpha_imported");
        assert!(preview.bots[0].will_update);
        assert_eq!(preview.schedules[0].id, "sch_alpha_imported");

        let second = import_bots_scoped(&db, &bundle, false, &allowed_bots, &allowed_schs, &bot_remaps, &sch_remaps)?;
        assert_eq!(second.imported_bot_ids, vec!["alpha_imported"]);
        assert_eq!(second.imported_schedule_ids, vec!["sch_alpha_imported"]);
        assert_eq!(db.list_bots()?.len(), 2);
        assert_eq!(db.get_bot("alpha")?.unwrap().name, "原有 Bot");
        assert_eq!(db.get_bot("alpha_imported")?.unwrap().name, "AI 新建 v2");
        assert_eq!(db.get_schedule("sch_alpha")?.unwrap().name, "原有计划");
        assert_eq!(db.get_schedule("sch_alpha_imported")?.unwrap().name, "AI 计划 v2");
        Ok(())
    }
}
