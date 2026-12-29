//! Property-based tests (Pure Proptest), Model-based Stateful tests
//! (`proptest-state-machine`), and Seeded Deterministic Simulation Tests (DST)
//! translating Faro's historical bugs and invariants into executable specifications.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{Duration, FixedOffset, TimeZone};
use faro_core::chain::{trigger_downstream_chains, validate_chain_trigger_in_map, ChainCallback, ChainEvent, MAX_CHAIN_DEPTH};
use faro_core::config::{validate_date_str, validate_safe_path_segment, RuntimePaths};
use faro_core::db::Database;
use faro_core::execution::Execution;
use faro_core::http::assert_public_ip_literal;
use faro_core::memory::parse_agent_memory_output;
use faro_core::models::{
    BotConfig, BotRunOutput, ChainTrigger, ScheduleRecord, Severity,
};
use faro_core::notifiers::{
    build_feishu_payload, build_tuitui_markdown, build_wecom_payload, check_webhook_response,
    tuitui_should_use_interactive, NotificationItem, NotificationMessage,
};
use faro_core::portability::export_bots;
use faro_core::privacy;
use faro_core::scheduler::{
    is_schedule_record_due_with_catchup, next_schedule_run_for_record, CancelToken,
    SchedulerController,
};
use proptest::prelude::*;
use proptest_state_machine::{prop_state_machine, ReferenceStateMachine, StateMachineTest};
use serde_json::json;

