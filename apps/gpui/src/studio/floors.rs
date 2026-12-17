//! Floor partitioning for the Watchroom (ported 1:1 from `studio/floors.ts`
//! and the ordering logic of `rail-sort.ts`).

use std::collections::{HashMap, HashSet};

use faro_core::models::BotRecord;

pub const MAX_BOTS_PER_FLOOR: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveRelayLike {
    pub from_bot_id: String,
    pub to_bot_id: String,
    pub phase: String,
    pub ts: i64,
}

impl ActiveRelayLike {
    pub fn is_active(&self) -> bool {
        self.phase == "relaying" || self.phase == "streaming"
    }
}

pub trait StudioBot: Clone {
    fn id(&self) -> &str;
    fn created_at(&self) -> &str;
    fn enabled(&self) -> bool;
    /// Raw upstream bot ID when chaining is enabled, non-empty and not self.
    fn chain_upstream(&self) -> Option<&str>;
}

impl StudioBot for BotRecord {
    fn id(&self) -> &str {
        &self.id
    }

    fn created_at(&self) -> &str {
        &self.created_at
    }

    fn enabled(&self) -> bool {
        self.enabled
    }

    fn chain_upstream(&self) -> Option<&str> {
        let ct = self.config.chain_trigger.as_ref()?;
        if !ct.enabled {
            return None;
        }
        let up = ct.upstream_bot_id.trim();
        if up.is_empty() || up == self.id {
            return None;
        }
        Some(ct.upstream_bot_id.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct FloorBucket<T> {
    pub floor_index: usize,
    pub label: String,
    pub bots: Vec<T>,
    pub has_running: bool,
}

#[derive(Clone, Debug)]
pub struct StudioFloorPartition<T> {
    pub floors: Vec<FloorBucket<T>>,
    pub active_count: usize,
    pub paused_count: usize,
}

fn compare_by_created_at<T: StudioBot>(a: &T, b: &T) -> std::cmp::Ordering {
    a.created_at()
        .cmp(b.created_at())
        .then_with(|| a.id().cmp(b.id()))
}

struct OrderedGroups<T> {
    running_roots: Vec<T>,
    idle_roots: Vec<T>,
    children_by_parent: HashMap<String, Vec<T>>,
}

/// Port of `buildOrderedBotGroups` from `rail-sort.ts`.
fn build_ordered_bot_groups<T: StudioBot>(
    bots: &[T],
    running_bots: &HashSet<String>,
    running_started_at: &HashMap<String, i64>,
    active_relays: &HashMap<String, ActiveRelayLike>,
    group_started_at: Option<&mut HashMap<String, i64>>,
) -> OrderedGroups<T> {
    let mut ordered: Vec<T> = bots.to_vec();
    ordered.sort_by(compare_by_created_at);

    let id_to_index: HashMap<String, usize> = ordered
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id().to_string(), i))
        .collect();

    let resolve_upstream = |bot: &T| -> Option<String> {
        let up = bot.chain_upstream()?;
        if up == bot.id() {
            return None;
        }
        if id_to_index.contains_key(up) {
            Some(up.to_string())
        } else {
            None
        }
    };

    let mut children_by_parent: HashMap<String, Vec<usize>> = HashMap::new();
    let mut root_indices: Vec<usize> = Vec::new();
    for (i, b) in ordered.iter().enumerate() {
        if let Some(up) = resolve_upstream(b) {
            children_by_parent.entry(up).or_default().push(i);
        } else {
            root_indices.push(i);
        }
    }

    let mut visited: HashSet<String> = HashSet::new();
    let collect_members = |root_id: &str, visited: &mut HashSet<String>| -> HashSet<String> {
        let mut out = HashSet::new();
        let mut stack = vec![root_id.to_string()];
        while let Some(id) = stack.pop() {
            if out.contains(&id) || visited.contains(&id) {
                continue;
            }
            visited.insert(id.clone());
            out.insert(id.clone());
            if let Some(children) = children_by_parent.get(&id) {
                for &ci in children {
                    stack.push(ordered[ci].id().to_string());
                }
            }
        }
        out
    };

    let mut components: HashMap<String, HashSet<String>> = HashMap::new();
    let mut root_ids: Vec<String> = Vec::new();
    // Snapshot roots because leftover bots get appended below.
    let initial_roots: Vec<usize> = root_indices.clone();
    for ri in initial_roots {
        let rid = ordered[ri].id().to_string();
        let members = collect_members(&rid, &mut visited);
        root_ids.push(rid.clone());
        components.insert(rid, members);
    }
    for b in &ordered {
        if !visited.contains(b.id()) {
            root_indices.push(id_to_index[b.id()]);
            let rid = b.id().to_string();
            let members = collect_members(&rid, &mut visited);
            root_ids.push(rid.clone());
            components.insert(rid, members);
        }
    }

    let relay_list: Vec<&ActiveRelayLike> = active_relays
        .values()
        .filter(|r| r.is_active())
        .collect();

    let mut running_roots: Vec<T> = Vec::new();
    let mut idle_roots: Vec<T> = Vec::new();
    let mut group_start_map: HashMap<String, i64> = HashMap::new();
    let mut group_started_at = group_started_at;

    for rid in &root_ids {
        let Some(root_index) = id_to_index.get(rid).copied() else {
            continue;
        };
        let Some(members) = components.get(rid) else {
            continue;
        };
        let mut active = false;
        let mut candidate_ts = i64::MAX;
        for id in members {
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
        let root = ordered[root_index].clone();
        if active {
            let persisted = group_started_at
                .as_deref()
                .and_then(|map| map.get(rid).copied());
            let effective = match persisted {
                Some(p) => p.min(candidate_ts),
                None => candidate_ts,
            };
            if let Some(map) = group_started_at.as_deref_mut() {
                map.insert(rid.clone(), effective);
            }
            group_start_map.insert(rid.clone(), effective);
            running_roots.push(root);
        } else {
            if let Some(map) = group_started_at.as_deref_mut() {
                map.remove(rid);
            }
            idle_roots.push(root);
        }
    }

    running_roots.sort_by(|a, b| {
        let ta = group_start_map.get(a.id()).copied().unwrap_or(i64::MAX);
        let tb = group_start_map.get(b.id()).copied().unwrap_or(i64::MAX);
        ta.cmp(&tb).then_with(|| compare_by_created_at(a, b))
    });

    OrderedGroups {
        running_roots,
        idle_roots,
        children_by_parent: children_by_parent
            .into_iter()
            .map(|(k, idxs)| (k, idxs.into_iter().map(|i| ordered[i].clone()).collect()))
            .collect(),
    }
}

/// Partition visible (enabled or currently running) bots into fixed-capacity
/// studio floors (8 per floor by default). Running bots and active chains
/// float to 1F, and chain members stay on the same floor.
pub fn partition_studio_floors<T: StudioBot>(
    bots: &[T],
    running_bots: &HashSet<String>,
    running_started_at: &HashMap<String, i64>,
    active_relays: &HashMap<String, ActiveRelayLike>,
    group_started_at: Option<&mut HashMap<String, i64>>,
    max_per_floor: usize,
) -> StudioFloorPartition<T> {
    let cap = max_per_floor.max(1);
    let visible: Vec<T> = bots
        .iter()
        .filter(|b| b.enabled() || running_bots.contains(b.id()))
        .cloned()
        .collect();
    let paused_count = bots.len().saturating_sub(visible.len());
    let active_count = visible.len();

    if visible.is_empty() {
        return StudioFloorPartition {
            floors: Vec::new(),
            active_count: 0,
            paused_count,
        };
    }

    let ordered = build_ordered_bot_groups(
        &visible,
        running_bots,
        running_started_at,
        active_relays,
        group_started_at,
    );

    let mut groups: Vec<Vec<T>> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();

    fn collect_dfs<T: StudioBot>(
        node: &T,
        bucket: &mut Vec<T>,
        visited: &mut HashSet<String>,
        children_by_parent: &HashMap<String, Vec<T>>,
    ) {
        if !visited.insert(node.id().to_string()) {
            return;
        }
        bucket.push(node.clone());
        if let Some(children) = children_by_parent.get(node.id()) {
            for child in children {
                collect_dfs(child, bucket, visited, children_by_parent);
            }
        }
    }

    for root in ordered.running_roots.iter().chain(ordered.idle_roots.iter()) {
        let mut group = Vec::new();
        collect_dfs(root, &mut group, &mut visited, &ordered.children_by_parent);
        if !group.is_empty() {
            groups.push(group);
        }
    }
    for b in &visible {
        if !visited.contains(b.id()) {
            let mut group = Vec::new();
            collect_dfs(b, &mut group, &mut visited, &ordered.children_by_parent);
            if !group.is_empty() {
                groups.push(group);
            }
        }
    }

    let mut buckets: Vec<Vec<T>> = Vec::new();
    let mut current: Vec<T> = Vec::new();

    for group in groups {
        if group.len() <= cap {
            if !current.is_empty() && current.len() + group.len() > cap {
                buckets.push(std::mem::take(&mut current));
            }
            current.extend(group);
            if current.len() == cap {
                buckets.push(std::mem::take(&mut current));
            }
        } else {
            if !current.is_empty() {
                buckets.push(std::mem::take(&mut current));
            }
            for chunk in group.chunks(cap) {
                buckets.push(chunk.to_vec());
            }
        }
    }
    if !current.is_empty() {
        buckets.push(current);
    }

    let floors = buckets
        .into_iter()
        .enumerate()
        .map(|(idx, floor_bots)| FloorBucket {
            floor_index: idx,
            label: format!("{}F", idx + 1),
            has_running: floor_bots
                .iter()
                .any(|b| running_bots.contains(b.id())),
            bots: floor_bots,
        })
        .collect();

    StudioFloorPartition {
        floors,
        active_count,
        paused_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug)]
    struct TestBot {
        id: String,
        created_at: String,
        enabled: bool,
        upstream: Option<String>,
    }

    impl StudioBot for TestBot {
        fn id(&self) -> &str {
            &self.id
        }
        fn created_at(&self) -> &str {
            &self.created_at
        }
        fn enabled(&self) -> bool {
            self.enabled
        }
        fn chain_upstream(&self) -> Option<&str> {
            self.upstream.as_deref()
        }
    }

    fn make_bot(id: &str, created_at: &str, enabled: bool, upstream: Option<&str>) -> TestBot {
        TestBot {
            id: id.to_string(),
            created_at: created_at.to_string(),
            enabled,
            upstream: upstream.map(|s| s.to_string()),
        }
    }

    fn ids(bots: &[TestBot]) -> Vec<String> {
        bots.iter().map(|b| b.id.clone()).collect()
    }

    #[test]
    fn hides_paused_bots_but_keeps_manually_running_paused_bots() {
        let bots = vec![
            make_bot("a", "2026-12-01T01:00:00Z", true, None),
            make_bot("b", "2026-12-01T02:00:00Z", false, None),
            make_bot("c", "2026-12-01T03:00:00Z", false, None),
        ];
        let running: HashSet<String> = ["c".to_string()].into_iter().collect();
        let started: HashMap<String, i64> = [("c".to_string(), 100)].into_iter().collect();
        let relays = HashMap::new();
        let res = partition_studio_floors(
            &bots,
            &running,
            &started,
            &relays,
            None,
            MAX_BOTS_PER_FLOOR,
        );
        assert_eq!(res.active_count, 2);
        assert_eq!(res.paused_count, 1);
        assert_eq!(res.floors.len(), 1);
        assert_eq!(ids(&res.floors[0].bots), vec!["c", "a"]);
        assert!(res.floors[0].has_running);
    }

    #[test]
    fn floats_running_bots_and_splits_past_eight_per_floor() {
        let bots: Vec<TestBot> = (0..10)
            .map(|i| {
                make_bot(
                    &format!("b{i}"),
                    &format!("2026-12-01T{:02}:00:00Z", i),
                    true,
                    None,
                )
            })
            .collect();
        let running: HashSet<String> = ["b9".to_string()].into_iter().collect();
        let started: HashMap<String, i64> = [("b9".to_string(), 500)].into_iter().collect();
        let relays = HashMap::new();
        let res = partition_studio_floors(
            &bots,
            &running,
            &started,
            &relays,
            None,
            MAX_BOTS_PER_FLOOR,
        );
        assert_eq!(res.floors.len(), 2);
        assert_eq!(res.floors[0].label, "1F");
        assert_eq!(res.floors[1].label, "2F");
        assert_eq!(res.floors[0].bots.len(), 8);
        assert_eq!(res.floors[1].bots.len(), 2);
        assert_eq!(res.floors[0].bots[0].id, "b9");
        assert!(res.floors[0].has_running);
        assert!(!res.floors[1].has_running);
    }

    #[test]
    fn keeps_orchestration_chains_together_across_floors() {
        let mut bots: Vec<TestBot> = (0..6)
            .map(|i| {
                make_bot(
                    &format!("s{i}"),
                    &format!("2026-12-01T{:02}:00:00Z", i),
                    true,
                    None,
                )
            })
            .collect();
        bots.push(make_bot("chain_root", "2026-12-01T06:00:00Z", true, None));
        bots.push(make_bot(
            "chain_mid",
            "2026-12-01T07:00:00Z",
            true,
            Some("chain_root"),
        ));
        bots.push(make_bot(
            "chain_leaf",
            "2026-12-01T08:00:00Z",
            true,
            Some("chain_mid"),
        ));
        let running = HashSet::new();
        let started = HashMap::new();
        let relays = HashMap::new();
        let res = partition_studio_floors(
            &bots,
            &running,
            &started,
            &relays,
            None,
            MAX_BOTS_PER_FLOOR,
        );
        assert_eq!(res.floors.len(), 2);
        assert_eq!(
            ids(&res.floors[0].bots),
            vec!["s0", "s1", "s2", "s3", "s4", "s5"]
        );
        assert_eq!(
            ids(&res.floors[1].bots),
            vec!["chain_root", "chain_mid", "chain_leaf"]
        );
    }
}
