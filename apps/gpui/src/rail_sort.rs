use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use faro_core::models::BotRecord;

#[derive(Debug, Clone)]
pub struct ActiveRelayLike {
    pub from_bot_id: String,
    pub to_bot_id: String,
    pub phase: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Default)]
pub struct OrderedBotGroups {
    pub running_roots: Vec<BotRecord>,
    pub idle_roots: Vec<BotRecord>,
    pub children_by_parent: HashMap<String, Vec<BotRecord>>,
}

/// Stable default ordering by creation timestamp ascending, breaking ties by id.
pub fn compare_by_created_at(a: &BotRecord, b: &BotRecord) -> Ordering {
    a.created_at
        .cmp(&b.created_at)
        .then_with(|| a.id.cmp(&b.id))
}

/// Resolve valid upstream bot ID when chaining is enabled and points to an existing different bot.
pub fn valid_chain_upstream(
    bot: &BotRecord,
    bot_map: &HashMap<String, BotRecord>,
) -> Option<String> {
    let trigger = bot.config.chain_trigger.as_ref()?;
    if !trigger.enabled {
        return None;
    }
    let upstream = trigger.upstream_bot_id.trim();
    if upstream.is_empty() || upstream == bot.id || !bot_map.contains_key(upstream) {
        return None;
    }
    Some(upstream.to_string())
}

/// Same resolution against a set of known ids.
pub fn resolve_upstream_id(bot: &BotRecord, known_ids: &HashSet<&str>) -> Option<String> {
    let trigger = bot.config.chain_trigger.as_ref()?;
    if !trigger.enabled {
        return None;
    }
    let upstream = trigger.upstream_bot_id.trim();
    if upstream.is_empty() || upstream == bot.id || !known_ids.contains(upstream) {
        return None;
    }
    Some(upstream.to_string())
}

fn collect_members(
    root_id: &str,
    visited: &mut HashSet<String>,
    children: &HashMap<String, Vec<BotRecord>>,
    out: &mut HashSet<String>,
) {
    if out.contains(root_id) || visited.contains(root_id) {
        return;
    }
    visited.insert(root_id.to_string());
    out.insert(root_id.to_string());
    if let Some(list) = children.get(root_id) {
        for child in list {
            collect_members(&child.id, visited, children, out);
        }
    }
}

/// Partition bots/chains into running-first groups sorted by earliest start time,
/// followed by idle groups strictly in creation order.
pub fn build_ordered_bot_groups(
    bots: &[BotRecord],
    running_bots: &HashSet<String>,
    running_started_at: &HashMap<String, i64>,
    active_relays: &HashMap<String, ActiveRelayLike>,
    mut group_started_at: Option<&mut HashMap<String, i64>>,
) -> OrderedBotGroups {
    let mut ordered: Vec<BotRecord> = bots.to_vec();
    ordered.sort_by(compare_by_created_at);
    let bot_map: HashMap<String, BotRecord> = ordered
        .iter()
        .map(|bot| (bot.id.clone(), bot.clone()))
        .collect();
    let mut children_by_parent: HashMap<String, Vec<BotRecord>> = HashMap::new();
    let mut root_bots: Vec<BotRecord> = Vec::new();

    for bot in &ordered {
        if let Some(upstream) = valid_chain_upstream(bot, &bot_map) {
            children_by_parent
                .entry(upstream)
                .or_default()
                .push(bot.clone());
        } else {
            root_bots.push(bot.clone());
        }
    }

    let mut visited: HashSet<String> = HashSet::new();
    let mut components: HashMap<String, HashSet<String>> = HashMap::new();
    for root in root_bots.clone() {
        let mut members = HashSet::new();
        collect_members(&root.id, &mut visited, &children_by_parent, &mut members);
        components.insert(root.id.clone(), members);
    }
    for bot in &ordered {
        if !visited.contains(&bot.id) {
            root_bots.push(bot.clone());
            let mut members = HashSet::new();
            collect_members(&bot.id, &mut visited, &children_by_parent, &mut members);
            components.insert(bot.id.clone(), members);
        }
    }

    let relay_list: Vec<&ActiveRelayLike> = active_relays
        .values()
        .filter(|relay| relay.phase == "relaying" || relay.phase == "streaming")
        .collect();

    let mut running_roots: Vec<BotRecord> = Vec::new();
    let mut idle_roots: Vec<BotRecord> = Vec::new();
    let mut group_start_map: HashMap<String, i64> = HashMap::new();

    for root in root_bots {
        let members = components.get(&root.id).cloned().unwrap_or_default();
        let mut active = false;
        let mut candidate_ts = i64::MAX;

        for id in &members {
            if running_bots.contains(id) {
                active = true;
                if let Some(&started) = running_started_at.get(id) {
                    if started < candidate_ts {
                        candidate_ts = started;
                    }
                }
            }
        }
        for relay in &relay_list {
            if members.contains(&relay.from_bot_id) || members.contains(&relay.to_bot_id) {
                active = true;
                if relay.ts < candidate_ts {
                    candidate_ts = relay.ts;
                }
            }
        }

        if active {
            let persisted = group_started_at
                .as_deref()
                .and_then(|map| map.get(&root.id).copied());
            let effective = match persisted {
                Some(ts) => ts.min(candidate_ts),
                None => candidate_ts,
            };
            if let Some(map) = group_started_at.as_deref_mut() {
                map.insert(root.id.clone(), effective);
            }
            group_start_map.insert(root.id.clone(), effective);
            running_roots.push(root);
        } else {
            if let Some(map) = group_started_at.as_deref_mut() {
                map.remove(&root.id);
            }
            idle_roots.push(root);
        }
    }

    running_roots.sort_by(|a, b| {
        let ta = group_start_map.get(&a.id).copied().unwrap_or(i64::MAX);
        let tb = group_start_map.get(&b.id).copied().unwrap_or(i64::MAX);
        ta.cmp(&tb).then_with(|| compare_by_created_at(a, b))
    });

    OrderedBotGroups {
        running_roots,
        idle_roots,
        children_by_parent,
    }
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
}