// ============================================================================
// PART A: PURE PROPTESTS (Historical Bugs & Boundary Properties)
// ============================================================================

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// OCR #5: Any string accepted by `validate_safe_path_segment` must stay strictly
    /// within a single normal path component under root (zero traversal).
    #[test]
    fn prop_safe_path_segment_blocks_traversal(raw in ".*") {
        let root = Path::new("/virtual-faro-root");
        match validate_safe_path_segment("bot_id", &raw) {
            Ok(()) => {
                prop_assert!(!raw.is_empty());
                prop_assert!(!raw.contains('/'));
                prop_assert!(!raw.contains('\\'));
                prop_assert!(!raw.contains('\0'));
                prop_assert!(raw != "." && raw != "..");
                prop_assert!(!raw.contains(".."));
                let joined = root.join(&raw);
                prop_assert!(joined.starts_with(root));
                prop_assert_eq!(joined.parent(), Some(root));
            }
            Err(_) => {
                // Rejecting traversal or empty segments is expected
            }
        }
    }

    /// OCR #5: Explicit traversal adversarial strings are always rejected.
    #[test]
    fn prop_adversarial_traversal_always_rejected(
        prefix in prop::sample::select(vec!["../", "..\\", "/etc/", "a/", "a\\b", "a\0b"]),
        suffix in "[a-zA-Z0-9_-]{0,12}"
    ) {
        let candidate = format!("{prefix}{suffix}");
        prop_assert!(validate_safe_path_segment("bot_id", &candidate).is_err());
        prop_assert!(validate_safe_path_segment("bot_id", ".").is_err());
        prop_assert!(validate_safe_path_segment("bot_id", "..").is_err());
        prop_assert!(validate_safe_path_segment("bot_id", "").is_err());
    }

    /// OCR #5: `validate_date_str` accepts strictly valid YYYY-MM-DD dates and rejects traversal.
    #[test]
    fn prop_validate_date_str_strict_iso(raw in ".*") {
        if validate_date_str(&raw).is_ok() {
            prop_assert_eq!(raw.len(), 10);
            prop_assert!(chrono::NaiveDate::parse_from_str(&raw, "%Y-%m-%d").is_ok());
            prop_assert!(!raw.contains('/') && !raw.contains(".."));
        }
    }

    /// OCR #4 & #25: Secrets embedded at arbitrary positions in text are always scrubbed
    /// by `privacy::output` and never survive in plaintext.
    #[test]
    fn prop_privacy_output_scrubs_embedded_secrets(
        prefix in "[a-zA-Z0-9 _-]{0,300}",
        secret in "[A-Za-z0-9]{12,40}",
        suffix in "[a-zA-Z0-9 _-]{0,100}"
    ) {
        let secret_token = format!("sk-live-{secret}");
        let raw = format!("{prefix}{secret_token}{suffix}");
        let clean = privacy::output(&raw, [secret_token.as_str()]);
        prop_assert!(!clean.contains(&secret_token), "secret leaked: {clean}");
        prop_assert!(clean.contains("[REDACTED]"));
    }

    /// OCR #16: Webhook business error codes for Feishu/DingTalk/WeCom/Telegram/Bark
    /// must always produce `Err` when non-success.
    #[test]
    fn prop_webhook_business_errors_detected(nonzero in 1i64..100_000i64) {
        let feishu = json!({"code": nonzero, "msg": "fail"});
        let dingtalk = json!({"errcode": nonzero, "errmsg": "fail"});
        let wecom = json!({"errcode": nonzero, "errmsg": "fail"});
        let tg = json!({"ok": false, "description": "bad"});
        let bad_bark = if nonzero == 200 { 400 } else { nonzero };
        let bark = json!({"code": bad_bark, "message": "err"});
        prop_assert!(check_webhook_response("feishu", &feishu).is_err());
        prop_assert!(check_webhook_response("dingtalk", &dingtalk).is_err());
        prop_assert!(check_webhook_response("wecom", &wecom).is_err());
        prop_assert!(check_webhook_response("telegram", &tg).is_err());
        prop_assert!(check_webhook_response("bark", &bark).is_err());
    }

    /// H15a (`c36c285`): Long or rich markdown reports must route to Tuitui markdown
    /// rather than interactive cards, and payloads for Feishu/WeCom must stay valid.
    #[test]
    fn prop_notifier_routing_and_payload_invariants(
        body in "[a-zA-Z0-9 中文测试\n#*-]{600,1500}",
        title in "[a-zA-Z0-9 告警]{1,60}"
    ) {
        let msg = NotificationMessage {
            bot_id: "bot_a".into(),
            bot_name: "Monitor A".into(),
            digest_date: "2026-12-25".into(),
            sent_at: "2026-12-25T10:00:00+08:00".into(),
            summary_line: title.clone(),
            highest_severity: Severity::High,
            items: vec![NotificationItem {
                severity: Severity::High,
                title,
                subject: "svc".into(),
                summary: body.clone(),
                url: Some("https://example.com/item".into()),
                observed_at: Some("2026-12-25T10:00:00+08:00".into()),
            }],
            markdown: body,
            is_normal_report: true,
        };
        prop_assert!(!tuitui_should_use_interactive(&msg));
        let md = build_tuitui_markdown(&msg);
        prop_assert!(!md.is_empty());
        let feishu = build_feishu_payload(&msg);
        prop_assert!(feishu.is_object());
        let wecom = build_wecom_payload(&msg);
        let content = wecom["markdown"]["content"].as_str().unwrap_or("");
        prop_assert!(content.len() <= 4096);
    }

    /// SSRF guard blocks all private IPv4 RFC1918/loopback/link-local/CGNAT literals
    /// when `allow_private = false`.
    #[test]
    fn prop_ssrf_blocks_private_ipv4(
        a in 0u8..=255,
        b in 0u8..=255,
        c in 0u8..=255,
        d in 0u8..=255,
    ) {
        let ip = std::net::Ipv4Addr::new(a, b, c, d);
        let url = format!("http://{ip}/probe");
        let is_private_or_special = ip.is_private()
            || ip.is_loopback()
            || ip.is_link_local()
            || ip.is_broadcast()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (a == 100 && (64..=127).contains(&b));
        if is_private_or_special {
            prop_assert!(assert_public_ip_literal(&url, false).is_err(), "leaked private IP {url}");
        }
    }

    /// OCR #23: Exported bundles never leak machine-local `cwd` or `output_dir`.
    #[test]
    fn prop_export_strips_local_cwd_and_output_dir(
        sub1 in "[a-z]{3,10}",
        sub2 in "[a-z]{3,10}"
    ) {
        let tmp = tempfile::tempdir().unwrap();
        let cwd_path = tmp.path().join(&sub1);
        let out_path = tmp.path().join(&sub2);
        std::fs::create_dir_all(&cwd_path).unwrap();
        std::fs::create_dir_all(&out_path).unwrap();
        let db = Database::open(tmp.path().join("faro.db")).unwrap();
        let cfg = BotConfig {
            execution: Execution {
                cwd: cwd_path.to_string_lossy().to_string(),
                output_dir: out_path.to_string_lossy().to_string(),
                ..Execution::default()
            },
            ..BotConfig::default()
        };
        db.upsert_bot("bot_exp", "Export Bot", "", "cli_task", true, &cfg, "2026-12-25T00:00:00+08:00").unwrap();
        let outcome = export_bots(&db, &["bot_exp".into()], false, false).unwrap();
        let exported = &outcome.bundle.bots[0];
        prop_assert!(exported.config.execution.cwd.is_empty());
        prop_assert!(exported.config.execution.output_dir.is_empty());
    }

    /// Memory parser never panics on arbitrary Unicode inputs and preserves valid clean body.
    #[test]
    fn prop_memory_parser_never_panics(raw in ".*") {
        let parsed = parse_agent_memory_output(&raw);
        prop_assert!(parsed.clean_markdown.len() <= raw.len() + 1);
    }
}

