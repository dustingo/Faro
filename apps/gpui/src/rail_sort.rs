use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use faro_core::models::BotRecord;

#[derive(Debug, Clone)]
pub struct ActiveRelayLike { pub from_bot_id: String, pub to_bot_id: String, pub phase: String, pub ts: i64 }

#[derive(Debug, Clone, Default)]
pub struct OrderedBotGroups {
    pub running_roots: Vec<BotRecord>, pub idle_roots: Vec<BotRecord>,
    pub children_by_parent: HashMap<String, Vec<BotRecord>>,
}

pub fn compare_by_created_at(a: &BotRecord, b: &BotRecord) -> Ordering {
    a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id))
}

fn resolve_upstream(bot: &BotRecord, exists: impl Fn(&str) -> bool) -> Option<String> {
    let t = bot.config.chain_trigger.as_ref().filter(|t| t.enabled)?;
    let up = t.upstream_bot_id.trim();
    (!up.is_empty() && up != bot.id && exists(up)).then(|| up.to_string())
}

pub fn valid_chain_upstream(bot: &BotRecord, bot_map: &HashMap<String, BotRecord>) -> Option<String> {
    resolve_upstream(bot, |id| bot_map.contains_key(id))
}

pub fn resolve_upstream_id(bot: &BotRecord, known_ids: &HashSet<&str>) -> Option<String> {
    resolve_upstream(bot, |id| known_ids.contains(id))
}

fn collect_members(root_id: &str, visited: &mut HashSet<String>, children: &HashMap<String, Vec<BotRecord>>, out: &mut HashSet<String>) {
    if !out.insert(root_id.into()) || !visited.insert(root_id.into()) { return; }
    if let Some(list) = children.get(root_id) {
        for c in list { collect_members(&c.id, visited, children, out); }
    }
}

pub fn build_ordered_bot_groups(
    bots: &[BotRecord], running_bots: &HashSet<String>, running_started_at: &HashMap<String, i64>,
    active_relays: &HashMap<String, ActiveRelayLike>, mut group_started_at: Option<&mut HashMap<String, i64>>,
) -> OrderedBotGroups {
    let mut ordered = bots.to_vec();
    ordered.sort_by(compare_by_created_at);
    let bot_map: HashMap<_, _> = ordered.iter().map(|b| (b.id.clone(), b.clone())).collect();
    let (mut children_by_parent, mut root_bots): (HashMap<String, Vec<BotRecord>>, Vec<BotRecord>) = (HashMap::new(), Vec::new());
    for bot in &ordered {
        match valid_chain_upstream(bot, &bot_map) {
            Some(up) => children_by_parent.entry(up).or_default().push(bot.clone()),
            None => root_bots.push(bot.clone()),
        }
    }
    let (mut visited, mut components) = (HashSet::new(), HashMap::new());
    let mut i = 0;
    while i < ordered.len() {
        let root_id = if i < root_bots.len() { root_bots[i].id.clone() } else { break };
        let mut m = HashSet::new();
        collect_members(&root_id, &mut visited, &children_by_parent, &mut m);
        components.insert(root_id, m);
        i += 1;
    }
    for bot in &ordered {
        if !visited.contains(&bot.id) {
            root_bots.push(bot.clone());
            let mut m = HashSet::new();
            collect_members(&bot.id, &mut visited, &children_by_parent, &mut m);
            components.insert(bot.id.clone(), m);
        }
    }
    let relays: Vec<_> = active_relays.values().filter(|r| matches!(r.phase.as_str(), "relaying" | "streaming")).collect();
    let (mut running_roots, mut idle_roots, mut group_start_map) = (Vec::new(), Vec::new(), HashMap::new());
    for root in root_bots {
        let members = components.get(&root.id);
        let has = |id: &str| members.is_some_and(|m| m.contains(id));
        let mut active = false;
        let mut cand = i64::MAX;
        for id in members.into_iter().flatten() {
            if running_bots.contains(id) {
                active = true;
                if let Some(&ts) = running_started_at.get(id) { cand = cand.min(ts); }
            }
        }
        for r in &relays {
            if has(&r.from_bot_id) || has(&r.to_bot_id) { active = true; cand = cand.min(r.ts); }
        }
        if active {
            let eff = group_started_at.as_deref().and_then(|m| m.get(&root.id).copied()).map_or(cand, |p| p.min(cand));
            if let Some(m) = group_started_at.as_deref_mut() { m.insert(root.id.clone(), eff); }
            group_start_map.insert(root.id.clone(), eff);
            running_roots.push(root);
        } else {
            if let Some(m) = group_started_at.as_deref_mut() { m.remove(&root.id); }
            idle_roots.push(root);
        }
    }
    running_roots.sort_by(|a, b| {
        group_start_map.get(&a.id).copied().unwrap_or(i64::MAX)
            .cmp(&group_start_map.get(&b.id).copied().unwrap_or(i64::MAX))
            .then_with(|| compare_by_created_at(a, b))
    });
    OrderedBotGroups { running_roots, idle_roots, children_by_parent }
}

