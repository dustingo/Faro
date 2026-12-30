//! Portable Bot & chain configuration export/import (`faro-bots-v1`).
//! Exports redact literal secrets to `${KEY}` and strip machine-local CLI paths.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use crate::config::{format_local_sec, local_now, validate_safe_path_segment};
use crate::db::Database;
use crate::models::{BotConfig, BotRecord, BotSpec, ChainTrigger};

pub const EXPORT_SCHEMA_V1: &str = "faro-bots-v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedBot {
    pub id: String, pub name: String,
    #[serde(default)] pub description: String,
    pub bot_type: String,
    #[serde(default = "default_true")] pub enabled: bool,
    #[serde(default)] pub config: BotConfig,
    #[serde(default)] pub spec: BotSpec,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExportedSchedule {
    pub id: String, pub name: String,
    #[serde(default = "default_true")] pub enabled: bool,
    pub hour: u32, pub minute: u32,
    #[serde(default = "default_weekdays")] pub weekdays: Vec<u8>,
    #[serde(default)] pub recurrence: String,
    #[serde(default)] pub bot_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub active_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub active_end: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")] pub missed_policy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub ends_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotExportBundle {
    pub schema: String, pub exported_at: String, pub bots: Vec<ExportedBot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub schedules: Vec<ExportedSchedule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOutcome {
    pub bundle: BotExportBundle,
    pub sanitized_env_keys: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportOutcome {
    pub imported_bot_ids: Vec<String>, pub imported_schedule_ids: Vec<String>,
    pub id_remaps: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub schedule_id_remaps: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewBotItem {
    pub id: String, pub original_id: String, pub name: String, pub bot_type: String,
    pub adapters: Vec<String>, pub upstream_bot_id: Option<String>, pub will_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewScheduleItem {
    pub id: String, pub name: String, pub recurrence: String, pub hour: u32,
    pub minute: u32, pub weekdays: Vec<u8>, pub bot_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportPreview {
    pub bots: Vec<PreviewBotItem>, pub schedules: Vec<PreviewScheduleItem>,
    pub id_remaps: Vec<(String, String)>, pub warnings: Vec<String>,
}

fn default_true() -> bool { true }
fn default_weekdays() -> Vec<u8> { vec![1, 2, 3, 4, 5, 6, 7] }

fn is_dynamic_secret_ref(val: &str) -> bool {
    let t = val.trim();
    if t.starts_with("op://") && t.len() > 5 && !t.chars().any(char::is_whitespace) { return true; }
    // INV-PORT-03: strict single `${ENV_VAR}` placeholder (rejects `${A}secret${B}`).
    t.strip_prefix("${").and_then(|s| s.strip_suffix('}'))
        .is_some_and(|inner| !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

fn sanitize_env_map(bot_id: &str, env: &mut BTreeMap<String, String>, out: &mut Vec<(String, String)>) {
    for (k, v) in env.iter_mut() {
        if v.trim().is_empty() || is_dynamic_secret_ref(v) { continue; }
        if crate::privacy::sensitive(k) || crate::privacy::text(v) != *v {
            *v = format!("${{{}}}", k.trim());
            out.push((bot_id.to_string(), k.clone()));
        }
    }
}

fn restore_sanitized_env(new_env: &mut BTreeMap<String, String>, old_env: &BTreeMap<String, String>) {
    for (k, v) in new_env.iter_mut() {
        if v.trim() == format!("${{{}}}", k.trim()) {
            if let Some(prev) = old_env.get(k) {
                if !prev.trim().is_empty() && !is_dynamic_secret_ref(prev) {
                    *v = prev.clone();
                }
            }
        }
    }
}

fn expand_chain_ids(all_bots: &[BotRecord], seeds: &[String]) -> HashSet<String> {
    let (mut children, mut parent): (HashMap<&str, Vec<&str>>, HashMap<&str, &str>) = (HashMap::new(), HashMap::new());
    for b in all_bots {
        if let Some(up) = b.config.chain_trigger.as_ref().filter(|t| t.enabled).map(|t| t.upstream_bot_id.trim()).filter(|s| !s.is_empty()) {
            children.entry(up).or_default().push(b.id.as_str());
            parent.insert(b.id.as_str(), up);
        }
    }
    let mut selected = HashSet::new();
    let mut queue = VecDeque::new();
    for id in seeds { if selected.insert(id.clone()) { queue.push_back(id.clone()); } }
    while let Some(cur) = queue.pop_front() {
        if let Some(&up) = parent.get(cur.as_str()) { if selected.insert(up.into()) { queue.push_back(up.into()); } }
        if let Some(ds) = children.get(cur.as_str()) {
            for &d in ds { if selected.insert(d.into()) { queue.push_back(d.into()); } }
        }
    }
    selected
}

fn topo_sort_exported(bots: Vec<ExportedBot>) -> Result<Vec<ExportedBot>> {
    // INV-PORT-02: reject duplicate Bot IDs inside the same bundle up front.
    let mut by_id = HashMap::with_capacity(bots.len());
    for (i, b) in bots.iter().enumerate() {
        let id = b.id.trim().to_string();
        if by_id.insert(id.clone(), i).is_some() { bail!("导入包中存在重复 Bot ID '{id}'"); }
    }
    let (mut indegree, mut adj) = (vec![0usize; bots.len()], vec![Vec::new(); bots.len()]);
    for (idx, bot) in bots.iter().enumerate() {
        if let Some(up) = bot.config.chain_trigger.as_ref().filter(|t| t.enabled).map(|t| t.upstream_bot_id.trim()).filter(|s| !s.is_empty()) {
            if let Some(&up_idx) = by_id.get(up) {
                if up_idx == idx { bail!("导入包中 Bot '{}' 将自身设为上游触发源", bot.id); }
                adj[up_idx].push(idx);
                indegree[idx] += 1;
            }
        }
    }
    let mut queue: VecDeque<usize> = indegree.iter().enumerate().filter_map(|(i, &d)| (d == 0).then_some(i)).collect();
    let mut order = Vec::with_capacity(bots.len());
    while let Some(u) = queue.pop_front() {
        order.push(u);
        for &v in &adj[u] { indegree[v] -= 1; if indegree[v] == 0 { queue.push_back(v); } }
    }
    if order.len() != bots.len() { bail!("导入包中存在联动环路，已拒绝导入"); }
    let mut slots: Vec<Option<ExportedBot>> = bots.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| slots[i].take()).collect())
}

pub fn export_bots(db: &Database, bot_ids: &[String], include_chain: bool, include_schedules: bool) -> Result<ExportOutcome> {
    export_bots_inner(db, bot_ids, include_chain, include_schedules, false)
}

/// Export Bot configuration for local inspection/editing: keeps machine-local paths while sanitizing secrets.
pub fn export_bots_local(db: &Database, bot_ids: &[String], include_schedules: bool) -> Result<ExportOutcome> {
    export_bots_inner(db, bot_ids, false, include_schedules, true)
}

fn export_bots_inner(
    db: &Database, bot_ids: &[String], include_chain: bool, include_schedules: bool, preserve_local_paths: bool,
) -> Result<ExportOutcome> {
    let all_bots = db.list_bots()?;
    let selected: HashSet<String> = if bot_ids.is_empty() {
        all_bots.iter().map(|b| b.id.clone()).collect()
    } else {
        for id in bot_ids { if !all_bots.iter().any(|b| b.id == *id) { bail!("Bot '{id}' 不存在"); } }
        if include_chain { expand_chain_ids(&all_bots, bot_ids) } else { bot_ids.iter().cloned().collect() }
    };
    let mut sanitized_env_keys = Vec::new();
    let mut exported = Vec::new();
    for bot in all_bots.into_iter().filter(|b| selected.contains(&b.id)) {
        let mut config = bot.config.clone();
        if !preserve_local_paths {
            config.execution.cwd.clear();
            config.execution.output_dir.clear();
        }
        sanitize_env_map(&bot.id, &mut config.execution.env, &mut sanitized_env_keys);
        if let Some(rt) = config.agent_runtime.as_mut() {
            if !preserve_local_paths { rt.command.clear(); }
            sanitize_env_map(&bot.id, &mut rt.env, &mut sanitized_env_keys);
        }
        for rt in &mut config.fallback_runtimes {
            if !preserve_local_paths { rt.command.clear(); }
            sanitize_env_map(&bot.id, &mut rt.env, &mut sanitized_env_keys);
        }
        let spec = bot.effective_spec();
        exported.push(ExportedBot { id: bot.id, name: bot.name, description: bot.description, bot_type: bot.bot_type, enabled: bot.enabled, config, spec });
    }
    let bots = topo_sort_exported(exported)?;
    let schedules = if include_schedules {
        db.list_schedules()?.into_iter().filter_map(|s| {
            let matched: Vec<_> = s.bot_ids.into_iter().filter(|id| selected.contains(id)).collect();
            (!matched.is_empty()).then_some(ExportedSchedule {
                id: s.id, name: s.name, enabled: s.enabled, hour: s.hour, minute: s.minute,
                weekdays: s.weekdays, recurrence: s.recurrence, bot_ids: matched,
                active_start: s.active_start, active_end: s.active_end,
                missed_policy: s.missed_policy, ends_at: s.ends_at,
            })
        }).collect()
    } else { Vec::new() };
    Ok(ExportOutcome {
        bundle: BotExportBundle { schema: EXPORT_SCHEMA_V1.into(), exported_at: format_local_sec(local_now()), bots, schedules },
        sanitized_env_keys,
    })
}

fn unique_id(base: &str, existing: &HashSet<String>) -> String {
    let first = format!("{base}_imported");
    if !existing.contains(&first) { return first; }
    (2..=9999).map(|n| format!("{base}_imported_{n}")).find(|c| !existing.contains(c))
        .unwrap_or_else(|| format!("{base}_imported_{}", local_now().timestamp()))
}

fn resolve_target_id(
    orig: &str, existing: &mut HashSet<String>, overwrite_all: bool,
    allowed: &HashSet<String>, prior: &HashMap<String, String>, remaps: &mut Vec<(String, String)>,
) -> (String, bool) {
    let (target, will_update) = if let Some(prev) = prior.get(orig).filter(|t| allowed.contains(*t)) {
        (prev.clone(), existing.contains(prev))
    } else if (overwrite_all || allowed.contains(orig)) && existing.contains(orig) {
        (orig.to_string(), true)
    } else if existing.contains(orig) {
        let r = unique_id(orig, existing);
        remaps.push((orig.to_string(), r.clone()));
        (r, false)
    } else {
        (orig.to_string(), false)
    };
    existing.insert(target.clone());
    (target, will_update)
}

struct PreparedBot {
    target_id: String, original_id: String, name: String, desc: String,
    bot_type: String, enabled: bool, config: BotConfig, spec: BotSpec, will_update: bool,
}

struct PreparedImport<'a> {
    bots: Vec<PreparedBot>,
    schedules: Vec<(String, &'a ExportedSchedule, Vec<String>)>,
    id_remaps: Vec<(String, String)>, schedule_id_remaps: Vec<(String, String)>,
    warnings: Vec<String>, now_iso: String,
}

#[allow(clippy::too_many_arguments)]
fn prepare_import<'a>(
    db: &Database, bundle: &'a BotExportBundle, overwrite_all: bool,
    allowed_bots: &HashSet<String>, allowed_schs: &HashSet<String>,
    prior_bots: &HashMap<String, String>, prior_schs: &HashMap<String, String>,
) -> Result<PreparedImport<'a>> {
    if bundle.schema.trim() != EXPORT_SCHEMA_V1 {
        bail!("不支持的导出格式 '{}'（期望 '{}'）", bundle.schema, EXPORT_SCHEMA_V1);
    }
    if bundle.bots.is_empty() { bail!("导入包中不包含任何 Bot"); }
    let ordered = topo_sort_exported(bundle.bots.clone())?;
    let existing_bots = db.list_bots()?;
    let mut existing_bot_ids: HashSet<_> = existing_bots.iter().map(|b| b.id.clone()).collect();
    let existing_by_id: HashMap<String, BotRecord> = existing_bots.into_iter().map(|b| (b.id.clone(), b)).collect();
    let mut sim_triggers: HashMap<String, Option<ChainTrigger>> = existing_by_id.iter().map(|(id, b)| (id.clone(), b.config.chain_trigger.clone())).collect();
    let existing_targets = db.get_settings()?.delivery_targets;
    let now_iso = format_local_sec(local_now());

    let (mut id_map, mut id_remaps, mut warnings, mut will_update_map) = (HashMap::new(), Vec::new(), Vec::new(), HashMap::new());
    for bot in &ordered {
        let orig = bot.id.trim();
        validate_safe_path_segment("Bot ID", orig)?;
        let (target_id, will_update) = resolve_target_id(orig, &mut existing_bot_ids, overwrite_all, allowed_bots, prior_bots, &mut id_remaps);
        id_map.insert(orig.to_string(), target_id.clone());
        will_update_map.insert(target_id, will_update);
    }

    let mut prepared_bots = Vec::with_capacity(ordered.len());
    for bot in ordered {
        let orig_id = bot.id.trim().to_string();
        let target_id = id_map.get(&orig_id).cloned().unwrap_or_else(|| orig_id.clone());
        let will_update = will_update_map.get(&target_id).copied().unwrap_or(false);
        let mut config = bot.config;
        if will_update {
            if let Some(old) = existing_by_id.get(&target_id) {
                restore_sanitized_env(&mut config.execution.env, &old.config.execution.env);
                if let (Some(new_rt), Some(old_rt)) = (config.agent_runtime.as_mut(), old.config.agent_runtime.as_ref()) {
                    restore_sanitized_env(&mut new_rt.env, &old_rt.env);
                }
                for new_fb in &mut config.fallback_runtimes {
                    if let Some(old_fb) = old.config.fallback_runtimes.iter().find(|o| o.cli_id == new_fb.cli_id && o.model == new_fb.model) {
                        restore_sanitized_env(&mut new_fb.env, &old_fb.env);
                    }
                }
            }
        }
        let cwd = config.execution.cwd.trim().to_string();
        if !cwd.is_empty() && !std::path::Path::new(&cwd).is_dir() {
            config.execution.cwd.clear();
            warnings.push(format!("Bot「{}」的工作目录 '{}' 在本机不存在，已自动清空", bot.name, cwd));
        }
        config.execution.validate()?;
        if let Some(t) = config.chain_trigger.as_mut().filter(|t| t.enabled) {
            if let Some(mapped) = id_map.get(t.upstream_bot_id.trim()) { t.upstream_bot_id = mapped.clone(); }
        }
        sim_triggers.insert(target_id.clone(), config.chain_trigger.clone());
        prepared_bots.push(PreparedBot { target_id, original_id: orig_id, name: bot.name, desc: bot.description, bot_type: bot.bot_type, enabled: bot.enabled, config, spec: bot.spec, will_update });
    }

    for pb in &prepared_bots {
        if let Some(t) = pb.config.chain_trigger.as_ref() {
            crate::chain::validate_chain_trigger_in_map(&sim_triggers, &pb.target_id, t)?;
        }
        for ch in pb.spec.routes.iter().flat_map(|r| &r.channels) {
            let norm = crate::notifiers::normalize_channel_id(ch);
            if norm.is_empty() || norm == "file" { continue; }
            if !existing_targets.iter().any(|t| t.id.trim().eq_ignore_ascii_case(&norm) || t.channel.trim().eq_ignore_ascii_case(&norm)) {
                warnings.push(format!("Bot「{}」引用的投递目标 '{}' 在本机尚未配置，请在设置中补配或重新绑定", pb.name, ch));
            }
        }
    }

    let mut existing_sch_ids: HashSet<_> = db.list_schedules()?.into_iter().map(|s| s.id).collect();
    let (mut prepared_schedules, mut schedule_id_remaps, mut seen_sch) = (Vec::new(), Vec::new(), HashSet::new());
    for sch in &bundle.schedules {
        let orig = sch.id.trim();
        validate_safe_path_segment("定时任务 ID", orig)?; // INV-PORT-02
        if !seen_sch.insert(orig.to_string()) { bail!("导入包中存在重复定时任务 ID '{orig}'"); }
        let mapped_bots: Vec<_> = sch.bot_ids.iter().map(|id| id_map.get(id.trim()).cloned().unwrap_or_else(|| id.clone())).collect();
        if mapped_bots.is_empty() { continue; }
        let policy = crate::models::SchedulePolicy {
            active_start: sch.active_start.clone(), active_end: sch.active_end.clone(),
            missed_policy: sch.missed_policy.clone(), ends_at: sch.ends_at.clone(),
        };
        crate::recurrence::validate_policy(&sch.recurrence, sch.hour, sch.minute, &now_iso, &policy)?;
        let (target_sch_id, _) = resolve_target_id(orig, &mut existing_sch_ids, overwrite_all, allowed_schs, prior_schs, &mut schedule_id_remaps);
        prepared_schedules.push((target_sch_id, sch, mapped_bots));
    }
    Ok(PreparedImport { bots: prepared_bots, schedules: prepared_schedules, id_remaps, schedule_id_remaps, warnings, now_iso })
}

pub fn preview_import_bots(
    db: &Database, bundle: &BotExportBundle, allowed_bots: &HashSet<String>, allowed_schs: &HashSet<String>,
    prior_bots: &HashMap<String, String>, prior_schs: &HashMap<String, String>,
) -> Result<ImportPreview> {
    let p = prepare_import(db, bundle, false, allowed_bots, allowed_schs, prior_bots, prior_schs)?;
    let bots = p.bots.into_iter().map(|pb| {
        let upstream_bot_id = pb.config.chain_trigger.as_ref().filter(|t| t.enabled).map(|t| t.upstream_bot_id.trim().to_string()).filter(|s| !s.is_empty());
        let mut adapters = Vec::new();
        for s in &pb.spec.sources {
            if !s.adapter.trim().is_empty() && !adapters.contains(&s.adapter) { adapters.push(s.adapter.clone()); }
        }
        PreviewBotItem { id: pb.target_id, original_id: pb.original_id, name: pb.name, bot_type: pb.bot_type, adapters, upstream_bot_id, will_update: pb.will_update }
    }).collect();
    let schedules = p.schedules.into_iter().map(|(id, s, bot_ids)| PreviewScheduleItem {
        id, name: s.name.clone(), recurrence: s.recurrence.clone(), hour: s.hour, minute: s.minute, weekdays: s.weekdays.clone(), bot_ids,
    }).collect();
    Ok(ImportPreview { bots, schedules, id_remaps: p.id_remaps, warnings: p.warnings })
}

#[allow(clippy::too_many_arguments)]
pub fn import_bots_scoped(
    db: &Database, bundle: &BotExportBundle, overwrite_all: bool,
    allowed_bots: &HashSet<String>, allowed_schs: &HashSet<String>,
    prior_bots: &HashMap<String, String>, prior_schs: &HashMap<String, String>,
) -> Result<ImportOutcome> {
    let p = prepare_import(db, bundle, overwrite_all, allowed_bots, allowed_schs, prior_bots, prior_schs)?;
    let mut outcome = ImportOutcome { id_remaps: p.id_remaps, schedule_id_remaps: p.schedule_id_remaps, warnings: p.warnings, ..Default::default() };
    // INV-PORT-01: commit all bots and schedules atomically in a single SQLite transaction.
    db.with_transaction(|conn| {
        for pb in &p.bots {
            Database::upsert_bot_with_spec_on(conn, &pb.target_id, pb.name.trim(), pb.desc.trim(), pb.bot_type.trim(), pb.enabled, &pb.config, Some(&pb.spec), &p.now_iso)?;
            outcome.imported_bot_ids.push(pb.target_id.clone());
        }
        for (target_id, sch, mapped_bots) in &p.schedules {
            let policy = crate::models::SchedulePolicy {
                active_start: sch.active_start.clone(), active_end: sch.active_end.clone(),
                missed_policy: sch.missed_policy.clone(), ends_at: sch.ends_at.clone(),
            };
            Database::upsert_recurring_schedule_with_policy_on(conn, target_id, sch.name.trim(), sch.enabled, sch.hour, sch.minute, &sch.weekdays, mapped_bots, &p.now_iso, &sch.recurrence, &policy)?;
            outcome.imported_schedule_ids.push(target_id.clone());
        }
        Ok(())
    })?;
    Ok(outcome)
}

pub fn import_bots(db: &Database, bundle: &BotExportBundle, overwrite: bool) -> Result<ImportOutcome> {
    let (es, em) = (HashSet::new(), HashMap::new());
    import_bots_scoped(db, bundle, overwrite, &es, &es, &em, &em)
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
        up_cfg.execution.env.insert("API_TOKEN".into(), "plain-secret-value".into());
        up_cfg.execution.env.insert("OP_SECRET".into(), "op://vault/item/pw".into());
        up_cfg.execution.env.insert("ENV_REF".into(), "${HOST_KEY}".into());
        up_cfg.execution.env.insert("APP_MODE".into(), "prod".into());
        let up_spec = BotSpec {
            sources: vec![SourceSpec { id: "cli".into(), adapter: "cli".into(), params: serde_json::json!({"script_command": "/bin/echo", "script_args": ["hi"]}), ..SourceSpec::default() }],
            routes: vec![RouteSpec::default()], ..BotSpec::default()
        };
        db_src.upsert_bot_with_spec("up", "上游脚本", "", "cli_task", true, &up_cfg, Some(&up_spec), "2026-12-23T10:00:00+08:00")?;

        let down_cfg = BotConfig {
            chain_trigger: Some(ChainTrigger { enabled: true, upstream_bot_id: "up".into(), when: "on_attention".into(), ..Default::default() }),
            agent_runtime: Some(crate::config::ResolvedAgentRuntime { cli_id: "claude".into(), command: "/opt/homebrew/bin/claude".into(), model: "claude-sonnet-4-5".into(), env: BTreeMap::new() }),
            ..BotConfig::default()
        };
        let down_spec = BotSpec {
            sources: vec![SourceSpec { id: "agent".into(), adapter: "agent".into(), params: serde_json::json!({"instruction": "分析上游异常"}), ..SourceSpec::default() }],
            routes: vec![RouteSpec { channels: vec!["slack_ops".into()], ..RouteSpec::default() }], ..BotSpec::default()
        };
        db_src.upsert_bot_with_spec("down", "下游 AI", "", "agent_task", true, &down_cfg, Some(&down_spec), "2026-12-23T10:00:00+08:00")?;

        let exported = export_bots(&db_src, &["down".into()], true, false)?;
        assert_eq!(exported.bundle.bots.len(), 2);
        assert_eq!(exported.bundle.bots[0].id, "up");
        assert_eq!(exported.bundle.bots[1].id, "down");
        assert_eq!(exported.bundle.bots[0].config.execution.env["API_TOKEN"], "${API_TOKEN}");
        assert_eq!(exported.bundle.bots[0].config.execution.env["OP_SECRET"], "op://vault/item/pw");
        assert_eq!(exported.bundle.bots[0].config.execution.env["ENV_REF"], "${HOST_KEY}");
        assert_eq!(exported.bundle.bots[0].config.execution.env["APP_MODE"], "prod");
        assert!(exported.bundle.bots[1].config.agent_runtime.as_ref().unwrap().command.is_empty());

        let db_dst = Database::open(dir.path().join("dst.db"))?;
        let res = import_bots(&db_dst, &exported.bundle, false)?;
        assert_eq!(res.imported_bot_ids, vec!["up", "down"]);
        assert!(!res.warnings.is_empty(), "missing slack_ops should warn");

        let res2 = import_bots(&db_dst, &exported.bundle, false)?;
        assert_eq!(res2.imported_bot_ids, vec!["up_imported", "down_imported"]);
        assert_eq!(db_dst.get_bot("down_imported")?.unwrap().config.chain_trigger.as_ref().unwrap().upstream_bot_id, "up_imported");
        Ok(())
    }

    #[test]
    fn preview_rejects_cycles_and_invalid_cron_and_scoped_import_updates_in_place() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path().join("faro.db"))?;
        let now = "2026-12-25T14:00:00+08:00";
        db.upsert_bot_with_spec("alpha", "原有 Bot", "不要被覆盖", "cli_task", true, &BotConfig::default(), Some(&BotSpec::default()), now)?;
        db.upsert_recurring_schedule("sch_alpha", "原有计划", true, 8, 0, &[1, 2, 3, 4, 5], &["alpha".into()], now, "")?;
        let (empty_set, empty_map) = (HashSet::new(), HashMap::new());

        let cycle = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(), exported_at: now.into(),
            bots: vec![
                ExportedBot { id: "c1".into(), name: "C1".into(), description: "".into(), bot_type: "cli_task".into(), enabled: true, config: BotConfig { chain_trigger: Some(ChainTrigger { enabled: true, upstream_bot_id: "c2".into(), when: "on_success".into(), ..Default::default() }), ..BotConfig::default() }, spec: BotSpec::default() },
                ExportedBot { id: "c2".into(), name: "C2".into(), description: "".into(), bot_type: "cli_task".into(), enabled: true, config: BotConfig { chain_trigger: Some(ChainTrigger { enabled: true, upstream_bot_id: "c1".into(), when: "on_success".into(), ..Default::default() }), ..BotConfig::default() }, spec: BotSpec::default() },
            ],
            schedules: vec![],
        };
        assert!(preview_import_bots(&db, &cycle, &empty_set, &empty_set, &empty_map, &empty_map).is_err());

        let bad_cron = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(), exported_at: now.into(),
            bots: vec![ExportedBot { id: "cron_bot".into(), name: "Cron".into(), description: "".into(), bot_type: "cli_task".into(), enabled: true, config: BotConfig::default(), spec: BotSpec::default() }],
            schedules: vec![ExportedSchedule { id: "s1".into(), name: "坏 Cron".into(), enabled: true, hour: 9, minute: 0, weekdays: vec![1], recurrence: "cron:99 * * * *".into(), bot_ids: vec!["cron_bot".into()], ..Default::default() }],
        };
        assert!(preview_import_bots(&db, &bad_cron, &empty_set, &empty_set, &empty_map, &empty_map).is_err());

        let mut bundle = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(), exported_at: now.into(),
            bots: vec![ExportedBot { id: "alpha".into(), name: "AI 新建 v1".into(), description: "".into(), bot_type: "cli_task".into(), enabled: true, config: BotConfig::default(), spec: BotSpec::default() }],
            schedules: vec![ExportedSchedule { id: "sch_alpha".into(), name: "AI 计划 v1".into(), enabled: true, hour: 9, minute: 0, weekdays: vec![1, 2, 3, 4, 5, 6, 7], recurrence: "interval:15".into(), bot_ids: vec!["alpha".into()], ..Default::default() }],
        };
        let first = import_bots_scoped(&db, &bundle, false, &empty_set, &empty_set, &empty_map, &empty_map)?;
        assert_eq!(first.imported_bot_ids, vec!["alpha_imported"]);
        assert_eq!(first.imported_schedule_ids, vec!["sch_alpha_imported"]);
        assert_eq!(db.get_bot("alpha")?.unwrap().name, "原有 Bot");

        bundle.bots[0].name = "AI 新建 v2".into();
        bundle.schedules[0].name = "AI 计划 v2".into();
        let allowed_bots: HashSet<_> = first.imported_bot_ids.into_iter().collect();
        let allowed_schs: HashSet<_> = first.imported_schedule_ids.into_iter().collect();
        let bot_remaps: HashMap<_, _> = first.id_remaps.into_iter().collect();
        let sch_remaps: HashMap<_, _> = first.schedule_id_remaps.into_iter().collect();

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

    #[test]
    fn local_export_keeps_paths_and_in_place_update_preserves_sanitized_secrets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let work_dir = dir.path().join("repo");
        std::fs::create_dir_all(&work_dir)?;
        let db = Database::open(dir.path().join("faro.db"))?;
        let now = "2026-12-29T11:00:00+08:00";
        let mut cfg = BotConfig::default();
        cfg.execution.cwd = work_dir.display().to_string();
        cfg.execution.timeout = 30;
        cfg.execution.env.insert("API_TOKEN".into(), "sk-live-secret-123".into());
        cfg.execution.env.insert("HOST_REF".into(), "${HOST_REF}".into());
        cfg.execution.env.insert("REPLACE_ME".into(), "old-secret".into());
        cfg.execution.env.insert("DELETE_ME".into(), "bye-secret".into());
        cfg.agent_runtime = Some(crate::config::ResolvedAgentRuntime {
            cli_id: "claude".into(), command: "/opt/homebrew/bin/claude".into(), model: "sonnet".into(),
            env: BTreeMap::from([("ANTHROPIC_API_KEY".into(), "sk-ant-secret-999".into())]),
        });
        db.upsert_bot_with_spec("fixme", "脚本 Bot", "old", "cli_task", true, &cfg, Some(&BotSpec::default()), now)?;

        let mut bundle = export_bots_local(&db, &["fixme".into()], true)?.bundle;
        assert_eq!(bundle.bots[0].config.execution.cwd, work_dir.display().to_string());
        assert_eq!(bundle.bots[0].config.agent_runtime.as_ref().unwrap().command, "/opt/homebrew/bin/claude");
        assert_eq!(bundle.bots[0].config.execution.env["API_TOKEN"], "${API_TOKEN}");
        assert_eq!(bundle.bots[0].config.agent_runtime.as_ref().unwrap().env["ANTHROPIC_API_KEY"], "${ANTHROPIC_API_KEY}");

        // Simulate AI editing timeout, replacing one secret ref, deleting another, and keeping untouched placeholders.
        bundle.bots[0].config.execution.timeout = 90;
        bundle.bots[0].config.execution.env.insert("REPLACE_ME".into(), "op://vault/new".into());
        bundle.bots[0].config.execution.env.remove("DELETE_ME");
        let allowed = HashSet::from(["fixme".to_string()]);
        let out = import_bots_scoped(&db, &bundle, false, &allowed, &HashSet::new(), &HashMap::new(), &HashMap::new())?;
        assert_eq!(out.imported_bot_ids, vec!["fixme"]);

        let saved = db.get_bot("fixme")?.unwrap();
        assert_eq!(saved.config.execution.timeout, 90);
        assert_eq!(saved.config.execution.cwd, work_dir.display().to_string());
        assert_eq!(saved.config.execution.env["API_TOKEN"], "sk-live-secret-123");
        assert_eq!(saved.config.execution.env["HOST_REF"], "${HOST_REF}");
        assert_eq!(saved.config.execution.env["REPLACE_ME"], "op://vault/new");
        assert!(!saved.config.execution.env.contains_key("DELETE_ME"));
        assert_eq!(saved.config.agent_runtime.as_ref().unwrap().env["ANTHROPIC_API_KEY"], "sk-ant-secret-999");
        Ok(())
    }

    #[test]
    fn schedule_policy_round_trips_and_imports_legacy_bundles() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db1 = Database::open(dir.path().join("s1.db"))?;
        let now = format_local_sec(local_now());
        let future = format_local_sec(local_now() + chrono::Duration::days(7));
        let spec = BotSpec { sources: vec![SourceSpec { id: "s".into(), adapter: "test".into(), ..Default::default() }], ..Default::default() };
        db1.upsert_bot_with_spec("b1", "Bot 1", "", "cli_task", true, &BotConfig::default(), Some(&spec), &now)?;
        let policy = crate::models::SchedulePolicy {
            active_start: Some("09:00".into()),
            active_end: Some("18:00".into()),
            missed_policy: "skip".into(),
            ends_at: Some(future.clone()),
        };
        db1.upsert_recurring_schedule_with_policy("sch1", "Win", true, 9, 0, &[1, 2, 3, 4, 5], &["b1".into()], &now, "interval:30", &policy)?;

        let exported = export_bots(&db1, &["b1".into()], false, true)?.bundle;
        let db2 = Database::open(dir.path().join("s2.db"))?;
        import_bots(&db2, &exported, false)?;
        let imp = db2.get_schedule("sch1")?.unwrap();
        assert_eq!(imp.active_start.as_deref(), Some("09:00"));
        assert_eq!(imp.active_end.as_deref(), Some("18:00"));
        assert_eq!(imp.missed_policy, "skip");
        assert_eq!(imp.ends_at.as_deref(), Some(future.as_str()));

        // Legacy JSON without policy fields still deserializes and imports cleanly.
        let legacy_json = serde_json::json!({
            "schema": EXPORT_SCHEMA_V1,
            "exported_at": now,
            "bots": [{ "id": "b_old", "name": "Old", "bot_type": "cli_task", "spec": { "sources": [{ "id": "s", "adapter": "test" }] } }],
            "schedules": [{ "id": "sch_old", "name": "OldSch", "hour": 9, "minute": 0, "bot_ids": ["b_old"] }]
        });
        let legacy_bundle: BotExportBundle = serde_json::from_value(legacy_json)?;
        import_bots(&db2, &legacy_bundle, false)?;
        let old = db2.get_schedule("sch_old")?.unwrap();
        assert_eq!(old.active_start, None);
        assert_eq!(old.missed_policy, "");
        assert_eq!(old.ends_at, None);
        Ok(())
    }

    #[test]
    fn fallback_runtimes_sanitize_secrets_and_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db1 = Database::open(dir.path().join("f1.db"))?;
        let now = format_local_sec(local_now());
        let mut cfg = BotConfig {
            agent_runtime: Some(crate::config::ResolvedAgentRuntime { cli_id: "claude".into(), command: "/usr/bin/claude".into(), model: "sonnet".into(), env: BTreeMap::new() }),
            ..Default::default()
        };
        cfg.fallback_runtimes.push(crate::config::ResolvedAgentRuntime {
            cli_id: "codex".into(), command: "/usr/bin/codex".into(), model: "gpt-5".into(),
            env: BTreeMap::from([("OPENAI_API_KEY".into(), "sk-secret-abc".into())]),
        });
        db1.upsert_bot_with_spec("b1", "Bot", "", "agent_task", true, &cfg, None, &now)?;
        let out = export_bots(&db1, &["b1".into()], false, false)?;
        let fb = &out.bundle.bots[0].config.fallback_runtimes[0];
        assert!(fb.command.is_empty());
        assert_eq!(fb.env["OPENAI_API_KEY"], "${OPENAI_API_KEY}");

        let db2 = Database::open(dir.path().join("f2.db"))?;
        import_bots(&db2, &out.bundle, false)?;
        assert_eq!(db2.get_bot("b1")?.unwrap().config.fallback_runtimes[0].cli_id, "codex");
        Ok(())
    }
}