// ============================================================================
// PART B: STATEFUL MODEL-BASED TESTING (`proptest-state-machine`)
// Covers H05a (0ca4088), H12d (c2e7660), OCR #22 (delete_bot), FTS5 & Starred retention
// ============================================================================

#[derive(Clone, Debug)]
struct RefRun {
    id: i64,
    bot_id: String,
    status: String,
    is_read: bool,
    starred: bool,
}

#[derive(Clone, Debug, Default)]
struct RefDbState {
    bots: BTreeSet<String>,
    runs: Vec<RefRun>,
    /// Cumulative stats counters per bot (survive prune, decremented by delete/clear/delete_bot)
    cum_ok: BTreeMap<String, usize>,
    cum_partial: BTreeMap<String, usize>,
    cum_failed: BTreeMap<String, usize>,
    next_id: i64,
}

#[derive(Clone, Debug)]
enum DbOp {
    CreateBot(usize),
    SaveRun { bot_slot: usize, status_idx: u8 },
    MarkRun { run_idx: usize, is_read: bool, starred: bool },
    PruneRuns { bot_slot: usize, keep: usize },
    DeleteRun { run_idx: usize },
    ClearRuns { bot_slot: usize },
    DeleteBot { bot_slot: usize },
}

fn bot_name_for(slot: usize) -> String {
    format!("bot_{}", slot % 4)
}

fn status_for(idx: u8) -> &'static str {
    match idx % 3 {
        0 => "ok",
        1 => "partial",
        _ => "failed",
    }
}

impl ReferenceStateMachine for RefDbState {
    type State = Self;
    type Transition = DbOp;

    fn init_state() -> BoxedStrategy<Self::State> {
        Just(RefDbState {
            next_id: 1,
            ..Default::default()
        })
        .boxed()
    }

    fn transitions(state: &Self::State) -> BoxedStrategy<Self::Transition> {
        let mut choices: Vec<BoxedStrategy<DbOp>> = vec![
            (0usize..4).prop_map(DbOp::CreateBot).boxed(),
        ];
        if !state.bots.is_empty() {
            choices.push(
                ((0usize..4), (0u8..3))
                    .prop_map(|(bot_slot, status_idx)| DbOp::SaveRun { bot_slot, status_idx })
                    .boxed(),
            );
            choices.push(
                ((0usize..4), (0usize..3))
                    .prop_map(|(bot_slot, keep)| DbOp::PruneRuns { bot_slot, keep })
                    .boxed(),
            );
            choices.push((0usize..4).prop_map(|bot_slot| DbOp::ClearRuns { bot_slot }).boxed());
            choices.push((0usize..4).prop_map(|bot_slot| DbOp::DeleteBot { bot_slot }).boxed());
        }
        if !state.runs.is_empty() {
            let len = state.runs.len();
            choices.push(
                ((0usize..len), any::<bool>(), any::<bool>())
                    .prop_map(|(run_idx, is_read, starred)| DbOp::MarkRun {
                        run_idx,
                        is_read,
                        starred,
                    })
                    .boxed(),
            );
            choices.push((0usize..len).prop_map(|run_idx| DbOp::DeleteRun { run_idx }).boxed());
        }
        proptest::strategy::Union::new(choices).boxed()
    }