/// Groups idle root Bots by trimmed `config.group` while preserving first-seen bucket order
/// and intra-bucket order. Returns a single `("", idle_roots)` bucket when no Bot defines a group.
pub fn partition_idle_roots_by_group(idle_roots: &[BotRecord]) -> Vec<(String, Vec<BotRecord>)> {
    if idle_roots.iter().all(|b| b.config.group.trim().is_empty()) {
        return vec![(String::new(), idle_roots.to_vec())];
    }
    let mut order: Vec<String> = Vec::new();
    let mut buckets: HashMap<String, Vec<BotRecord>> = HashMap::new();
    let mut ungrouped: Vec<BotRecord> = Vec::new();
    for bot in idle_roots {
        let g = bot.config.group.trim();
        if g.is_empty() {
            ungrouped.push(bot.clone());
        } else {
            if !buckets.contains_key(g) {
                order.push(g.to_string());
            }
            buckets.entry(g.to_string()).or_default().push(bot.clone());
        }
    }
    let mut out: Vec<(String, Vec<BotRecord>)> = order
        .into_iter()
        .filter_map(|k| buckets.remove(&k).map(|v| (k, v)))
        .collect();
    if !ungrouped.is_empty() {
        out.push((String::new(), ungrouped));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use faro_core::models::{BotConfig, ChainTrigger};

    fn make_bot(id: &str, created_at: &str, upstream_id: Option<&str>) -> BotRecord {
        let mut config = BotConfig::default();
        if let Some(up) = upstream_id {
            config.chain_trigger = Some(ChainTrigger {
                enabled: true,
                upstream_bot_id: up.to_string(),
                when: "on_attention".to_string(),
                ..Default::default()
            });
        }
        BotRecord {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            bot_type: "agent_task".to_string(),
            enabled: true,
            config,
            spec: None,
            created_at: created_at.to_string(),
            updated_at: created_at.to_string(),
            last_run_at: None,
            last_status: None,
            last_focus_count: 0,
            last_secondary_count: 0,
            last_error: None,
        }
    }

    fn ids(bots: &[BotRecord]) -> Vec<String> {
        bots.iter().map(|bot| bot.id.clone()).collect()
    }

    #[test]
    fn orders_idle_bots_and_chain_children_strictly_by_creation_order() {
        let bots = vec![
            make_bot("d", "2026-12-01T04:00:00Z", None),
            make_bot("b", "2026-12-01T02:00:00Z", None),
            make_bot("c2", "2026-12-01T03:02:00Z", Some("c")),
            make_bot("a", "2026-12-01T01:00:00Z", None),
            make_bot("c1", "2026-12-01T03:01:00Z", Some("c")),
            make_bot("c", "2026-12-01T03:00:00Z", None),
        ];
        let res = build_ordered_bot_groups(
            &bots,
            &HashSet::new(),
            &HashMap::new(),
            &HashMap::new(),
            None,
        );
        assert!(res.running_roots.is_empty());
        assert_eq!(ids(&res.idle_roots), ["a", "b", "c", "d"]);
        assert_eq!(ids(res.children_by_parent.get("c").unwrap()), ["c1", "c2"]);
    }

    #[test]
    fn floats_running_bot_to_top_and_restores_slot_after_finishing() {
        let bots = vec![
            make_bot("a", "2026-12-01T01:00:00Z", None),
            make_bot("b", "2026-12-01T02:00:00Z", None),
            make_bot("c", "2026-12-01T03:00:00Z", None),
            make_bot("d", "2026-12-01T04:00:00Z", None),
        ];
        let running = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["c".to_string()]),
            &HashMap::from([("c".to_string(), 1000)]),
            &HashMap::new(),
            None,
        );
        assert_eq!(ids(&running.running_roots), ["c"]);
        assert_eq!(ids(&running.idle_roots), ["a", "b", "d"]);

        let next_run = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["d".to_string()]),
            &HashMap::from([("d".to_string(), 2000)]),
            &HashMap::new(),
            None,
        );
        assert_eq!(ids(&next_run.running_roots), ["d"]);
        assert_eq!(ids(&next_run.idle_roots), ["a", "b", "c"]);
    }

    #[test]
    fn orders_multiple_concurrent_running_bots_by_earliest_start_time() {
        let bots = vec![
            make_bot("a", "2026-12-01T01:00:00Z", None),
            make_bot("b", "2026-12-01T02:00:00Z", None),
            make_bot("c", "2026-12-01T03:00:00Z", None),
            make_bot("d", "2026-12-01T04:00:00Z", None),
        ];
        let res = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["b".to_string(), "d".to_string(), "a".to_string()]),
            &HashMap::from([
                ("d".to_string(), 1000),
                ("b".to_string(), 2000),
                ("a".to_string(), 3000),
            ]),
            &HashMap::new(),
            None,
        );
        assert_eq!(ids(&res.running_roots), ["d", "b", "a"]);
        assert_eq!(ids(&res.idle_roots), ["c"]);
    }

    #[test]
    fn floats_entire_orchestration_chain_when_downstream_or_relay_runs() {
        let bots = vec![
            make_bot("solo1", "2026-12-01T01:00:00Z", None),
            make_bot("chain_root", "2026-12-01T02:00:00Z", None),
            make_bot("chain_leaf", "2026-12-01T02:01:00Z", Some("chain_root")),
            make_bot("solo2", "2026-12-01T03:00:00Z", None),
        ];
        let leaf_running = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["chain_leaf".to_string()]),
            &HashMap::from([("chain_leaf".to_string(), 500)]),
            &HashMap::new(),
            None,
        );
        assert_eq!(ids(&leaf_running.running_roots), ["chain_root"]);
        assert_eq!(ids(&leaf_running.idle_roots), ["solo1", "solo2"]);

        let relaying = build_ordered_bot_groups(
            &bots,
            &HashSet::new(),
            &HashMap::new(),
            &HashMap::from([(
                "chain_root->chain_leaf".to_string(),
                ActiveRelayLike {
                    from_bot_id: "chain_root".to_string(),
                    to_bot_id: "chain_leaf".to_string(),
                    phase: "relaying".to_string(),
                    ts: 600,
                },
            )]),
            None,
        );
        assert_eq!(ids(&relaying.running_roots), ["chain_root"]);
    }

    #[test]
    fn keeps_chain_start_time_stable_across_handoffs_and_clears_when_done() {
        let bots = vec![
            make_bot("chain_root", "2026-12-01T01:00:00Z", None),
            make_bot("chain_child", "2026-12-01T01:01:00Z", Some("chain_root")),
            make_bot("concurrent_solo", "2026-12-01T02:00:00Z", None),
        ];
        let mut group_started_at: HashMap<String, i64> = HashMap::new();

        let step1 = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["chain_root".to_string()]),
            &HashMap::from([("chain_root".to_string(), 100)]),
            &HashMap::new(),
            Some(&mut group_started_at),
        );
        assert_eq!(ids(&step1.running_roots), ["chain_root"]);
        assert_eq!(group_started_at.get("chain_root"), Some(&100));

        let step2 = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["concurrent_solo".to_string(), "chain_child".to_string()]),
            &HashMap::from([
                ("concurrent_solo".to_string(), 200),
                ("chain_child".to_string(), 300),
            ]),
            &HashMap::new(),
            Some(&mut group_started_at),
        );
        assert_eq!(ids(&step2.running_roots), ["chain_root", "concurrent_solo"]);
        assert_eq!(group_started_at.get("chain_root"), Some(&100));

        let step3 = build_ordered_bot_groups(
            &bots,
            &HashSet::from(["concurrent_solo".to_string()]),
            &HashMap::from([("concurrent_solo".to_string(), 200)]),
            &HashMap::new(),
            Some(&mut group_started_at),
        );
        assert_eq!(ids(&step3.running_roots), ["concurrent_solo"]);
        assert_eq!(ids(&step3.idle_roots), ["chain_root"]);
        assert_eq!(group_started_at.get("chain_root"), None);
    }

    #[test]
    fn partition_idle_roots_by_group_preserves_order_and_flat_fallback() {
        let flat = vec![make_bot("a", "2026-12-01T01:00:00Z", None), make_bot("b", "2026-12-01T02:00:00Z", None)];
        let res_flat = partition_idle_roots_by_group(&flat);
        assert_eq!(res_flat.len(), 1);
        assert_eq!(res_flat[0].0, "");
        assert_eq!(ids(&res_flat[0].1), ["a", "b"]);

        let mut g_ops1 = make_bot("ops1", "2026-12-01T01:00:00Z", None); g_ops1.config.group = " 运维 ".into();
        let none1 = make_bot("none1", "2026-12-01T02:00:00Z", None);
        let mut g_eng = make_bot("eng1", "2026-12-01T03:00:00Z", None); g_eng.config.group = "研发".into();
        let mut g_ops2 = make_bot("ops2", "2026-12-01T04:00:00Z", None); g_ops2.config.group = "运维".into();
        let res = partition_idle_roots_by_group(&[g_ops1, none1, g_eng, g_ops2]);
        assert_eq!(res.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), vec!["运维", "研发", ""]);
        assert_eq!(ids(&res[0].1), ["ops1", "ops2"]);
        assert_eq!(ids(&res[1].1), ["eng1"]);
        assert_eq!(ids(&res[2].1), ["none1"]);
    }
}