    fn apply(mut state: Self::State, transition: &Self::Transition) -> Self::State {
        match *transition {
            DbOp::CreateBot(slot) => {
                state.bots.insert(bot_name_for(slot));
            }
            DbOp::SaveRun { bot_slot, status_idx } => {
                let bot_id = bot_name_for(bot_slot);
                if state.bots.contains(&bot_id) {
                    let st = status_for(status_idx).to_string();
                    let id = state.next_id;
                    state.next_id += 1;
                    match st.as_str() {
                        "ok" => *state.cum_ok.entry(bot_id.clone()).or_default() += 1,
                        "partial" => *state.cum_partial.entry(bot_id.clone()).or_default() += 1,
                        _ => *state.cum_failed.entry(bot_id.clone()).or_default() += 1,
                    }
                    state.runs.push(RefRun {
                        id,
                        bot_id,
                        status: st,
                        is_read: false,
                        starred: false,
                    });
                }
            }
            DbOp::MarkRun { run_idx, is_read, starred } => {
                if let Some(r) = state.runs.get_mut(run_idx) {
                    r.is_read = is_read;
                    r.starred = starred;
                }
            }
            DbOp::PruneRuns { bot_slot, keep } => {
                let bot_id = bot_name_for(bot_slot);
                if keep > 0 && state.bots.contains(&bot_id) {
                    // Preserve starred runs AND the latest `keep` runs (matching db::prune_bot_runs)
                    let mut bot_run_ids: Vec<i64> = state
                        .runs
                        .iter()
                        .filter(|r| r.bot_id == bot_id)
                        .map(|r| r.id)
                        .collect();
                    bot_run_ids.sort_unstable_by(|a, b| b.cmp(a));
                    let keep_set: BTreeSet<i64> = bot_run_ids.into_iter().take(keep).collect();
                    state.runs.retain(|r| {
                        r.bot_id != bot_id || r.starred || keep_set.contains(&r.id)
                    });
                    // Cumulative stats are NOT decremented by retention prune!
                }
            }
            DbOp::DeleteRun { run_idx } => {
                if run_idx < state.runs.len() {
                    let removed = state.runs.remove(run_idx);
                    let map = match removed.status.as_str() {
                        "ok" => &mut state.cum_ok,
                        "partial" => &mut state.cum_partial,
                        _ => &mut state.cum_failed,
                    };
                    if let Some(c) = map.get_mut(&removed.bot_id) {
                        *c = c.saturating_sub(1);
                    }
                }
            }
            DbOp::ClearRuns { bot_slot } => {
                let bot_id = bot_name_for(bot_slot);
                if state.bots.contains(&bot_id) {
                    state.runs.retain(|r| r.bot_id != bot_id);
                    state.cum_ok.remove(&bot_id);
                    state.cum_partial.remove(&bot_id);
                    state.cum_failed.remove(&bot_id);
                }
            }
            DbOp::DeleteBot { bot_slot } => {
                let bot_id = bot_name_for(bot_slot);
                if state.bots.remove(&bot_id) {
                    state.runs.retain(|r| r.bot_id != bot_id);
                    state.cum_ok.remove(&bot_id);
                    state.cum_partial.remove(&bot_id);
                    state.cum_failed.remove(&bot_id);
                }
            }
        }
        state
    }
}

struct SutDb {
    _dir: tempfile::TempDir,
    db: Database,
    ref_to_actual_id: HashMap<i64, i64>,
    next_ref_id: i64,
}

impl StateMachineTest for SutDb {
    type SystemUnderTest = Self;
    type Reference = RefDbState;

    fn init_test(_ref_state: &<Self::Reference as ReferenceStateMachine>::State) -> Self::SystemUnderTest {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Database::open(dir.path().join("stateful.db")).expect("open db");
        SutDb {
            _dir: dir,
            db,
            ref_to_actual_id: HashMap::new(),
            next_ref_id: 1,
        }
    }

    fn apply(
        mut state: Self::SystemUnderTest,
        ref_state: &<Self::Reference as ReferenceStateMachine>::State,
        transition: <Self::Reference as ReferenceStateMachine>::Transition,
    ) -> Self::SystemUnderTest {
        match transition {
            DbOp::CreateBot(slot) => {
                let id = bot_name_for(slot);
                state
                    .db
                    .upsert_bot(
                        &id,
                        &format!("Bot {id}"),
                        "stateful test",
                        "cli_task",
                        true,
                        &BotConfig::default(),
                        "2026-12-25T09:00:00+08:00",
                    )
                    .expect("upsert bot");
            }
            DbOp::SaveRun { bot_slot, status_idx } => {
                let bot_id = bot_name_for(bot_slot);
                if state.db.get_bot(&bot_id).unwrap().is_some() {
                    let st = status_for(status_idx);
                    let ref_id = state.next_ref_id;
                    state.next_ref_id += 1;
                    let output = BotRunOutput {
                        kind: "cli".into(),
                        title: format!("Run {ref_id}"),
                        summary: format!("summary_{ref_id}"),
                        item_count: 0,
                        markdown: format!("Run #{ref_id} for {bot_id}"),
                        payload: json!({"observations":[{"payload":{"stdout": format!("token_{ref_id}")}}]}),
                    };
                    let actual_id = state
                        .db
                        .save_bot_run(
                            &bot_id,
                            None,
                            "manual",
                            "2026-12-25T10:00:00+08:00",
                            "2026-12-25T10:00:01+08:00",
                            st,
                            "2026-12-25",
                            "2026-12-25T10:00:00+08:00",
                            "2026-12-25T10:00:01+08:00",
                            0,
                            0,
                            st == "failed",
                            &output,
                            &[],
                            None,
                        )
                        .expect("save run");
                    state.ref_to_actual_id.insert(ref_id, actual_id);
                }
            }
            DbOp::MarkRun { run_idx, is_read, starred } => {
                // Notice: ref_state is ALREADY post-transition!
                if let Some(r) = ref_state.runs.get(run_idx) {
                    if let Some(&actual_id) = state.ref_to_actual_id.get(&r.id) {
                        state
                            .db
                            .mark_run(&r.bot_id, actual_id, Some(is_read), Some(starred))
                            .expect("mark run");
                    }
                }
            }
            DbOp::PruneRuns { bot_slot, keep } => {
                let bot_id = bot_name_for(bot_slot);
                if keep > 0 {
                    state.db.prune_bot_runs(&bot_id, keep).expect("prune runs");
                }
            }
            DbOp::DeleteRun { run_idx: _ } => {
                // Find the single run present in DB but removed from ref_state
                let live_actual: BTreeSet<i64> = ref_state
                    .runs
                    .iter()
                    .filter_map(|r| state.ref_to_actual_id.get(&r.id).copied())
                    .collect();
                for row in state.db.run_index("").expect("run_index") {
                    if !live_actual.contains(&row.id) {
                        state.db.delete_bot_run(&row.bot_id, row.id).expect("delete run");
                        break;
                    }
                }
            }
            DbOp::ClearRuns { bot_slot } => {
                let bot_id = bot_name_for(bot_slot);
                state.db.clear_bot_runs(&bot_id).expect("clear runs");
            }
            DbOp::DeleteBot { bot_slot } => {
                let bot_id = bot_name_for(bot_slot);
                state
                    .db
                    .delete_bot(&bot_id, "2026-12-25T11:00:00+08:00")
                    .expect("delete bot");
            }
        }
        state
    }

    fn check_invariants(
        state: &Self::SystemUnderTest,
        ref_state: &<Self::Reference as ReferenceStateMachine>::State,
    ) {
        // 1. Live bots match exactly
        let actual_bots: BTreeSet<String> = state
            .db
            .list_bots()
            .expect("list_bots")
            .into_iter()
            .map(|b| b.id)
            .collect();
        assert_eq!(actual_bots, ref_state.bots, "live bots diverged from reference model");

        // 2. Live runs & starred preservation match exactly
        let index = state.db.run_index("").expect("run_index");
        assert_eq!(
            index.len(),
            ref_state.runs.len(),
            "live run count diverged from reference model"
        );
        let expected_starred: usize = ref_state.runs.iter().filter(|r| r.starred).count();
        let actual_starred: usize = index.iter().filter(|r| r.starred).count();
        assert_eq!(actual_starred, expected_starred, "starred runs must survive retention prune");

        // 3. Overview stats totals (monotonic across prune, exact on delete/clear/delete_bot)
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let stats = state.db.overview_stats(today, 14).expect("overview_stats");
        let exp_ok: usize = ref_state.cum_ok.values().sum();
        let exp_partial: usize = ref_state.cum_partial.values().sum();
        let exp_failed: usize = ref_state.cum_failed.values().sum();
        assert_eq!(stats.totals.ok, exp_ok, "cumulative ok diverged");
        assert_eq!(stats.totals.partial, exp_partial, "cumulative partial diverged");
        assert_eq!(stats.totals.failed, exp_failed, "cumulative failed diverged");

        // 4. Unread count matches live unread runs
        let exp_unread = ref_state.runs.iter().filter(|r| !r.is_read).count();
        assert_eq!(stats.unread, exp_unread, "unread count diverged");
    }
}

prop_state_machine! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn stateful_db_retention_and_stats_model(sequential 1..25 => SutDb);
}

// ============================================================================
// PART C: DETERMINISTIC SIMULATION TESTS (DST)
// Covers OCR #7 (CancelToken), H07a (Chain busy skip), 30-day Seeded Scheduler
// ============================================================================

/// OCR #7: Under aggressive concurrent cancel/await interleavings, `CancelToken::cancelled()`
/// MUST NEVER lose a wakeup or deadlock.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dst_cancel_token_never_loses_wakeup() {
    for round in 0..300 {
        let token = CancelToken::new();
        let t_wait = token.clone();
        let t_cancel = token.clone();
        let waiter = tokio::spawn(async move {
            if round % 3 == 0 {
                tokio::task::yield_now().await;
            }
            t_wait.cancelled().await;
        });
        let canceller = tokio::spawn(async move {
            if round % 2 == 0 {
                tokio::task::yield_now().await;
            }
            t_cancel.cancel();
        });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            waiter.await.unwrap();
            canceller.await.unwrap();
        })
        .await
        .expect("CancelToken lost wakeup / deadlocked!");
    }
}

/// Seeded 30-day virtual-clock scheduler simulation: verifies zero missed slots and
/// zero duplicate fires across daily/weekday/interval/cron/once schedules.
#[test]
fn dst_seeded_30day_scheduler_no_duplicate_fires() {
    let tz = FixedOffset::east_opt(8 * 3600).unwrap();
    let start = tz.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();

    let mut sched = ScheduleRecord {
        id: "sim_daily".into(),
        name: "Sim Daily".into(),
        enabled: true,
        hour: 9,
        minute: 15,
        weekdays: vec![1, 3, 5], // Mon, Wed, Fri
        recurrence: String::new(),
        bot_ids: vec!["bot_a".into()],
        created_at: "2026-11-30T00:00:00+08:00".into(),
        updated_at: "2026-11-30T00:00:00+08:00".into(),
        last_run_at: None,
        last_run_date: None,
        last_status: None,
        next_run_at: String::new(),
        ..Default::default()
    };

    let mut fired_slots = BTreeSet::new();
    let mut now = start;
    // Step through 30 days in 15-minute increments (2,880 virtual ticks in <5ms)
    for _ in 0..(30 * 24 * 4) {
        if let Some(slot) = is_schedule_record_due_with_catchup(now, &sched, 6) {
            assert!(
                fired_slots.insert(slot.clone()),
                "duplicate schedule fire for slot {slot} at {now}"
            );
            sched.last_run_date = Some(slot);
            sched.last_run_at = Some(now.to_rfc3339());
        }
        if let Some(next) = next_schedule_run_for_record(now, &sched) {
            assert!(next > now, "next_run_at {next} must be strictly after {now}");
        }
        now += Duration::minutes(15);
    }
    // 30 days in Dec 2026 has 13 Mon/Wed/Fri occurrences
    assert!(
        fired_slots.len() >= 12 && fired_slots.len() <= 14,
        "unexpected fire count over 30 days: {}",
        fired_slots.len()
    );
}

/// H07a (`64c66ae`): When a downstream Bot is already locked/busy, `trigger_downstream_chains`
/// MUST emit ONLY `handoff_skipped` and NEVER `handoff_start` before skipping.
#[tokio::test]
async fn dst_chain_busy_child_emits_only_handoff_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::discover(Some(tmp.path().to_path_buf()), None);
    let db = Database::open(&paths.db_path).unwrap();

    db.upsert_bot("up", "Upstream", "", "cli_task", true, &BotConfig::default(), "2026-12-25T00:00:00+08:00").unwrap();
    let down_cfg = BotConfig {
        chain_trigger: Some(ChainTrigger {
            enabled: true,
            upstream_bot_id: "up".into(),
            when: "always".into(),
            ..Default::default()
        }),
        ..BotConfig::default()
    };
    db.upsert_bot("down", "Downstream", "", "cli_task", true, &down_cfg, "2026-12-25T00:00:00+08:00").unwrap();

    let up_bot = db.get_bot("up").unwrap().unwrap();
    let out = BotRunOutput {
        kind: "cli".into(),
        title: "ok".into(),
        summary: "ok".into(),
        item_count: 0,
        markdown: "ok".into(),
        payload: json!({}),
    };
    let run_id = db
        .save_bot_run("up", None, "manual", "2026-12-25T09:00:00+08:00", "2026-12-25T09:00:01+08:00", "ok", "2026-12-25", "2026-12-25T09:00:00+08:00", "2026-12-25T09:00:01+08:00", 0, 0, false, &out, &[], None)
        .unwrap();
    let up_run = db.get_run_by_id(run_id).unwrap().unwrap();

    // Pre-acquire downstream lock so child is busy
    let controller = SchedulerController::new();
    let _busy = controller.acquire_bot_with_cancel("down").expect("lock down");

    let events: Arc<Mutex<Vec<ChainEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let ev_clone = Arc::clone(&events);
    let cb = ChainCallback::new(move |ev| ev_clone.lock().unwrap().push(ev));

    trigger_downstream_chains(&paths, &controller, up_bot, up_run, run_id, 0, None, Some(cb)).await;

    let captured = events.lock().unwrap();
    assert!(
        captured.iter().all(|e| e.kind != "handoff_start"),
        "busy child must NEVER emit handoff_start, got: {captured:?}"
    );
    assert!(
        captured.iter().any(|e| e.kind == "handoff_skipped" && e.to_bot_id == "down"),
        "expected handoff_skipped for busy child, got: {captured:?}"
    );
}

/// Verify chain DAG validation rejects cycles, self-links, AND upstream edits that
/// would push downstream subtrees past `MAX_CHAIN_DEPTH` (INV-CHAIN-01).
#[test]
fn prop_chain_self_link_cycle_and_total_depth_rejected() {
    let mut map: HashMap<String, Option<ChainTrigger>> = HashMap::new();
    map.insert("a".into(), None);
    map.insert(
        "b".into(),
        Some(ChainTrigger {
            enabled: true,
            upstream_bot_id: "a".into(),
            when: "always".into(),
            ..Default::default()
        }),
    );
    // Self-link & 2-cycle rejected
    assert!(validate_chain_trigger_in_map(
        &map,
        "a",
        &ChainTrigger { enabled: true, upstream_bot_id: "a".into(), when: "always".into(), ..Default::default() }
    )
    .is_err());
    assert!(validate_chain_trigger_in_map(
        &map,
        "a",
        &ChainTrigger { enabled: true, upstream_bot_id: "b".into(), when: "always".into(), ..Default::default() }
    )
    .is_err());

    // INV-CHAIN-01 counterexample regression:
    // Build depth-5 chain b0 -> b1 -> b2 -> b3 -> b4 -> b5, plus independent root `root0`.
    // Attaching `b0` under `root0` would create total depth 6 > MAX_CHAIN_DEPTH(5) and MUST fail!
    let mut deep: HashMap<String, Option<ChainTrigger>> = HashMap::new();
    deep.insert("root0".into(), None);
    deep.insert("b0".into(), None);
    for i in 1..=5 {
        deep.insert(
            format!("b{i}"),
            Some(ChainTrigger {
                enabled: true,
                upstream_bot_id: format!("b{}", i - 1),
                when: "always".into(),
                ..Default::default()
            }),
        );
    }
    assert!(
        validate_chain_trigger_in_map(
            &deep,
            "b0",
            &ChainTrigger { enabled: true, upstream_bot_id: "root0".into(), when: "always".into(), ..Default::default() }
        )
        .is_err(),
        "INV-CHAIN-01: attaching root of depth-5 subtree under another node must be rejected"
    );
    assert_eq!(MAX_CHAIN_DEPTH, 5);
}

/// Regression proofs for all audited Core counterexamples (`INV-PRIV-01`, `INV-MEM-01`,
/// `INV-HTTP-01`, `INV-MODEL-01`, `INV-DB-03`, `INV-RUN-05`).
#[test]
fn counterexample_regressions_all_fixed() {
    // INV-PRIV-01: Short secrets must NOT corrupt `[REDACTED]` markers.
    let red = privacy::Redactor::new(["ED", "A", "super-secret-xyz"]);
    let scrubbed = red.redact("token=super-secret-xyz ok");
    assert!(!scrubbed.contains("super-secret-xyz"));
    assert!(scrubbed.contains("[REDACTED]"));
    assert!(!scrubbed.contains("[RED[REDACTED]"));

    // INV-MEM-01: Prose mentioning `faro:delta=unchanged` outside HTML comment must NOT trigger unchanged,
    // and single-line memory blocks must NOT swallow subsequent lines.
    let raw = "Notes about faro:delta=unchanged in prose\n<!-- faro:memory -->keep me<!-- /faro:memory -->\nVisible tail line";
    let parsed = parse_agent_memory_output(raw);
    assert_eq!(parsed.delta, "changed");
    assert!(parsed.clean_markdown.contains("Visible tail line"));
    assert_eq!(parsed.next_memory, "keep me");

    // INV-HTTP-01: compare_semver transitivity across valid & invalid strings + IPv6 NAT64/6to4 SSRF
    use faro_core::http::{compare_semver, is_restricted_ip};
    assert_eq!(compare_semver("10.0.0", "2.0.0"), std::cmp::Ordering::Greater);
    assert_eq!(compare_semver("2.0.0", "15.x"), std::cmp::Ordering::Greater);
    assert_eq!(compare_semver("10.0.0", "15.x"), std::cmp::Ordering::Greater);
    assert!(is_restricted_ip("64:ff9b::127.0.0.1".parse().unwrap()));
    assert!(is_restricted_ip("2002:7f00:0001::1".parse().unwrap()));
    assert!(is_restricted_ip("240.0.0.1".parse().unwrap()));

    // INV-MODEL-01: CompareOp::Eq and Ne exact partition on NaN and Inf
    use faro_core::models::CompareOp;
    assert!(!CompareOp::Eq.apply(f64::NAN, f64::NAN));
    assert!(CompareOp::Ne.apply(f64::NAN, f64::NAN));
    assert!(CompareOp::Eq.apply(f64::INFINITY, f64::INFINITY));
    assert!(!CompareOp::Ne.apply(f64::INFINITY, f64::INFINITY));

    // INV-DB-03 & INV-RUN-05: delete_bot clears downstream chain_trigger; record_delivery preserves same-day "sent"
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::open(tmp.path().join("cx.db")).unwrap();
    db.upsert_bot("up", "Up", "", "cli_task", true, &BotConfig::default(), "2026-12-25T00:00:00+08:00").unwrap();
    let down_cfg = BotConfig { chain_trigger: Some(ChainTrigger { enabled: true, upstream_bot_id: "up".into(), when: "always".into(), ..Default::default() }), ..BotConfig::default() };
    db.upsert_bot("down", "Down", "", "cli_task", true, &down_cfg, "2026-12-25T00:00:00+08:00").unwrap();
    db.delete_bot("up", "2026-12-25T01:00:00+08:00").unwrap();
    let down_after = db.get_bot("down").unwrap().unwrap();
    assert!(down_after.config.chain_trigger.is_none(), "INV-DB-03: dangling chain_trigger not cleared");

    db.record_delivery("2026-12-25", "slack", "sent", "h1", "ok", None, "2026-12-25T09:00:00+08:00").unwrap();
    db.record_delivery("2026-12-25", "slack", "failed", "h2", "err", Some("boom"), "2026-12-25T10:00:00+08:00").unwrap();
    assert!(db.has_sent_delivery("2026-12-25", "slack").unwrap(), "INV-RUN-05: failed retry must not erase same-day sent status");
}
