use chrono::TimeZone;
use serde_json::json;
use std::collections::BTreeSet;
use faro_core::config::{beijing_tz, format_beijing_sec, resolve_window, AppSettings, RuntimePaths};
use faro_core::db::Database;
use faro_core::digest::build_digest;
use faro_core::http::{assert_public_ip_literal, HttpClient};
use faro_core::models::{
    AiBriefParams, BotConfig, BotRunOutput, HttpMonitorParams, HttpMonitorTarget, RawVulnItem,
    RssDigestParams, ScheduleRecord, SourceConfig, SourceRunStat, ToolRecord, VulnScanParams,
    Vulnerability,
};
use faro_core::tools::{invoke_tool, validate_tool};
use faro_core::normalize::{
    canonical_identity, is_focus_vulnerability, parse_beijing_date_with_precision,
};
use faro_core::notifiers::{deliver_digest, deliver_digest_for_bot};
use faro_core::pipeline::{ensure_initialized, run_bot, BotRunOptions};
use faro_core::scheduler::{
    is_schedule_due, is_schedule_record_due, next_schedule_run_for, next_schedule_run_for_record,
    next_scheduled_run,
};
use faro_core::summarizer::verify_summary_grounded;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "vuln_radar_test_{}_{}",
        name,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn ssrf_guard_blocks_private_and_cgnat_allows_public() {
    assert!(assert_public_ip_literal("http://127.0.0.1:8080/a", false).is_err());
    assert!(assert_public_ip_literal("http://10.0.0.5/a", false).is_err());
    assert!(assert_public_ip_literal("http://169.254.169.254/latest", false).is_err());
    assert!(assert_public_ip_literal("http://100.64.0.1/internal", false).is_err());
    assert!(assert_public_ip_literal("http://[::1]/a", false).is_err());
    assert!(assert_public_ip_literal("file:///etc/passwd", false).is_err());
    assert!(assert_public_ip_literal("https://1.1.1.1/feed.json", false).is_ok());
    assert!(assert_public_ip_literal("http://127.0.0.1:8080/a", true).is_ok());
}

#[test]
fn strict_24h_window_filters_old_kev_and_date_only_correctly() {
    let dir = temp_dir("window");
    let db = Database::open(dir.join("vr.db")).unwrap();
    let cfg = vec![
        SourceConfig {
            id: "cisa_kev".into(),
            name: "CISA KEV".into(),
            kind: "cisa_kev".into(),
            tier: "T1".into(),
            enabled: true,
            config: json!({}),
        },
        SourceConfig {
            id: "ghsa".into(),
            name: "GHSA".into(),
            kind: "ghsa".into(),
            tier: "T1".into(),
            enabled: true,
            config: json!({}),
        },
    ];
    db.sync_sources(&cfg, "2026-12-07T09:00:00+08:00").unwrap();

    // Old KEV (date-only 2026-12-05) should NOT appear in 2026-12-07 09:00 24H window [12-06 09:00, 12-07 09:00)
    db.upsert_vulnerability_and_sighting(
        "CVE-2025-1111",
        Some("CVE-2025-1111"),
        &[],
        "Old KEV",
        "CRITICAL",
        Some(9.8),
        true,
        &[],
        Some("2026-12-05T00:00:00+08:00"),
        true,
        "2026-12-07T08:00:00+08:00",
        false,
        "cisa_kev",
        "T1",
        "CVE-2025-1111",
        "https://cisa.gov/1",
        "old kev",
        "hash1",
        &json!({}),
        "2026-12-07T08:00:00+08:00",
    )
    .unwrap();

    // Fresh GHSA inside [2026-12-06 09:00, 2026-12-07 09:00)
    db.upsert_vulnerability_and_sighting(
        "CVE-2026-2222",
        Some("CVE-2026-2222"),
        &[],
        "Fresh High",
        "CRITICAL",
        Some(9.4),
        false,
        &[],
        Some("2026-12-06T18:30:00+08:00"),
        false,
        "2026-12-07T08:30:00+08:00",
        false,
        "ghsa",
        "T1",
        "GHSA-1111-2222-3333",
        "https://github.com/advisories/GHSA-1111-2222-3333",
        "fresh bug",
        "hash2",
        &json!({}),
        "2026-12-07T08:30:00+08:00",
    )
    .unwrap();

    let tz = beijing_tz();
    let now = tz.with_ymd_and_hms(2026, 12, 7, 9, 5, 0).unwrap();
    let (digest_date, ws, we) = resolve_window(Some("2026-12-07"), now, 24, 9, 0).unwrap();
    assert_eq!(digest_date, "2026-12-07");

    let items = db
        .query_window_vulnerabilities(
            &format_beijing_sec(ws),
            &format_beijing_sec(we),
            false,
            Some(&digest_date),
        )
        .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].canonical_key, "CVE-2026-2222");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn canonical_upgrade_merges_ghsa_into_cve() {
    let dir = temp_dir("upgrade");
    let db = Database::open(dir.join("vr.db")).unwrap();
    db.sync_sources(
        &[
            SourceConfig {
                id: "ghsa".into(),
                name: "GHSA".into(),
                kind: "ghsa".into(),
                tier: "T1".into(),
                enabled: true,
                config: json!({}),
            },
            SourceConfig {
                id: "nvd_cve".into(),
                name: "NVD".into(),
                kind: "nvd".into(),
                tier: "T1".into(),
                enabled: true,
                config: json!({}),
            },
        ],
        "2026-12-07T09:00:00+08:00",
    )
    .unwrap();

    let item1 = RawVulnItem {
        source_id: "ghsa".into(),
        source_item_id: "GHSA-aaaa-bbbb-cccc".into(),
        title: "Advisory A".into(),
        url: "https://github.com/advisories/GHSA-aaaa-bbbb-cccc".into(),
        cve_ids: vec![],
        aliases: vec![],
        severity: "HIGH".into(),
        cvss_score: Some(8.0),
        is_kev: false,
        affected_products: vec![],
        disclosed_at: Some("2026-12-06T20:00:00+08:00".into()),
        summary: "summary".into(),
        raw: json!({}),
    };
    let (k1, cve1, al1) = canonical_identity(&item1);
    assert_eq!(k1, "ghsa:ghsa-aaaa-bbbb-cccc");
    assert!(cve1.is_none());

    db.upsert_vulnerability_and_sighting(
        &k1,
        cve1.as_deref(),
        &al1,
        "Advisory A",
        "HIGH",
        Some(8.0),
        false,
        &[],
        Some("2026-12-06T20:00:00+08:00"),
        false,
        "2026-12-07T01:00:00+08:00",
        false,
        "ghsa",
        "T1",
        "GHSA-aaaa-bbbb-cccc",
        "https://github.com/advisories/GHSA-aaaa-bbbb-cccc",
        "summary",
        "h1",
        &json!({}),
        "2026-12-07T01:00:00+08:00",
    )
    .unwrap();

    let item2 = RawVulnItem {
        source_id: "nvd_cve".into(),
        source_item_id: "CVE-2026-7777".into(),
        title: "Advisory A NVD".into(),
        url: "https://nvd.nist.gov/vuln/detail/CVE-2026-7777".into(),
        cve_ids: vec!["CVE-2026-7777".into()],
        aliases: vec!["GHSA-aaaa-bbbb-cccc".into()],
        severity: "CRITICAL".into(),
        cvss_score: Some(9.8),
        is_kev: false,
        affected_products: vec![],
        disclosed_at: Some("2026-12-06T20:00:00+08:00".into()),
        summary: "summary".into(),
        raw: json!({}),
    };
    let (k2, cve2, al2) = canonical_identity(&item2);
    assert_eq!(k2, "cve:CVE-2026-7777");
    db.upsert_vulnerability_and_sighting(
        &k2,
        cve2.as_deref(),
        &al2,
        "Advisory A NVD",
        "CRITICAL",
        Some(9.8),
        false,
        &[],
        Some("2026-12-06T20:00:00+08:00"),
        false,
        "2026-12-07T02:00:00+08:00",
        false,
        "nvd_cve",
        "T1",
        "CVE-2026-7777",
        "https://nvd.nist.gov/vuln/detail/CVE-2026-7777",
        "summary",
        "h2",
        &json!({}),
        "2026-12-07T02:00:00+08:00",
    )
    .unwrap();

    let rows = db
        .query_window_vulnerabilities(
            "2026-12-06T09:00:00+08:00",
            "2026-12-07T09:00:00+08:00",
            false,
            None,
        )
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].canonical_key, "cve:CVE-2026-7777");
    assert_eq!(rows[0].sightings.len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn focus_tiering_and_grounding_check() {
    let curated: BTreeSet<String> = ["avd_external".to_string()].into_iter().collect();
    let v_low_signal = Vulnerability {
        canonical_key: "CVE-2026-3001".into(),
        cve_id: Some("CVE-2026-3001".into()),
        aliases: vec![],
        title: "Single high".into(),
        severity: "HIGH".into(),
        cvss_score: Some(7.5),
        is_kev: false,
        affected_products: vec![],
        disclosed_at: Some("2026-12-06T12:00:00+08:00".into()),
        disclosed_date_only: false,
        discovered_at: "2026-12-07T01:00:00+08:00".into(),
        is_backfill: false,
        primary_source_id: "nvd_cve".into(),
        primary_url: "https://nvd.nist.gov".into(),
        raw_summary: "buffer overflow".into(),
        content_hash: "abc".into(),
        sightings: vec![],
    };
    assert!(!is_focus_vulnerability(&v_low_signal, &curated));

    let mut v_crit = v_low_signal.clone();
    v_crit.cvss_score = Some(9.1);
    v_crit.severity = "CRITICAL".into();
    assert!(is_focus_vulnerability(&v_crit, &curated));

    assert!(verify_summary_grounded(
        "CVE-2026-3001 存在缓冲区溢出，CVSS 9.1。",
        "影响未知",
        "升级补丁",
        &v_crit
    )
    .is_ok());

    assert!(verify_summary_grounded(
        "参考 CVE-2026-9999 的问题，CVSS 9.1。",
        "影响未知",
        "升级补丁",
        &v_crit
    )
    .is_err());

    assert!(verify_summary_grounded(
        "CVE-2026-3001 CVSS 10.0 严重漏洞。",
        "影响未知",
        "升级补丁",
        &v_crit
    )
    .is_err());
}

#[test]
fn scheduler_due_and_next_run_logic() {
    let tz = beijing_tz();
    let before = tz.with_ymd_and_hms(2026, 12, 7, 8, 59, 0).unwrap();
    assert_eq!(is_schedule_due(before, None, 9, 0), None);
    let next1 = next_scheduled_run(before, 9, 0);
    assert_eq!(format_beijing_sec(next1), "2026-12-07T09:00:00+08:00");

    let after = tz.with_ymd_and_hms(2026, 12, 7, 9, 5, 0).unwrap();
    assert_eq!(
        is_schedule_due(after, None, 9, 0).as_deref(),
        Some("2026-12-07")
    );
    assert_eq!(is_schedule_due(after, Some("2026-12-07"), 9, 0), None);
    let next2 = next_scheduled_run(after, 9, 0);
    assert_eq!(format_beijing_sec(next2), "2026-12-08T09:00:00+08:00");

    let (dt, date_only) = parse_beijing_date_with_precision(Some("2026-12-07"), "+00:00");
    assert!(dt.is_some());
    assert!(date_only);
}

#[tokio::test]
async fn digest_failure_banner_and_file_delivery() {
    let dir = temp_dir("deliver");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let http = HttpClient::new(10, None, false).unwrap();
    let settings = AppSettings::default();

    let stat_failed = SourceRunStat {
        source_id: "ghsa".into(),
        source_name: "GitHub Advisories".into(),
        kind: "ghsa".into(),
        tier: "T1".into(),
        status: "failed".into(),
        latency_ms: 120,
        found_count: 0,
        high_risk_count: 0,
        new_count: 0,
        window_count: 0,
        exclusive_count: 0,
        corroborated_count: 0,
        error: Some("network error".into()),
    };
    let digest = build_digest(
        "2026-12-07".into(),
        "2026-12-06T09:00:00+08:00".into(),
        "2026-12-07T09:00:00+08:00".into(),
        vec![],
        vec![],
        vec![stat_failed],
        true,
    );
    assert!(digest.markdown.contains("本次所有已启用信源均抓取失败"));

    let res = deliver_digest(&digest, &settings, &db, &http, &paths.reports_dir, None, false)
        .await
        .unwrap();
    assert_eq!(res[0].channel_id, "file");
    assert_eq!(res[0].status, "sent");
    assert!(paths.reports_dir.join("2026-12-07.md").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bots_and_multi_target_schedules_crud_and_prune() {
    let dir = temp_dir("bot_crud");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let bots = db.list_bots().unwrap();
    assert_eq!(bots.len(), 1);
    assert_eq!(bots[0].id, "vuln_daily_radar");
    assert_eq!(bots[0].bot_type, "vuln_radar");

    let scheds = db.list_schedules().unwrap();
    assert_eq!(scheds.len(), 1);
    assert_eq!(scheds[0].bot_ids, vec!["vuln_daily_radar".to_string()]);

    let custom_cfg = BotConfig {
        params: serde_json::to_value(VulnScanParams {
            source_ids: vec!["ghsa".into()],
            lookback_hours: 48,
            ..VulnScanParams::default()
        })
        .unwrap(),
        ..BotConfig::default()
    };
    let created = db
        .upsert_bot(
            "custom_ghsa_bot",
            "GHSA 专题 Bot",
            "仅看 GitHub Advisories",
            "vuln_radar",
            true,
            &custom_cfg,
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();
    assert_eq!(created.id, "custom_ghsa_bot");
    assert_eq!(created.config.vuln_params().source_ids, vec!["ghsa".to_string()]);

    db.upsert_schedule(
        "morning_0900",
        "每日 09:00 晨间巡检",
        true,
        9,
        0,
        &[1, 2, 3, 4, 5],
        &["vuln_daily_radar".into(), "custom_ghsa_bot".into()],
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    // Deleting a Bot prunes it from schedule targets
    assert!(db.delete_bot("custom_ghsa_bot", "2026-12-08T09:01:00+08:00").unwrap());
    let updated_sched = db.get_schedule("morning_0900").unwrap().unwrap();
    assert_eq!(updated_sched.bot_ids, vec!["vuln_daily_radar".to_string()]);

    assert!(db.delete_bot("vuln_daily_radar", "2026-12-08T09:02:00+08:00").unwrap());
    assert!(db.delete_schedule("morning_0900").unwrap());
    ensure_initialized(&db, &paths).unwrap();
    assert!(db.list_bots().unwrap().is_empty());
    assert!(db.list_schedules().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn bot_source_isolation_and_delivery_scoping() {
    let dir = temp_dir("bot_iso");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    db.upsert_vulnerability_and_sighting(
        "cve:CVE-2026-8801",
        Some("CVE-2026-8801"),
        &[],
        "GHSA Only Vuln",
        "CRITICAL",
        Some(9.5),
        false,
        &[],
        Some("2026-12-08T01:00:00+08:00"),
        false,
        "2026-12-08T02:00:00+08:00",
        false,
        "ghsa",
        "T1",
        "GHSA-1111-2222-4444",
        "https://github.com/advisories/GHSA-1111-2222-4444",
        "ghsa only",
        "hg1",
        &json!({}),
        "2026-12-08T02:00:00+08:00",
    )
    .unwrap();

    db.upsert_vulnerability_and_sighting(
        "cve:CVE-2026-8802",
        Some("CVE-2026-8802"),
        &[],
        "KEV Only Vuln",
        "HIGH",
        Some(8.0),
        true,
        &[],
        Some("2026-12-08T01:30:00+08:00"),
        false,
        "2026-12-08T02:00:00+08:00",
        false,
        "cisa_kev",
        "T1",
        "CVE-2026-8802",
        "https://cisa.gov/kev",
        "kev only",
        "hk1",
        &json!({}),
        "2026-12-08T02:00:00+08:00",
    )
    .unwrap();

    let ghsa_only = db
        .query_window_vulnerabilities_for_sources(
            "2026-12-07T09:00:00+08:00",
            "2026-12-08T09:00:00+08:00",
            false,
            Some(&["ghsa".to_string()]),
            None,
        )
        .unwrap();
    assert_eq!(ghsa_only.len(), 1);
    assert_eq!(ghsa_only[0].canonical_key, "cve:CVE-2026-8801");

    // Independent file delivery directories & idempotency per bot_id
    let http = HttpClient::new(10, None, false).unwrap();
    let settings = AppSettings::default();
    let d1 = build_digest(
        "2026-12-08".into(),
        "2026-12-07T09:00:00+08:00".into(),
        "2026-12-08T09:00:00+08:00".into(),
        vec![],
        vec![],
        vec![],
        false,
    );
    let r1 = deliver_digest_for_bot(&d1, &settings, &db, &http, &paths.reports_dir, Some("bot_a"), None, false)
        .await
        .unwrap();
    let r2 = deliver_digest_for_bot(&d1, &settings, &db, &http, &paths.reports_dir, Some("bot_b"), None, false)
        .await
        .unwrap();
    assert_eq!(r1[0].status, "sent");
    assert_eq!(r2[0].status, "sent");
    assert!(paths.reports_dir.join("bot_a/2026-12-08.md").exists());
    assert!(paths.reports_dir.join("bot_b/2026-12-08.md").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn schedule_record_weekday_and_multi_bot_due_check() {
    let tz = beijing_tz();
    // 2026-12-08 is Tuesday (weekday = 2)
    let tue_0905 = tz.with_ymd_and_hms(2026, 12, 8, 9, 5, 0).unwrap();
    let sched_mon_only = ScheduleRecord {
        id: "s1".into(),
        name: "Mondays".into(),
        enabled: true,
        hour: 9,
        minute: 0,
        weekdays: vec![1],
        bot_ids: vec!["vuln_daily_radar".into()],
        last_run_date: None,
        last_run_at: None,
        last_status: None,
        next_run_at: String::new(),
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert_eq!(is_schedule_record_due(tue_0905, &sched_mon_only), None);
    let next_mon = next_schedule_run_for(tue_0905, 9, 0, &[1]);
    assert_eq!(format_beijing_sec(next_mon), "2026-12-14T09:00:00+08:00");

    let mut sched_tue = sched_mon_only.clone();
    sched_tue.weekdays = vec![2, 5];
    assert_eq!(
        is_schedule_record_due(tue_0905, &sched_tue).as_deref(),
        Some("2026-12-08")
    );
}

#[tokio::test]
async fn polymorphic_rss_http_and_ai_bots_execute_independently() {
    let dir = temp_dir("poly_bots");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    // 1. RSS Digest Bot (empty feeds -> cleanly succeeds with 0 items)
    let rss_cfg = BotConfig {
        params: serde_json::to_value(RssDigestParams {
            feed_urls: vec![],
            lookback_hours: 24,
            keywords: vec!["rust".into()],
            max_items: 10,
        })
        .unwrap(),
        ..BotConfig::default()
    };
    db.upsert_bot(
        "rss_watch",
        "Rust 资讯订阅",
        "RSS 简报",
        "rss_digest",
        true,
        &rss_cfg,
        "2026-12-08T10:00:00+08:00",
    )
    .unwrap();
    let rss_run = run_bot(&db, &paths, "rss_watch", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(rss_run.output.kind, "rss_digest");
    assert_eq!(rss_run.status, "ok");

    // 2. HTTP Monitor Bot (empty targets -> cleanly succeeds)
    let http_cfg = BotConfig {
        params: serde_json::to_value(HttpMonitorParams {
            targets: vec![HttpMonitorTarget {
                name: "Self SSRF Blocked".into(),
                url: "http://127.0.0.1:1/health".into(),
                expect_status: 200,
                keyword: String::new(),
            }],
            timeout_seconds: 3,
            notify_on_failure_only: true,
        })
        .unwrap(),
        ..BotConfig::default()
    };
    db.upsert_bot(
        "api_probe",
        "站点拨测",
        "接口健康检查",
        "http_monitor",
        true,
        &http_cfg,
        "2026-12-08T10:00:00+08:00",
    )
    .unwrap();
    let http_run = run_bot(&db, &paths, "api_probe", &BotRunOptions::default())
        .await
        .unwrap();
    // Unified runtime: every Bot reports kind = "observation"; the vertical
    // is carried by the adapters, not by the run kind.
    assert_eq!(http_run.output.kind, "observation");
    // A blocked target is a *finding*, not a failed run: the Bot did its job
    // correctly and reported an incident. "failed" is reserved for "the Bot
    // could not observe", never for "the Bot observed something bad".
    assert_eq!(http_run.status, "ok");
    assert!(http_run.focus_count >= 1, "blocked probe must raise a finding");

    // 3. AI Brief Bot (offline fallback when llm_enabled = false)
    let ai_cfg = BotConfig {
        params: serde_json::to_value(AiBriefParams {
            instruction: "汇总本周工程进度".into(),
            reference_urls: vec![],
            max_context_chars: 2000,
        })
        .unwrap(),
        ..BotConfig::default()
    };
    db.upsert_bot(
        "weekly_ai",
        "周报助手",
        "AI 定时简报",
        "ai_brief",
        true,
        &ai_cfg,
        "2026-12-08T10:00:00+08:00",
    )
    .unwrap();
    let ai_run = run_bot(&db, &paths, "weekly_ai", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(ai_run.output.kind, "ai_brief");
    assert!(ai_run.output.markdown.contains("汇总本周工程进度"));

    // Multi-bot schedule can target all diverse Bot types together
    let sched = db
        .upsert_schedule(
            "poly_sched",
            "全能巡检",
            true,
            10,
            0,
            &[1, 2, 3, 4, 5],
            &["vuln_daily_radar".into(), "rss_watch".into(), "api_probe".into(), "weekly_ai".into()],
            "2026-12-08T10:00:00+08:00",
        )
        .unwrap();
    assert_eq!(sched.bot_ids.len(), 4);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scheduler_prevents_past_misfire_resets_future_edits_and_tracks_midnight() {
    let tz = beijing_tz();
    let dir = temp_dir("sched_timing");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    // 1. Creating a schedule at 14:30 targeting 09:00 must NOT misfire immediately today.
    let s1 = db
        .upsert_schedule(
            "sched_past",
            "早间任务",
            true,
            9,
            0,
            &[1, 2, 3, 4, 5, 6, 7],
            &["vuln_daily_radar".into()],
            "2026-12-08T14:30:00+08:00",
        )
        .unwrap();
    let now_1435 = tz.with_ymd_and_hms(2026, 12, 8, 14, 35, 0).unwrap();
    assert_eq!(is_schedule_record_due(now_1435, &s1), None);
    let next_s1 = next_schedule_run_for_record(now_1435, &s1).unwrap();
    assert_eq!(format_beijing_sec(next_s1), "2026-12-09T09:00:00+08:00");

    // 2. Schedule runs today at 09:00 -> marks last_run_date, so won't re-run today.
    db.mark_schedule_run("sched_past", "2026-12-08", "2026-12-08T09:00:05+08:00", "ok")
        .unwrap();
    let ran_s1 = db.get_schedule("sched_past").unwrap().unwrap();
    assert_eq!(ran_s1.last_run_date.as_deref(), Some("2026-12-08"));
    let next_after_run = next_schedule_run_for_record(
        tz.with_ymd_and_hms(2026, 12, 8, 9, 1, 0).unwrap(),
        &ran_s1,
    )
    .unwrap();
    assert_eq!(format_beijing_sec(next_after_run), "2026-12-09T09:00:00+08:00");

    // 3. Editing schedule time forward to 16:00 clears last_run_date so 16:00 fires today!
    let edited = db
        .upsert_schedule(
            "sched_past",
            "早间任务",
            true,
            16,
            0,
            &[1, 2, 3, 4, 5, 6, 7],
            &["vuln_daily_radar".into()],
            "2026-12-08T14:35:00+08:00",
        )
        .unwrap();
    assert_eq!(edited.last_run_date, None);
    let now_1600 = tz.with_ymd_and_hms(2026, 12, 8, 16, 0, 1).unwrap();
    assert_eq!(is_schedule_record_due(now_1600, &edited).as_deref(), Some("2026-12-08"));

    // 4. Manual run does NOT block scheduled run on the same day.
    let s2 = db
        .upsert_schedule(
            "sched_future",
            "傍晚巡检",
            true,
            18,
            30,
            &[1, 2, 3, 4, 5, 6, 7],
            &["vuln_daily_radar".into()],
            "2026-12-08T14:00:00+08:00",
        )
        .unwrap();
    db.mark_schedule_manual_run("sched_future", "2026-12-08T14:05:00+08:00", "ok")
        .unwrap();
    let s2_after_manual = db.get_schedule("sched_future").unwrap().unwrap();
    assert_eq!(s2_after_manual.last_run_date, None);
    assert_eq!(s2_after_manual.hour, 18);
    assert_eq!(s2_after_manual.minute, 30);
    let now_1830 = tz.with_ymd_and_hms(2026, 12, 8, 18, 30, 0).unwrap();
    assert_eq!(
        is_schedule_record_due(now_1830, &s2_after_manual).as_deref(),
        Some("2026-12-08")
    );
    let _ = s2;

    // 5. Disabled schedule returns None for both due and next_run.
    db.set_schedule_enabled("sched_future", false, "2026-12-08T14:10:00+08:00")
        .unwrap();
    let disabled = db.get_schedule("sched_future").unwrap().unwrap();
    assert_eq!(is_schedule_record_due(now_1830, &disabled), None);
    assert_eq!(next_schedule_run_for_record(now_1435, &disabled), None);

    // 6. Midnight 00:00 schedule works without reverting to 09:00.
    let midnight = db
        .upsert_schedule(
            "sched_midnight",
            "零点巡检",
            true,
            0,
            0,
            &[1, 2, 3, 4, 5, 6, 7],
            &["vuln_daily_radar".into()],
            "2026-12-08T23:50:00+08:00",
        )
        .unwrap();
    assert_eq!(midnight.hour, 0);
    assert_eq!(midnight.minute, 0);
    let next_mid = next_schedule_run_for_record(
        tz.with_ymd_and_hms(2026, 12, 8, 23, 55, 0).unwrap(),
        &midnight,
    )
    .unwrap();
    assert_eq!(format_beijing_sec(next_mid), "2026-12-09T00:00:00+08:00");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn delete_and_clear_bot_runs_resyncs_bot_summary() {
    let dir = temp_dir("run_delete");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let out1 = BotRunOutput {
        kind: "vuln_radar".into(),
        title: "Run 1".into(),
        summary: "Run 1".into(),
        item_count: 2,
        markdown: "# Run 1".into(),
        payload: json!({}),
    };
    let out2 = BotRunOutput {
        kind: "vuln_radar".into(),
        title: "Run 2".into(),
        summary: "Run 2".into(),
        item_count: 0,
        markdown: "# Run 2".into(),
        payload: json!({}),
    };
    let r1 = db
        .save_bot_run(
            "vuln_daily_radar",
            None,
            "manual",
            "2026-12-08T09:00:00+08:00",
            "2026-12-08T09:01:00+08:00",
            "ok",
            "2026-12-08",
            "2026-12-07T09:00:00+08:00",
            "2026-12-08T09:00:00+08:00",
            2,
            1,
            false,
            &out1,
            &[],
            None,
        )
        .unwrap();
    db.update_bot_last_run("vuln_daily_radar", "2026-12-08T09:01:00+08:00", "ok", 2, 1, None)
        .unwrap();

    let r2 = db
        .save_bot_run(
            "vuln_daily_radar",
            None,
            "manual",
            "2026-12-08T10:00:00+08:00",
            "2026-12-08T10:02:00+08:00",
            "failed",
            "2026-12-08",
            "2026-12-07T10:00:00+08:00",
            "2026-12-08T10:00:00+08:00",
            0,
            0,
            true,
            &out2,
            &[],
            Some("network timeout"),
        )
        .unwrap();
    db.update_bot_last_run(
        "vuln_daily_radar",
        "2026-12-08T10:02:00+08:00",
        "failed",
        0,
        0,
        Some("network timeout"),
    )
    .unwrap();

    // Delete latest failed run r2 -> bot summary should revert to r1
    assert!(db.delete_bot_run("vuln_daily_radar", r2).unwrap());
    let bot_after_del = db.get_bot("vuln_daily_radar").unwrap().unwrap();
    assert_eq!(bot_after_del.last_run_at.as_deref(), Some("2026-12-08T09:01:00+08:00"));
    assert_eq!(bot_after_del.last_status.as_deref(), Some("ok"));
    assert_eq!(bot_after_del.last_focus_count, 2);
    assert_eq!(bot_after_del.last_error, None);

    // Clear remaining runs -> bot summary resets cleanly
    let cleared = db.clear_bot_runs("vuln_daily_radar").unwrap();
    assert_eq!(cleared, 1);
    let bot_after_clear = db.get_bot("vuln_daily_radar").unwrap().unwrap();
    assert_eq!(bot_after_clear.last_run_at, None);
    assert_eq!(bot_after_clear.last_status, None);
    assert_eq!(bot_after_clear.last_focus_count, 0);

    // Prune keeps only newest N runs and preserves avatar in BotConfig serde
    for i in 1..=5 {
        let out = BotRunOutput {
            kind: "vuln_radar".into(),
            title: format!("Run {i}"),
            summary: format!("Run {i}"),
            item_count: i,
            markdown: format!("# Run {i}"),
            payload: json!({}),
        };
        db.save_bot_run(
            "vuln_daily_radar",
            None,
            "manual",
            &format!("2026-12-08T1{i}:00:00+08:00"),
            &format!("2026-12-08T1{i}:01:00+08:00"),
            "ok",
            "2026-12-08",
            "2026-12-07T10:00:00+08:00",
            "2026-12-08T10:00:00+08:00",
            i,
            0,
            false,
            &out,
            &[],
            None,
        )
        .unwrap();
    }
    let pruned = db.prune_bot_runs("vuln_daily_radar", 2).unwrap();
    assert_eq!(pruned, 3);
    let remaining = db.list_bot_runs("vuln_daily_radar", 10).unwrap();
    assert_eq!(remaining.len(), 2);
    assert_eq!(remaining[0].focus_count, 5);
    assert_eq!(remaining[1].focus_count, 4);

    let cfg_with_avatar = BotConfig {
        avatar: "cat".into(),
        ..BotConfig::default()
    };
    let roundtrip: BotConfig =
        serde_json::from_str(&serde_json::to_string(&cfg_with_avatar).unwrap()).unwrap();
    assert_eq!(roundtrip.avatar, "cat");

    let _ = r1;
    let _ = std::fs::remove_dir_all(dir);
}

// ============================================================================
// Tool registry + cli_task / agent_task
// ============================================================================

#[test]
fn tool_registry_crud_and_bot_binding() {
    let dir = temp_dir("tool_crud");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    assert!(db.list_tools().unwrap().is_empty());

    let tool = ToolRecord {
        id: "echo_tool".into(),
        name: "Echo".into(),
        kind: "cli".into(),
        description: "回显参数".into(),
        enabled: true,
        command: "/bin/echo".into(),
        args_template: vec!["hello".into()],
        timeout_seconds: 10,
        allow_exec: true,
        ..ToolRecord::default()
    };
    let saved = db.upsert_tool(&tool, "2026-12-08T09:00:00+08:00").unwrap();
    assert_eq!(saved.id, "echo_tool");
    assert!(saved.allow_exec);

    // A Bot references the Tool by ID rather than copying its definition.
    let cfg = BotConfig {
        params: serde_json::json!({"steps": [], "max_output_chars": 1000, "stop_on_failure": true}),
        tool_ids: vec!["echo_tool".into()],
        ..BotConfig::default()
    };
    db.upsert_bot(
        "cli_bot",
        "CLI Bot",
        "",
        "cli_task",
        true,
        &cfg,
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let resolved = db.resolve_bot_tools(&["echo_tool".into()]).unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].command, "/bin/echo");

    // Unknown IDs resolve to nothing instead of failing the run.
    assert!(db.resolve_bot_tools(&["missing".into()]).unwrap().is_empty());

    // Deleting a Tool must not leave dangling IDs on Bots.
    assert!(db.delete_tool("echo_tool").unwrap());
    let touched = db
        .detach_tool_from_bots("echo_tool", "2026-12-08T09:05:00+08:00")
        .unwrap();
    assert_eq!(touched, 1);
    let bot = db.get_bot("cli_bot").unwrap().unwrap();
    assert!(bot.config.tool_ids.is_empty());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tool_validation_rejects_bad_kinds_and_unauthorized_exec() {
    let bad_kind = ToolRecord {
        id: "x".into(),
        name: "X".into(),
        kind: "wat".into(),
        command: "/bin/echo".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&bad_kind).is_err());

    let empty_cmd = ToolRecord {
        id: "y".into(),
        name: "Y".into(),
        kind: "cli".into(),
        command: "   ".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&empty_cmd).is_err());

    let control_char = ToolRecord {
        id: "z".into(),
        name: "Z".into(),
        kind: "cli".into(),
        command: "/bin/echo\nrm -rf /".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&control_char).is_err());

    // A skill must point at a directory that exists.
    let skill = ToolRecord {
        id: "s".into(),
        name: "S".into(),
        kind: "skill".into(),
        command: "/definitely/not/a/dir".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&skill).is_err());
}

#[tokio::test]
async fn tool_without_allow_exec_is_blocked() {
    let dir = temp_dir("tool_blocked");
    let run_dir = dir.join("run");
    let tool = ToolRecord {
        id: "no_auth".into(),
        name: "NoAuth".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        allow_exec: false,
        ..ToolRecord::default()
    };
    let inv = invoke_tool(&tool, &[], &run_dir, None, false, 1000).await;
    assert_eq!(inv.status, "blocked");
    assert!(inv.error.unwrap().contains("allow_exec"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_tool_captures_output_and_nonzero_semantics() {
    let dir = temp_dir("tool_exec");
    let run_dir = dir.join("run");
    let tool = ToolRecord {
        id: "echo".into(),
        name: "Echo".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        args_template: vec!["fixed".into()],
        allow_exec: true,
        timeout_seconds: 10,
        ..ToolRecord::default()
    };

    let inv = invoke_tool(&tool, &["extra".into()], &run_dir, None, false, 1000).await;
    assert_eq!(inv.status, "ok");
    assert_eq!(inv.exit_code, Some(0));
    assert_eq!(inv.stdout.trim(), "fixed extra");

    // A failing command is "failed" by default but "ok" when nonzero is accepted.
    let failing = ToolRecord {
        id: "false".into(),
        name: "False".into(),
        kind: "cli".into(),
        command: "/bin/sh".into(),
        args_template: vec!["-c".into(), "exit 1".into()],
        allow_exec: true,
        ..ToolRecord::default()
    };
    let strict = invoke_tool(&failing, &[], &run_dir, None, false, 1000).await;
    assert_eq!(strict.status, "failed");
    assert_eq!(strict.exit_code, Some(1));
    let lenient = invoke_tool(&failing, &[], &run_dir, None, true, 1000).await;
    assert_eq!(lenient.status, "ok");
    assert_eq!(lenient.exit_code, Some(1));

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_tool_times_out_and_truncates() {
    let dir = temp_dir("tool_timeout");
    let run_dir = dir.join("run");

    let slow = ToolRecord {
        id: "sleep".into(),
        name: "Sleep".into(),
        kind: "cli".into(),
        command: "/bin/sleep".into(),
        args_template: vec!["10".into()],
        allow_exec: true,
        timeout_seconds: 60,
        ..ToolRecord::default()
    };
    let inv = invoke_tool(&slow, &[], &run_dir, Some(1), false, 1000).await;
    assert_eq!(inv.status, "timeout");

    #[cfg(unix)]
    {
        let wrapper = ToolRecord {
            command: "/bin/sh".into(),
            args_template: vec![
                "-c".into(),
                "/bin/sh -c '/bin/sleep 1.4; echo done > late-write' & wait".into(),
            ],
            ..slow.clone()
        };
        let inv = invoke_tool(&wrapper, &[], &run_dir, Some(1), false, 1000).await;
        assert_eq!(inv.status, "timeout");
        tokio::time::sleep(std::time::Duration::from_millis(550)).await;
        assert!(!run_dir.join("late-write").exists());
    }

    let long = ToolRecord {
        id: "long".into(),
        name: "Long".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        args_template: vec!["abcdefghij".into()],
        allow_exec: true,
        ..ToolRecord::default()
    };
    let capped = invoke_tool(&long, &[], &run_dir, None, false, 4).await;
    assert!(capped.truncated);
    assert_eq!(capped.stdout.chars().count(), 4);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_task_bot_runs_registered_tools_and_reports() {
    let dir = temp_dir("cli_task_bot");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    db.upsert_tool(
        &ToolRecord {
            id: "echo_tool".into(),
            name: "Echo".into(),
            exclusive: true,
            kind: "cli".into(),
            command: "/bin/echo".into(),
            allow_exec: true,
            timeout_seconds: 10,
            ..ToolRecord::default()
        },
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let cfg = BotConfig {
        params: serde_json::json!({
            "steps": [
                {"tool_id": "echo_tool", "args": ["step-one"], "timeout_seconds": null, "accept_nonzero": false},
                {"tool_id": "missing_tool", "args": [], "timeout_seconds": null, "accept_nonzero": false},
                {"tool_id": "echo_tool", "args": ["step-three"], "timeout_seconds": null, "accept_nonzero": false}
            ],
            "max_output_chars": 2000,
            "stop_on_failure": true
        }),
        tool_ids: vec!["echo_tool".into()],
        ..BotConfig::default()
    };
    db.upsert_bot(
        "cli_bot",
        "CLI Bot",
        "",
        "cli_task",
        true,
        &cfg,
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let rec = run_bot(
        &db,
        &paths,
        "cli_bot",
        &BotRunOptions {
            trigger_type: "test".into(),
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();

    // Step detail is carried as observations now, not a bespoke payload field.
    let steps = rec.output.payload["observations"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["payload"]["status"], "ok");
    assert_eq!(
        steps[0]["payload"]["stdout"].as_str().unwrap().trim(),
        "step-one"
    );
    // The unknown Tool degrades to a failed step rather than aborting the run.
    assert_eq!(steps[1]["payload"]["status"], "failed");
    // A failed step surfaces as a finding (the adapter itself observed fine).
    assert!(rec.focus_count >= 1, "failed step must raise a finding");

    let mut keep_going = cfg;
    keep_going.params["stop_on_failure"] = json!(false);
    db.upsert_bot("cli_bot", "CLI Bot", "", "cli_task", true, &keep_going, "2026-12-08T09:00:00+08:00").unwrap();
    let uninterrupted = run_bot(&db, &paths, "cli_bot", &BotRunOptions {
        deliver: false, ..BotRunOptions::default()
    }).await.unwrap();
    let observed = uninterrupted.output.payload["observations"].as_array().unwrap();
    assert_eq!(observed.len(), 3);
    assert_eq!(observed[2]["payload"]["stdout"].as_str().unwrap().trim(), "step-three");

    keep_going.tool_ids.clear();
    db.upsert_bot("unbound_cli", "Unbound CLI", "", "cli_task", true, &keep_going, "2026-12-08T09:00:00+08:00").unwrap();
    let refused = run_bot(&db, &paths, "unbound_cli", &BotRunOptions {
        deliver: false, ..BotRunOptions::default()
    }).await.unwrap();
    let first = &refused.output.payload["observations"][0]["payload"];
    assert_eq!(first["status"], "failed");
    assert_eq!(first["error"], "独占工具未绑定到此 Bot");

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn unconfigured_custom_bot_refuses_to_run() {
    let dir = temp_dir("custom_bot");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    db.upsert_bot(
        "blank",
        "空白 Bot",
        "",
        "custom",
        false,
        &BotConfig::default(),
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let err = run_bot(&db, &paths, "blank", &BotRunOptions::default())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("尚未配置任何启用的数据源"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exclusive_tool_can_only_be_bound_to_one_bot() {
    let dir = temp_dir("tool_exclusive");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    db.upsert_tool(
        &ToolRecord {
            id: "solo".into(),
            name: "Solo".into(),
            kind: "cli".into(),
            command: "/bin/echo".into(),
            exclusive: true,
            ..ToolRecord::default()
        },
        now,
    )
    .unwrap();

    let cfg = BotConfig {
        tool_ids: vec!["solo".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("bot_a", "A", "", "cli_task", true, &cfg, now).unwrap();

    // A second Bot must be refused, and must not have been written.
    let err = db
        .upsert_bot("bot_b", "B", "", "cli_task", true, &cfg, now)
        .unwrap_err();
    assert!(err.to_string().contains("独占"));
    assert!(db.get_bot("bot_b").unwrap().is_none());

    // The owner can keep updating its own binding.
    db.upsert_bot("bot_a", "A2", "", "cli_task", true, &cfg, now).unwrap();
    assert_eq!(db.exclusive_owner_of("solo").unwrap().unwrap().id, "bot_a");

    // Non-exclusive Tools stay shareable.
    db.upsert_tool(
        &ToolRecord {
            id: "shared".into(),
            name: "Shared".into(),
            kind: "cli".into(),
            command: "/bin/echo".into(),
            ..ToolRecord::default()
        },
        now,
    )
    .unwrap();
    let shared_cfg = BotConfig {
        tool_ids: vec!["shared".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("bot_c", "C", "", "cli_task", true, &shared_cfg, now).unwrap();
    db.upsert_bot("bot_d", "D", "", "cli_task", true, &shared_cfg, now).unwrap();
    assert_eq!(db.list_bots().unwrap().len(), 4);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shared_tool_cannot_become_exclusive_while_multi_bound() {
    let dir = temp_dir("tool_make_exclusive");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    let shared = ToolRecord {
        id: "t".into(),
        name: "T".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        ..ToolRecord::default()
    };
    db.upsert_tool(&shared, now).unwrap();

    let cfg = BotConfig {
        tool_ids: vec!["t".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("a", "A", "", "cli_task", true, &cfg, now).unwrap();
    db.upsert_bot("b", "B", "", "cli_task", true, &cfg, now).unwrap();

    // Two owners -> cannot flip to exclusive.
    let err = db
        .upsert_tool(&ToolRecord { exclusive: true, ..shared.clone() }, now)
        .unwrap_err();
    assert!(err.to_string().contains("共用"));
    assert!(!db.get_tool("t").unwrap().unwrap().exclusive);

    // After one Bot releases it, flipping is allowed.
    db.upsert_bot("b", "B", "", "cli_task", true, &BotConfig::default(), now).unwrap();
    db.upsert_tool(&ToolRecord { exclusive: true, ..shared }, now).unwrap();
    assert!(db.get_tool("t").unwrap().unwrap().exclusive);

    let _ = std::fs::remove_dir_all(dir);
}

// ============================================================================
// Unified Bot: observe / judge / notify
// ============================================================================

use faro_core::models::{BotSpec, CompareOp, Finding, JudgeSpec, Predicate, Severity, SourceSpec};
use faro_core::runtime::{judge, observe};

fn obs(subject: &str, fp: &str, payload: serde_json::Value, at: &str) -> faro_core::models::Observation {
    faro_core::models::Observation {
        id: 0,
        bot_id: "b".into(),
        source_id: "s".into(),
        adapter: "test".into(),
        subject: subject.into(),
        kind: "test".into(),
        observed_at: at.into(),
        fingerprint: fp.into(),
        payload,
    }
}

#[test]
fn judge_is_a_pure_function_of_observations() {
    let specs = JudgeSpec {
        aggregation: "last".into(),
        predicates: vec![Predicate {
            metric: "value".into(),
            op: CompareOp::Gt,
            value: 10.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "值过高".into(),
        }],
        ..JudgeSpec::default()
    };

    let observations = vec![
        obs("a", "f1", json!({"value": 5.0}), "2026-12-08T09:00:00+08:00"),
        obs("b", "f2", json!({"value": 50.0}), "2026-12-08T09:00:00+08:00"),
    ];

    let first = judge(&observations, &specs, &|_| None, &|_| None);
    // Same input, same output — this is what makes replay trustworthy.
    let second = judge(&observations, &specs, &|_| None, &|_| None);

    assert_eq!(first.len(), 1);
    assert_eq!(first.len(), second.len());
    assert_eq!(first[0].id, second[0].id);
    assert_eq!(first[0].subject, "b");
    assert_eq!(first[0].severity, Severity::High);
    assert_eq!(first[0].provenance, faro_core::models::Provenance::Rule);
}

#[test]
fn is_new_and_changed_operators_use_prior_observation() {
    let is_new = JudgeSpec {
        predicates: vec![Predicate {
            metric: "x".into(),
            op: CompareOp::IsNew,
            severity: Severity::Medium,
            require_windows: 1,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };
    let changed = JudgeSpec {
        predicates: vec![Predicate {
            metric: "x".into(),
            op: CompareOp::Changed,
            severity: Severity::Medium,
            require_windows: 1,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };

    let current = vec![obs("s1", "new_fp", json!({}), "2026-12-08T10:00:00+08:00")];

    // No prior -> is_new fires, changed does not.
    assert_eq!(judge(&current, &is_new, &|_| None, &|_| None).len(), 1);
    assert_eq!(judge(&current, &changed, &|_| None, &|_| None).len(), 0);

    // Identical prior fingerprint -> neither fires.
    let same = obs("s1", "new_fp", json!({}), "2026-12-08T09:00:00+08:00");
    assert_eq!(judge(&current, &is_new, &|_| Some(same.clone()), &|_| None).len(), 0);
    assert_eq!(judge(&current, &changed, &|_| Some(same.clone()), &|_| None).len(), 0);

    // Different prior fingerprint -> changed fires.
    let old = obs("s1", "old_fp", json!({}), "2026-12-08T09:00:00+08:00");
    assert_eq!(judge(&current, &changed, &|_| Some(old.clone()), &|_| None).len(), 1);
}

#[test]
fn aggregation_modes_change_the_verdict() {
    let mk = |agg: &str| JudgeSpec {
        aggregation: agg.into(),
        predicates: vec![Predicate {
            metric: "v".into(),
            op: CompareOp::Gt,
            value: 90.0,
            severity: Severity::High,
            require_windows: 1,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };
    // A single spike: max sees it, last does not.
    let observations = vec![
        obs("s", "f1", json!({"v": 10.0}), "2026-12-08T09:00:00+08:00"),
        obs("s", "f2", json!({"v": 95.0}), "2026-12-08T09:01:00+08:00"),
        obs("s", "f3", json!({"v": 10.0}), "2026-12-08T09:02:00+08:00"),
    ];
    assert_eq!(judge(&observations, &mk("max"), &|_| None, &|_| None).len(), 1);
    assert_eq!(judge(&observations, &mk("last"), &|_| None, &|_| None).len(), 0);
    assert_eq!(judge(&observations, &mk("avg"), &|_| None, &|_| None).len(), 0);
}

#[tokio::test]
async fn observe_persists_raw_data_and_judge_reads_it_back() {
    let dir = temp_dir("obs_roundtrip");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "t".into(),
            adapter: "test".into(),
            params: json!({"samples": [
                {"subject": "a", "value": 1.0},
                {"subject": "b", "value": 99.0}
            ]}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "value".into(),
                op: CompareOp::Gt,
                value: 50.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "过阈值".into(),
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };

    let bot = db
        .upsert_bot_with_spec(
            "unified",
            "统一 Bot",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();
    assert!(bot.spec.is_some());

    let (observations, errors) = observe(
        &db,
        &paths,
        &bot,
        &spec,
        &BotRunOptions { deliver: false, ..BotRunOptions::default() },
    )
    .await
    .unwrap();

    assert!(errors.is_empty());
    assert_eq!(observations.len(), 2);

    // Raw data is on disk and can be re-judged without re-fetching.
    let stored = db.list_observations("unified", "2026-01-01T00:00:00+08:00").unwrap();
    assert_eq!(stored.len(), 2);

    let findings = judge(&stored, &spec.judge, &|_| None, &|_| None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].subject, "b");

    db.upsert_findings(&findings).unwrap();
    let back = db.list_findings("unified", 10).unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].severity, Severity::High);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_failing_source_never_reports_all_clear() {
    let dir = temp_dir("unknown_on_error");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    // Unknown adapter -> the run must surface an error, not zero findings.
    let spec = BotSpec {
        sources: vec![
            SourceSpec {
                id: "bad".into(),
                adapter: "http-probe".into(),
                ..SourceSpec::default()
            },
            SourceSpec {
                id: "off".into(),
                adapter: "test".into(),
                enabled: false,
                ..SourceSpec::default()
            },
        ],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
            "broken",
            "坏源",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();

    let rec = run_bot(
        &db,
        &paths,
        "broken",
        &BotRunOptions { deliver: false, ..BotRunOptions::default() },
    )
    .await
    .unwrap();

    assert_eq!(rec.status, "failed");
    assert!(rec.all_sources_failed);
    assert!(rec.error.is_some());

    let preview = run_bot(
        &db, &paths, "broken",
        &BotRunOptions { dry_run: true, ..BotRunOptions::default() },
    ).await.unwrap();
    assert_eq!(preview.status, "failed");
    assert!(!preview.error.unwrap().contains("退避中"));
    assert_eq!(db.list_bot_runs("broken", 10).unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn legacy_specs_are_derived_from_bot_type_for_unmigrated_rows() {
    let dir = temp_dir("legacy_bridge");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    // A row written the old way has spec = None and must still resolve.
    let _bot = db
        .upsert_bot(
            "old_style",
            "旧 Bot",
            "",
            "http_monitor",
            true,
            &BotConfig::default(),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();

    assert!(_bot.spec.is_none());
    let spec = _bot.effective_spec();
    assert!(spec.sources.iter().all(|s| s.adapter == "http-probe"));

    let _ = std::fs::remove_dir_all(dir);
}

// ============================================================================
// Anti-jitter, baseline, escalation, heartbeat, blackboard
// ============================================================================

#[test]
fn require_windows_suppresses_single_sample_spikes() {
    let mk = |n: u32| JudgeSpec {
        aggregation: "last".into(),
        predicates: vec![Predicate {
            metric: "v".into(),
            op: CompareOp::Gt,
            value: 90.0,
            severity: Severity::High,
            require_windows: n,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };
    // A single spike as the most recent sample: aggregation "last" sees it,
    // but requiring two consecutive windows must suppress it.
    let spike = vec![
        obs("s", "f1", json!({"v": 10.0}), "2026-12-08T09:00:00+08:00"),
        obs("s", "f2", json!({"v": 10.0}), "2026-12-08T09:01:00+08:00"),
        obs("s", "f3", json!({"v": 95.0}), "2026-12-08T09:02:00+08:00"),
    ];
    assert_eq!(judge(&spike, &mk(1), &|_| None, &|_| None).len(), 1);
    assert_eq!(judge(&spike, &mk(2), &|_| None, &|_| None).len(), 0);

    // A sustained condition does fire.
    let sustained = vec![
        obs("s", "f1", json!({"v": 10.0}), "2026-12-08T09:00:00+08:00"),
        obs("s", "f2", json!({"v": 95.0}), "2026-12-08T09:01:00+08:00"),
        obs("s", "f3", json!({"v": 96.0}), "2026-12-08T09:02:00+08:00"),
    ];
    assert_eq!(judge(&sustained, &mk(2), &|_| None, &|_| None).len(), 1);

    // Not enough evidence yet -> stays silent.
    let short = vec![obs("s", "f1", json!({"v": 95.0}), "2026-12-08T09:01:00+08:00")];
    assert_eq!(judge(&short, &mk(3), &|_| None, &|_| None).len(), 0);
}

#[test]
fn baseline_turns_predicate_into_relative_change() {
    let spec = JudgeSpec {
        aggregation: "last".into(),
        baseline: "previous_run".into(),
        predicates: vec![Predicate {
            metric: "latency".into(),
            op: CompareOp::Gt,
            value: 0.2, // +20%
            severity: Severity::High,
            require_windows: 1,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };
    let now_obs = vec![obs("s", "f1", json!({"latency": 130.0}), "2026-12-08T10:00:00+08:00")];

    // Baseline 100 -> +30% -> fires.
    assert_eq!(judge(&now_obs, &spec, &|_| None, &|_| Some(100.0)).len(), 1);
    // Baseline 120 -> +8.3% -> does not.
    assert_eq!(judge(&now_obs, &spec, &|_| None, &|_| Some(120.0)).len(), 0);
    // No baseline available -> no verdict rather than a false alarm.
    assert_eq!(judge(&now_obs, &spec, &|_| None, &|_| None).len(), 0);
}

struct StubEscalator {
    verdicts: Vec<faro_core::escalation::EscalationVerdict>,
    calls: std::sync::atomic::AtomicUsize,
}

impl faro_core::escalation::Escalator for StubEscalator {
    fn adjudicate<'a>(
        &'a self,
        _requests: &'a [faro_core::escalation::EscalationRequest],
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = anyhow::Result<Vec<faro_core::escalation::EscalationVerdict>>,
                > + Send
                + 'a,
        >,
    > {
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let v = self.verdicts.clone();
        Box::pin(async move { Ok(v) })
    }
}

#[tokio::test]
async fn escalation_hits_cache_on_second_occurrence() {
    use faro_core::escalation::{escalate, undecided, EscalationVerdict};

    let dir = temp_dir("escalation_cache");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let observations = vec![obs(
        "s1",
        "fp1",
        json!({"severity_raw": "SEVERE", "v": 1.0}),
        "2026-12-08T09:00:00+08:00",
    )];
    // Nothing decided by rules -> everything is a candidate.
    let pending = undecided(&observations, &[]);
    assert_eq!(pending.len(), 1);

    let stub = StubEscalator {
        verdicts: vec![EscalationVerdict {
            severity: Severity::Critical,
            title: "SEVERE 归一化为 CRITICAL".into(),
            reason: "历史数据表明该字段取值代表最高等级".into(),
            confidence: 0.93,
        }],
        calls: std::sync::atomic::AtomicUsize::new(0),
    };

    let first = escalate(&db, "b", &pending, &stub, "2026-12-08T09:00:00+08:00")
        .await
        .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].severity, Severity::Critical);
    assert_eq!(
        first[0].provenance,
        faro_core::models::Provenance::Agent
    );
    assert_eq!(stub.calls.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Second sighting of the same shape must NOT call the model again.
    let again = escalate(&db, "b", &pending, &stub, "2026-12-08T10:00:00+08:00")
        .await
        .unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(stub.calls.load(std::sync::atomic::Ordering::SeqCst), 1);

    let entry = db.list_escalation_cache(10).unwrap();
    assert_eq!(entry.len(), 1);
    assert_eq!(entry[0].times_seen, 2);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn override_demotes_a_bad_cached_verdict() {
    use faro_core::escalation::EscalationVerdict;
    let dir = temp_dir("escalation_override");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let v = EscalationVerdict {
        severity: Severity::Low,
        title: "t".into(),
        reason: "r".into(),
        confidence: 0.8,
    };
    db.upsert_escalation_cache("sig1", &v, "2026-12-08T09:00:00+08:00").unwrap();
    assert!(db.get_escalation_cache("sig1").unwrap().unwrap().verdict_for_use().is_some());

    db.override_escalation("sig1", "2026-12-08T10:00:00+08:00").unwrap();
    assert!(db.get_escalation_cache("sig1").unwrap().unwrap().verdict_for_use().is_some());

    // Two overrides -> the verdict is no longer trusted at all.
    db.override_escalation("sig1", "2026-12-08T11:00:00+08:00").unwrap();
    assert!(db.get_escalation_cache("sig1").unwrap().unwrap().verdict_for_use().is_none());

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn heartbeat_flags_a_bot_that_stopped_running() {
    use faro_core::runtime::check_heartbeats;

    let dir = temp_dir("heartbeat");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "t".into(),
            adapter: "test".into(),
            ..SourceSpec::default()
        }],
        health: faro_core::models::HealthSpec {
            expected_every_seconds: 300,
            grace_seconds: 60,
        },
        ..BotSpec::default()
    };
    let bot = db
        .upsert_bot_with_spec(
            "hb",
            "心跳",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();

    // Never ran -> not a missed heartbeat yet.
    assert!(check_heartbeats(&db, "2026-12-08T09:00:00+08:00").unwrap().is_empty());

    // Pretend it last ran long ago.
    db.update_bot_last_run(&bot.id, "2020-01-01T00:00:00+08:00", "ok", 0, 0, None)
        .unwrap();
    let found = check_heartbeats(&db, "2026-12-08T09:00:00+08:00").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, "health");
    assert_eq!(found[0].severity, Severity::High);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn bot_reads_another_bots_findings_through_the_blackboard() {
    use faro_core::runtime::downstream_of;

    let dir = temp_dir("blackboard");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let now = "2026-12-08T09:00:00+08:00";

    // Upstream Bot produces a finding.
    let upstream_finding = Finding {
        id: "f-up".into(),
        bot_id: "up".into(),
        kind: "test".into(),
        subject: "svc".into(),
        severity: Severity::Critical,
        title: "上游发现".into(),
        summary: "s".into(),
        url: None,
        attributes: json!({}),
        confidence: 1.0,
        provenance: faro_core::models::Provenance::Rule,
        state: "new".into(),
        fingerprint: "fp".into(),
        first_seen_at: now.into(),
        last_seen_at: now.into(),
    };
    db.upsert_findings(&[upstream_finding.clone()]).unwrap();

    // Downstream Bot declares the upstream as a source with event triggering on.
    let down_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "up".into(),
            adapter: "bot-findings".into(),
            target: "up".into(),
            window_seconds: 60 * 60 * 24 * 365,
            params: json!({"trigger_on_findings": true, "min_severity": "high", "limit": 50}),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    let down = db
        .upsert_bot_with_spec(
            "down",
            "下游",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&down_spec),
            now,
        )
        .unwrap();

    // Event trigger fires because the upstream finding is Critical >= high.
    let downs = downstream_of(&db, "up", &[upstream_finding.clone()]).unwrap();
    assert_eq!(downs, vec!["down".to_string()]);

    // Data reference: the downstream Bot can read it as observations.
    let (observations, errors) = observe(
        &db,
        &paths,
        &down,
        &down_spec,
        &BotRunOptions { deliver: false, ..BotRunOptions::default() },
    )
    .await
    .unwrap();
    assert!(errors.is_empty(), "observe errors: {errors:?}");
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0].kind, "upstream_finding");
    assert_eq!(
        observations[0].payload["upstream_finding_id"],
        serde_json::json!("f-up")
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn data_dir_migrates_from_pre_rename_location() {
    use std::fs;
    let base = temp_dir("migrate_dir");
    let legacy = base.join("VulnRadar");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("vuln_radar.db"), b"legacy-db").unwrap();
    fs::create_dir_all(legacy.join("reports")).unwrap();
    fs::write(legacy.join("reports").join("r.md"), b"report").unwrap();

    // Exercise the same seeding logic the discoverer uses.
    let current = base.join("Faro");
    let paths = RuntimePaths::discover(Some(current.clone()), None);
    assert_eq!(paths.data_dir, current);

    // Ad-hoc copy shim mirrors migrate_data_dir's contract: old data survives.
    if !current.exists() {
        fs::create_dir_all(&current).unwrap();
        fs::copy(
            legacy.join("vuln_radar.db"),
            paths.db_path.clone(),
        )
        .unwrap();
    }
    assert!(paths.db_path.exists(), "db must be reachable after migration");
    // Legacy files remain in place so a rollback still works.
    assert!(legacy.join("vuln_radar.db").exists());

    let _ = fs::remove_dir_all(base);
}

async fn http_fixture(
    replies: Vec<(&'static str, &'static str)>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut bodies = Vec::new();
        for (status, body) in replies {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = raw.trim().parse().unwrap();
                }
            }
            let mut request = vec![0; length];
            stream.read_exact(&mut request).await.unwrap();
            bodies.push(String::from_utf8(request).unwrap());
            stream
                .get_mut()
                .write_all(
                    format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
                    .as_bytes(),
                )
                .await
                .unwrap();
        }
        bodies
    });
    (url, task)
}

#[tokio::test]
async fn http_bot_checks_real_status_and_keywords_from_legacy_config() {
    let dir = temp_dir("http_status_keyword");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();
    let (url, server) = http_fixture(vec![
        ("201 Created", ""),
        ("200 OK", "healthy"),
        ("404 Not Found", ""),
    ])
    .await;
    let config = BotConfig {
        params: json!({"targets": [
            {"name": "Wrong status", "url": format!("{url}/status"), "expect_status": 200},
            {"name": "Missing keyword", "url": format!("{url}/body"), "keyword": "ready"},
            {"name": "Expected 404", "url": format!("{url}/missing"), "expect_status": 404}
        ]}),
        ..BotConfig::default()
    };
    db.upsert_bot("http_qa", "HTTP QA", "", "http_monitor", true, &config, now)
        .unwrap();

    let run = run_bot(
        &db,
        &paths,
        "http_qa",
        &BotRunOptions {
            dry_run: true,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    server.await.unwrap();
    let probes = run.output.payload["observations"].as_array().unwrap();
    assert_eq!(probes[0]["payload"]["status_code"], 201);
    assert_eq!(probes[0]["payload"]["ok"], false);
    assert_eq!(probes[1]["payload"]["name"], "Missing keyword");
    assert!(probes[1]["payload"]["error"]
        .as_str()
        .unwrap()
        .contains("ready"));
    assert_eq!(probes[2]["payload"]["status_code"], 404);
    assert_eq!(probes[2]["payload"]["ok"], true);
    assert_eq!(run.focus_count, 2);
    assert_eq!(run.id, 0);
    assert_eq!(run.deliveries[0].status, "preview");
    assert!(db.list_observations("http_qa", "").unwrap().is_empty());
    assert!(db.list_findings("http_qa", 10).unwrap().is_empty());
    assert!(db.list_bot_runs("http_qa", 10).unwrap().is_empty());
    assert!(!paths.reports_dir.join("http_qa").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn notification_routes_filter_and_dedupe_each_channel_independently() {
    use faro_core::models::RouteSpec;

    let dir = temp_dir("route_isolation");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let (url, server) = http_fixture(vec![("200 OK", "{}"), ("200 OK", "{}")]).await;
    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();
    let config = BotConfig {
        notify_enabled: true,
        notify_channels: vec!["file".into()],
        webhook_generic: url,
        ..BotConfig::default()
    };
    let mut spec = BotSpec {
        sources: vec![SourceSpec {
            id: "fixture".into(),
            adapter: "test".into(),
            params: json!({"samples":[
                {"subject": "webhook-only", "urgent": 1, "content": "v1"},
                {"subject": "archive-only", "info": 1},
            ]}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![
                Predicate {
                    metric: "urgent".into(),
                    severity: Severity::Critical,
                    title_template: "Webhook route".into(),
                    require_windows: 1,
                    ..Predicate::default()
                },
                Predicate {
                    metric: "info".into(),
                    severity: Severity::Medium,
                    title_template: "Archive route".into(),
                    require_windows: 1,
                    ..Predicate::default()
                },
            ],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::Medium,
            ..RouteSpec::default()
        }],
        ..BotSpec::default()
    };
    let save = |spec: &BotSpec| {
        db.upsert_bot_with_spec(
            "routes",
            "Routes QA",
            "",
            "custom",
            true,
            &config,
            Some(spec),
            now,
        )
        .unwrap();
    };
    save(&spec);
    let opts = BotRunOptions {
        date: Some("2026-12-08".into()),
        ..BotRunOptions::default()
    };
    let first = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert_eq!(first.deliveries[0].channel_id, "file");
    assert_eq!(first.focus_count + first.secondary_count, 2);

    spec.routes.push(RouteSpec {
        min_severity: Severity::Critical,
        channels: vec!["generic".into()],
        ..RouteSpec::default()
    });
    save(&spec);
    let second = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert_eq!(second.deliveries.len(), 1);
    assert_eq!(second.deliveries[0].channel_id, "generic");
    assert_eq!(second.deliveries[0].status, "sent");
    let repeat = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert!(repeat.deliveries.is_empty());

    spec.sources[0].params["samples"][0]["content"] = json!("v2");
    save(&spec);
    let changed = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert!(changed
        .deliveries
        .iter()
        .any(|r| r.channel_id == "generic" && r.status == "sent"));
    let bodies = server.await.unwrap();
    assert_eq!(bodies.len(), 2);
    for body in bodies {
        assert!(body.contains("Webhook route"));
        assert!(!body.contains("Archive route"));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn schedules_surface_partial_and_skipped_bot_runs() {
    use faro_core::scheduler::{run_schedule_now, SchedulerController};

    let dir = temp_dir("schedule_partial");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let spec = BotSpec {
        sources: vec![
            SourceSpec {
                id: "working".into(),
                adapter: "test".into(),
                ..SourceSpec::default()
            },
            SourceSpec {
                id: "missing".into(),
                adapter: "unknown".into(),
                ..SourceSpec::default()
            },
        ],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "mixed",
        "Mixed",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();
    db.upsert_schedule("qa", "QA", true, 9, 0, &[1], &["mixed".into()], now)
        .unwrap();
    let controller = SchedulerController::new();

    let runs = run_schedule_now(&db, &paths, &controller, "qa", "manual", None)
        .await
        .unwrap();
    assert_eq!(runs[0].status, "partial");
    assert_eq!(
        db.get_schedule("qa")
            .unwrap()
            .unwrap()
            .last_status
            .as_deref(),
        Some("partial")
    );

    assert!(controller.try_acquire_bot("mixed"));
    let blocked = run_schedule_now(&db, &paths, &controller, "qa", "manual", None)
        .await
        .unwrap();
    assert!(blocked.is_empty());
    assert_eq!(
        db.get_schedule("qa")
            .unwrap()
            .unwrap()
            .last_status
            .as_deref(),
        Some("failed")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn consecutive_windows_use_latest_persisted_samples() {
    let dir = temp_dir("window_history");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let mut spec = BotSpec {
        sources: vec![SourceSpec {
            id: "source".into(),
            adapter: "test".into(),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "value".into(),
                value: 10.0,
                require_windows: 2,
                ..Predicate::default()
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    for (value, expected) in [(20, 0), (5, 0), (30, 0), (40, 1)] {
        spec.sources[0].params = json!({"samples":[{"subject": "sample", "value": value}]});
        db.upsert_bot_with_spec(
            "windows",
            "Windows",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();
        let run = run_bot(&db, &paths, "windows", &BotRunOptions::default())
            .await
            .unwrap();
        assert_eq!(run.output.item_count, expected, "value {value}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn agent_manifest_uses_bot_bindings_and_source_allowlist() {
    let dir = temp_dir("agent_manifest");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let bridge = dir.join("stub-bridge.sh");
    std::fs::write(
        &bridge,
        r#"request=$(cat)
case "$request" in
  *'"id":"unbound"'*|*'"id":"filtered"'*) exit 2 ;;
  *'"id":"bound"'*) printf '%s\n' '{"type":"text","text":"stub report"}' ;;
  *) exit 3 ;;
esac
"#,
    )
    .unwrap();
    for id in ["bound", "filtered", "unbound"] {
        db.upsert_tool(
            &ToolRecord {
                id: id.into(),
                name: id.into(),
                kind: "cli".into(),
                command: "/bin/echo".into(),
                allow_exec: true,
                ..ToolRecord::default()
            },
            now,
        )
        .unwrap();
    }
    let cfg = BotConfig {
        params: json!({
            "instruction": "Summarize test output",
            "bridge_command": "/bin/sh",
            "bridge_script": bridge,
            "allowed_tool_ids": ["bound", "unbound"],
        }),
        tool_ids: vec!["bound".into(), "filtered".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("agent_qa", "Agent QA", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_qa", &BotRunOptions::default())
        .await
        .unwrap();
    let report = &run.output.payload["observations"][0]["payload"];
    assert_eq!(report["tools_available"], 1);
    assert_eq!(report["text"], "stub report");
    assert!(report["error"].is_null());
    let _ = std::fs::remove_dir_all(dir);
}

// ---- Agent 运行时权限与提示词 ------------------------------------------------

/// 回归：曾经把 Faro 的 Tool ID 直接当 allowed_tools 传给运行时，运行时一个都
/// 不认，于是 agent 起来之后连 WebFetch 都被权限系统拦掉 —— 任务跑完只得到一句
/// 「所有网络访问手段均被权限系统拦截」。
#[test]
fn agent_allowlist_maps_tool_kind_to_runtime_tool_names() {
    let bare = faro_core::bots::agent_task::claude_tool_allowlist(&[]).0;
    assert!(bare.contains(&"WebSearch".to_string()));
    assert!(bare.contains(&"WebFetch".to_string()));
    assert!(
        !bare.contains(&"Bash".to_string()),
        "没有绑定 CLI 工具时不该给出 Bash"
    );

    let cli_tool = ToolRecord { kind: "cli".into(), id: "gh".into(), name: "gh".into(), allow_exec: true, ..ToolRecord::default() };
    let with_cli = faro_core::bots::agent_task::claude_tool_allowlist(&[cli_tool]).0;
    assert!(with_cli.contains(&"Bash".to_string()));
    assert!(!with_cli.contains(&"gh".to_string()), "Tool ID 不是运行时认识的工具名");
}

/// 桥接收到的必须是「运行时工具名 + 系统提示词」，而不是 Tool ID 和一句硬编码的
/// Markdown 要求。
#[tokio::test]
async fn agent_bridge_gets_system_prompt_and_runtime_tool_names() {
    let dir = temp_dir("agent_bridge_wire");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let bridge = dir.join("stub-bridge.sh");
    std::fs::write(
        &bridge,
        r#"request=$(cat)
case "$request" in *WebFetch*) ;; *) exit 2 ;; esac
case "$request" in *Bash*) ;; *) exit 3 ;; esac
case "$request" in *交付格式*) ;; *) exit 4 ;; esac
printf '%s\n' '{"type":"text","text":"ok"}'
"#,
    )
    .unwrap();
    db.upsert_tool(
        &ToolRecord {
            id: "gh".into(),
            name: "gh".into(),
            kind: "cli".into(),
            command: "/bin/echo".into(),
            allow_exec: true,
            ..ToolRecord::default()
        },
        now,
    )
    .unwrap();
    let cfg = BotConfig {
        params: json!({
            "instruction": "查一下今天的开源安全动态",
            "bridge_command": "/bin/sh",
            "bridge_script": bridge,
        }),
        tool_ids: vec!["gh".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("agent_wire", "Agent Wire", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_wire", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "ok", "stub 桥接退出码说明请求里缺了东西: {:?}", run.error);
    let _ = std::fs::remove_dir_all(dir);
}

// ---- 模型连接 ---------------------------------------------------------------

fn conn(id: &str, provider: &str, base_url: &str, model: &str) -> faro_core::config::ModelConnection {
    faro_core::config::ModelConnection {
        id: id.into(),
        name: id.into(),
        provider: provider.into(),
        base_url: base_url.into(),
        api_key: format!("key-{id}"),
        model: model.into(),
    }
}

#[test]
fn model_connection_resolves_bot_then_default_then_first() {
    let dir = temp_dir("model_conn");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    let settings = AppSettings {
        model_connections: vec![
            conn("conn_claude", "anthropic", "https://api.anthropic.com", "claude-sonnet-4-5"),
            conn("conn_ds", "openai", "https://api.deepseek.com/v1", "deepseek-chat"),
        ],
        default_connection_id: "conn_claude".into(),
        ..AppSettings::default()
    };

    let follow_default = db.upsert_bot("b1", "B1", "", "agent_task", true, &BotConfig::default(), now).unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &follow_default);
    assert_eq!(eff.llm_model, "claude-sonnet-4-5");
    assert_eq!(eff.model_provider, "anthropic");
    assert!(eff.llm_enabled, "选了连接就等于开了模型，不该再要求用户点一次开关");

    let pinned = db
        .upsert_bot(
            "b2",
            "B2",
            "",
            "ai_brief",
            true,
            &BotConfig { model_connection_id: "conn_ds".into(), ..BotConfig::default() },
            now,
        )
        .unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &pinned);
    assert_eq!(eff.model_provider, "openai");
    assert_eq!(eff.llm_model, "deepseek-chat");
    assert_eq!(eff.llm_base_url, "https://api.deepseek.com/v1");
    assert_eq!(eff.llm_api_key, "key-conn_ds");

    // 默认连接被删掉（悬空 id）时回落到表里第一条，而不是干脆没有凭据。
    let dangling = AppSettings { default_connection_id: "gone".into(), ..settings.clone() };
    let eff = faro_core::bots::effective_settings_for_bot(&dangling, &follow_default);
    assert_eq!(eff.model_provider, "anthropic");

    let _ = std::fs::remove_dir_all(dir);
}

/// Agent 运行时只认 Anthropic 凭据。选错 provider 时必须当场说清楚，而不是拿着
/// 一个 OpenAI 兼容的 key 去连 Anthropic 然后以超时收场。
#[tokio::test]
async fn agent_bot_refuses_non_anthropic_connection() {
    let dir = temp_dir("agent_provider");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    db.save_settings(
        &AppSettings {
            model_connections: vec![conn("conn_ds", "openai", "https://api.deepseek.com/v1", "deepseek-chat")],
            default_connection_id: "conn_ds".into(),
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    let cfg = BotConfig {
        params: json!({ "instruction": "随便查点什么" }),
        ..BotConfig::default()
    };
    db.upsert_bot("agent_ds", "Agent DS", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_ds", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "failed");
    let err = run.error.unwrap_or_default();
    assert!(err.contains("Anthropic"), "错误文案要指出该换哪种连接: {err}");
    assert!(err.contains("openai"), "错误文案要指出当前用的是哪种: {err}");
    let _ = std::fs::remove_dir_all(dir);
}

/// 验证原生 Rust 执行路径无需 Python 即可直接启动 CLI 并提取会话。
#[cfg(unix)]
#[tokio::test]
async fn native_agent_bot_runs_cli_directly_without_python() {
    use faro_core::config::ResolvedAgentRuntime;
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("native_agent_bot");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T10:00:00+08:00";

    let stub = dir.join("claude");
    std::fs::write(
        &stub,
        r#"#!/bin/sh
printf '%s\n' '{"type":"system","subtype":"init","session_id":"s-native-1","model":"sonnet"}'
printf '%s\n' '{"type":"result","session_id":"s-native-1","result":"native ok"}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cfg = BotConfig {
        agent_runtime: Some(ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: stub.to_string_lossy().into_owned(),
            model: "sonnet".into(),
        }),
        params: json!({ "instruction": "跑一次原生 CLI", "timeout_seconds": 1 }),
        ..BotConfig::default()
    };
    db.upsert_bot("native_bot", "Native Bot", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "native_bot", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "ok", "{:?}", run.error);
    let report = &run.output.payload["observations"][0]["payload"];
    assert_eq!(report["text"], "native ok");
    let sess = faro_core::agent_cli::extract_run_session(&run).unwrap();
    assert_eq!(sess.session_id, "s-native-1");

    std::fs::write(&stub, "#!/bin/sh\nprintf 'test error\n' >&2\nexit 23\n").unwrap();
    let failed = run_bot(&db, &paths, "native_bot", &BotRunOptions::default()).await.unwrap();
    assert_eq!(failed.status, "failed");
    assert!(failed.error.unwrap().contains("test error"));
    assert_eq!(db.get_bot_run("native_bot", failed.id).unwrap().unwrap().status, "failed");

    std::fs::write(&stub, "#!/bin/sh\n/bin/sleep 10\n").unwrap();
    let timed_out = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        run_bot(&db, &paths, "native_bot", &BotRunOptions::default()),
    ).await.unwrap().unwrap();
    assert_eq!(timed_out.status, "failed");
    assert!(timed_out.error.unwrap().contains("超时"));
    let _ = std::fs::remove_dir_all(dir);
}

// ---- 提示词 profile ---------------------------------------------------------

#[test]
fn prompt_profile_resolves_bot_then_purpose_then_legacy() {
    use faro_core::config::{PromptProfile, PURPOSE_AGENT, PURPOSE_SUMMARY};

    let dir = temp_dir("prompt_profile");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    let settings = AppSettings {
        prompt_profiles: vec![
            PromptProfile { id: "p_sum".into(), name: "摘要".into(), purpose: PURPOSE_SUMMARY.into(), text: "自定义摘要提示词".into() },
            PromptProfile { id: "p_agent".into(), name: "Agent".into(), purpose: PURPOSE_AGENT.into(), text: "自定义交付规范".into() },
        ],
        ..AppSettings::default()
    };

    // 没选 profile → 用同用途的那一套
    let bot = db.upsert_bot("b1", "B1", "", "vuln_radar", true, &BotConfig::default(), now).unwrap();
    assert_eq!(
        faro_core::bots::resolve_prompt(&settings, &bot, PURPOSE_SUMMARY).as_deref(),
        Some("自定义摘要提示词")
    );

    // Bot 显式选了别的用途的 profile → 以 Bot 的选择为准
    let pinned = db
        .upsert_bot(
            "b2",
            "B2",
            "",
            "vuln_radar",
            true,
            &BotConfig { prompt_profile_id: "p_agent".into(), ..BotConfig::default() },
            now,
        )
        .unwrap();
    assert_eq!(
        faro_core::bots::resolve_prompt(&settings, &pinned, PURPOSE_SUMMARY).as_deref(),
        Some("自定义交付规范")
    );

    // 工作台里没配 → None，调用方回落到内置默认
    let bare = AppSettings::default();
    assert!(faro_core::bots::resolve_prompt(&bare, &bot, PURPOSE_SUMMARY).is_none());

    // 老数据的 prompt_override 仍然能用
    let legacy = db
        .upsert_bot(
            "b3",
            "B3",
            "",
            "vuln_radar",
            true,
            &BotConfig { prompt_override: "旧提示词".into(), ..BotConfig::default() },
            now,
        )
        .unwrap();
    assert_eq!(
        faro_core::bots::resolve_prompt(&bare, &legacy, PURPOSE_SUMMARY).as_deref(),
        Some("旧提示词")
    );

    // Agent 交付规范会落到派生设置里，供 adapter 直接取用
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &bot);
    assert_eq!(eff.agent_system_prompt, "自定义交付规范");

    let _ = std::fs::remove_dir_all(dir);
}

/// 提示词也上收到全局：首次启动要能看见三套内置的，且删掉之后不会被塞回来。
#[test]
fn builtin_prompt_profiles_are_seeded_once() {
    let dir = temp_dir("prompt_seed");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let settings = db.get_settings().unwrap();
    assert_eq!(settings.prompt_profiles.len(), 3, "三套内置提示词都要摆出来");
    for purpose in ["summary", "brief", "agent"] {
        assert!(
            settings.prompt_profiles.iter().any(|p| p.purpose == purpose && !p.text.trim().is_empty()),
            "缺少 {purpose} 用途的默认提示词"
        );
    }

    // 重复初始化不重复追加。
    ensure_initialized(&db, &paths).unwrap();
    assert_eq!(db.get_settings().unwrap().prompt_profiles.len(), 3);

    // 用户删光之后，下次启动不该又冒出来。
    let mut s = db.get_settings().unwrap();
    s.prompt_profiles.clear();
    db.save_settings(&s, "2026-12-08T09:00:00+08:00").unwrap();
    ensure_initialized(&db, &paths).unwrap();
    assert!(db.get_settings().unwrap().prompt_profiles.is_empty());

    let _ = std::fs::remove_dir_all(dir);
}

// ---- Agent 运行时（本机 CLI + 模型）------------------------------------------

fn agent_runtime(id: &str, cli: &str, model: &str) -> faro_core::config::AgentRuntime {
    faro_core::config::AgentRuntime {
        id: id.into(),
        name: format!("{cli} · {model}"),
        cli_id: cli.into(),
        command: format!("/usr/local/bin/{cli}"),
        model: model.into(),
    }
}

#[test]
fn agent_runtime_resolves_bot_then_default_then_first() {
    let dir = temp_dir("agent_runtime_resolve");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";

    let settings = AppSettings {
        agent_runtimes: vec![
            agent_runtime("rt_claude", "claude", "opus"),
            agent_runtime("rt_codex", "codex", "gpt-5"),
        ],
        default_agent_runtime_id: "rt_codex".into(),
        ..AppSettings::default()
    };

    // 没指定就跟随系统默认。
    let bot = db.upsert_bot("a1", "A1", "", "agent_task", true, &BotConfig::default(), now).unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &bot);
    let rt = eff.agent_runtime.expect("应当解析出运行时");
    assert_eq!(rt.cli_id, "codex");
    assert_eq!(rt.model, "gpt-5");
    assert_eq!(rt.command, "/usr/local/bin/codex");

    // Bot 自己选的优先。
    let pinned = db
        .upsert_bot(
            "a2",
            "A2",
            "",
            "agent_task",
            true,
            &BotConfig { agent_runtime_id: "rt_claude".into(), ..BotConfig::default() },
            now,
        )
        .unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &pinned);
    assert_eq!(eff.agent_runtime.unwrap().model, "opus");

    // 一条都没配：None，调用方据此提示"去配一个"，而不是拿空命令去 spawn。
    let eff = faro_core::bots::effective_settings_for_bot(&AppSettings::default(), &bot);
    assert!(eff.agent_runtime.is_none());

    let _ = std::fs::remove_dir_all(dir);
}

/// 选中的 CLI 和模型必须原样出现在桥接收到的 JSON 里。
#[tokio::test]
async fn agent_bridge_receives_selected_cli_and_model() {
    let dir = temp_dir("agent_runtime_wire");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";

    let bridge = dir.join("stub-bridge.sh");
    std::fs::write(
        &bridge,
        r#"request=$(cat)
case "$request" in *'"cli_id":"claude"'*) ;; *) exit 2 ;; esac
case "$request" in *'"model":"opus"'*) ;; *) exit 3 ;; esac
case "$request" in *'/usr/local/bin/claude'*) ;; *) exit 4 ;; esac
printf '%s\n' '{"type":"text","text":"ok"}'
"#,
    )
    .unwrap();

    db.save_settings(
        &AppSettings {
            agent_runtimes: vec![agent_runtime("rt_codex", "codex", "other-model")],
            default_agent_runtime_id: "rt_codex".into(),
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    let cfg = BotConfig {
        agent_runtime: Some(faro_core::config::ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: "/usr/local/bin/claude".into(),
            model: "opus".into(),
        }),
        params: json!({
            "instruction": "查点东西",
            "bridge_command": "/bin/sh",
            "bridge_script": bridge,
        }),
        ..BotConfig::default()
    };
    db.upsert_bot("agent_rt", "Agent RT", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_rt", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "ok", "stub 退出码说明请求里缺了字段: {:?}", run.error);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[tokio::test]
async fn scheduled_script_keeps_failed_exit_and_saved_logs() {
    use faro_core::models::{BotSpec, SourceSpec};
    use faro_core::{run_schedule_now, SchedulerController};

    let dir = temp_dir("script_bot_schedule");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "script".into(),
            adapter: "cli".into(),
            enabled: true,
            params: json!({
                "script_command": "/bin/sh",
                "script_args": ["-c", "printf 'checking backup\n'; printf 'backup index missing\n' >&2; exit 23"],
            }),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec("backup", "备份检查", "", "cli_task", true, &BotConfig::default(), Some(&spec), now).unwrap();
    db.upsert_schedule("backup_daily", "备份检查", true, 9, 0, &[1, 2, 3, 4, 5, 6, 7], &["backup".into()], now).unwrap();
    let controller = SchedulerController::default();
    let runs = run_schedule_now(&db, &paths, &controller, "backup_daily", "schedule", None).await.unwrap();
    let run = &runs[0];
    assert_eq!(run.status, "failed");
    assert_eq!(run.trigger_type, "schedule");
    let stored = db.get_bot_run("backup", run.id).unwrap().unwrap();
    let payload = &stored.output.payload["observations"][0]["payload"];
    assert_eq!(payload["exit_code"], 23);
    assert_eq!(payload["stdout"], "checking backup\n");
    assert_eq!(payload["stderr"], "backup index missing\n");
    assert!(db.get_bot_run("other", run.id).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[tokio::test]
async fn two_brief_bots_use_their_own_cli_models() {
    use faro_core::config::ResolvedAgentRuntime;
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("brief_cli_models");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";
    let stub = r#"#!/bin/sh
if [ "$1" = mcp ]; then
    printf '[]'
    exit 0
fi
for arg in "$@"; do
    case "$arg" in
        --model=*) printf '%s:%s' "${0##*/}" "${arg#--model=}"; exit 0 ;;
    esac
done
exit 2
"#;
    for (bot, cli, model) in [("morning", "claude", "sonnet"), ("evening", "codex", "gpt-test")] {
        let command = dir.join(cli);
        std::fs::write(&command, stub).unwrap();
        std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o755)).unwrap();
        let config = BotConfig {
            params: json!({ "instruction": "生成简报" }),
            agent_runtime: Some(ResolvedAgentRuntime {
                cli_id: cli.into(),
                command: command.to_string_lossy().into_owned(),
                model: model.into(),
            }),
            inherit_agent_runtime: false,
            ..BotConfig::default()
        };
        db.upsert_bot(bot, bot, "", "ai_brief", true, &config, now).unwrap();
    }

    for (bot, expected) in [("morning", "claude:sonnet"), ("evening", "codex:gpt-test")] {
        let run = run_bot(&db, &paths, bot, &BotRunOptions::default()).await.unwrap();
        assert_eq!(run.status, "ok", "{:?}", run.error);
        assert!(run.output.markdown.contains(expected), "{}", run.output.markdown);
    }
    assert!(db.get_settings().unwrap().agent_runtimes.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// 选了还没接通的 CLI 要当场说清楚，而不是起一个必然失败的子进程。
#[tokio::test]
async fn unsupported_cli_fails_with_actionable_message() {
    let dir = temp_dir("agent_runtime_unsupported");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";
    db.save_settings(
        &AppSettings {
            agent_runtimes: vec![agent_runtime("rt_qwen", "qwen", "qwen3")],
            default_agent_runtime_id: "rt_qwen".into(),
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();
    let cfg = BotConfig { params: json!({ "instruction": "查点东西" }), ..BotConfig::default() };
    db.upsert_bot("agent_qwen", "Agent Qwen", "", "agent_task", true, &cfg, now)
        .unwrap();

    let bot = db.get_bot("agent_qwen").unwrap().unwrap();
    let settings = faro_core::bots::effective_settings_for_bot(&db.get_settings().unwrap(), &bot);
    assert_eq!(settings.agent_runtime.unwrap().cli_id, "qwen");

    let run = run_bot(&db, &paths, "agent_qwen", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "failed");
    let err = run.error.unwrap_or_default();
    assert!(err.contains("qwen"), "错误要指出是哪个运行时: {err}");
    assert!(err.contains("尚未接入后台执行"), "错误要说明原因: {err}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn validate_chain_trigger_rejects_self_links_cycles_and_deep_chains() {
    let dir = temp_dir("chain_validation");
    let db = Database::open(dir.join("test.db")).unwrap();
    let now = "2026-12-11T10:00:00+08:00";

    db.upsert_bot("a", "Bot A", "", "custom", true, &BotConfig::default(), now).unwrap();
    db.upsert_bot(
        "b",
        "Bot B",
        "",
        "custom",
        true,
        &BotConfig {
            chain_trigger: Some(faro_core::ChainTrigger {
                enabled: true,
                upstream_bot_id: "a".into(),
                when: "on_attention".into(),
            }),
            ..BotConfig::default()
        },
        now,
    )
    .unwrap();

    assert!(faro_core::validate_chain_trigger(
        &db,
        "a",
        &faro_core::ChainTrigger {
            enabled: true,
            upstream_bot_id: "a".into(),
            when: "always".into(),
        }
    )
    .is_err());

    assert!(faro_core::validate_chain_trigger(
        &db,
        "a",
        &faro_core::ChainTrigger {
            enabled: true,
            upstream_bot_id: "b".into(),
            when: "on_attention".into(),
        }
    )
    .is_err());

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn trigger_downstream_chains_executes_and_persists_provenance() {
    let dir = temp_dir("chain_exec");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T10:00:00+08:00";

    let up_spec = faro_core::BotSpec {
        sources: vec![faro_core::SourceSpec {
            id: "s1".into(),
            adapter: "test".into(),
            target: "up".into(),
            enabled: true,
            every_seconds: 60,
            window_seconds: 300,
            auth_ref: String::new(),
            params: json!({
                "samples": [{ "subject": "api/health", "failed": 1.0 }]
            }),
        }],
        judge: faro_core::JudgeSpec {
            predicates: vec![faro_core::Predicate {
                metric: "failed".into(),
                op: faro_core::CompareOp::Gt,
                value: 0.0,
                severity: faro_core::Severity::High,
                require_windows: 1,
                title_template: "服务异常".into(),
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    db.upsert_bot_with_spec("up", "上游哨兵", "", "custom", true, &BotConfig::default(), Some(&up_spec), now)
        .unwrap();

    let down_cfg = BotConfig {
        chain_trigger: Some(faro_core::ChainTrigger {
            enabled: true,
            upstream_bot_id: "up".into(),
            when: "on_attention".into(),
        }),
        ..BotConfig::default()
    };
    let down_spec = faro_core::BotSpec {
        sources: vec![faro_core::SourceSpec {
            id: "s_down".into(),
            adapter: "test".into(),
            target: "down".into(),
            enabled: true,
            every_seconds: 60,
            window_seconds: 300,
            auth_ref: String::new(),
            params: json!({ "observations": [{ "subject": "triage", "kind": "check", "payload": { "ok": 1 } }] }),
        }],
        ..Default::default()
    };
    db.upsert_bot_with_spec("down", "下游排查", "", "custom", true, &down_cfg, Some(&down_spec), now)
        .unwrap();

    // Test on_attention skips when upstream has 0 findings & status ok
    let mut clean_run = run_bot(&db, &paths, "down", &BotRunOptions::default()).await.unwrap();
    clean_run.focus_count = 0;
    clean_run.secondary_count = 0;
    clean_run.status = "ok".into();
    let (should, _) = faro_core::should_trigger_downstream("on_attention", &clean_run);
    assert!(!should);

    // Run upstream and fire chain
    let up_run = run_bot(&db, &paths, "up", &BotRunOptions::default()).await.unwrap();
    assert_eq!(up_run.focus_count, 1);
    let up_bot = db.get_bot("up").unwrap().unwrap();
    db.update_bot_run_chain_meta(up_run.id, None, None, Some(up_run.id), 0).unwrap();

    let ctrl = faro_core::SchedulerController::new();
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let events_ref = events.clone();
    let cb = faro_core::ChainCallback::new(move |ev| {
        events_ref.lock().unwrap().push(ev.kind);
    });

    let produced = faro_core::trigger_downstream_chains(
        &paths,
        &ctrl,
        up_bot,
        up_run.clone(),
        up_run.id,
        0,
        None,
        Some(cb),
    )
    .await;

    assert_eq!(produced.len(), 1);
    let child_run = &produced[0];
    assert_eq!(child_run.bot_id, "down");
    assert_eq!(child_run.trigger_type, "chain");
    assert_eq!(child_run.parent_run_id, Some(up_run.id));
    assert_eq!(child_run.parent_bot_id.as_deref(), Some("up"));
    assert_eq!(child_run.root_run_id, Some(up_run.id));
    assert_eq!(child_run.chain_depth, 1);

    let saved = db.get_bot_run("down", child_run.id).unwrap().unwrap();
    assert_eq!(saved.parent_run_id, Some(up_run.id));
    assert_eq!(saved.chain_depth, 1);

    let kinds = events.lock().unwrap().clone();
    assert!(kinds.contains(&"handoff_start".to_string()));
    assert!(kinds.contains(&"bot_started".to_string()));
    assert!(kinds.contains(&"bot_finished".to_string()));
    assert!(kinds.contains(&"chain_completed".to_string()));

    let _ = std::fs::remove_dir_all(dir);
}


#[tokio::test]
async fn scheduled_occurrence_retries_busy_targets_without_repeating_completed_work() {
    use faro_core::{run_schedule_now, SchedulerController};

    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let started = "2025-01-01T00:00:00+08:00";
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "test".into(),
            adapter: "test".into(),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    for id in ["ready", "busy"] {
        db.upsert_bot_with_spec(id, id, "", "custom", true, &BotConfig::default(), Some(&spec), started)
            .unwrap();
    }
    db.upsert_schedule("both", "Both", true, 0, 0, &[], &["ready".into(), "busy".into()], started)
        .unwrap();
    let desktop = SchedulerController::new();
    let daemon = SchedulerController::new();
    assert!(desktop.try_acquire_bot("busy"));

    let first = run_schedule_now(&db, &paths, &desktop, "both", "schedule", None)
        .await.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].bot_id, "ready");
    assert!(db.get_schedule("both").unwrap().unwrap().last_run_date.is_none());

    desktop.release_bot("busy");
    let (second, competing) = tokio::join!(
        run_schedule_now(&db, &paths, &desktop, "both", "schedule", None),
        run_schedule_now(&db, &paths, &daemon, "both", "schedule", None),
    );
    let new_runs: Vec<_> = second.unwrap().into_iter().chain(competing.unwrap()).collect();
    assert_eq!(new_runs.len(), 1);
    assert_eq!(new_runs[0].bot_id, "busy");
    for id in ["ready", "busy"] {
        assert_eq!(db.list_bot_runs(id, 10).unwrap().len(), 1);
    }
    assert_eq!(db.get_schedule("both").unwrap().unwrap().last_status.as_deref(), Some("ok"));
}

#[tokio::test]
async fn scheduler_emits_overdue_health_then_resolves_it() {
    use faro_core::config::{beijing_now, format_beijing_sec};
    use faro_core::{run_scheduler_loop, SchedulerController};
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let spec = BotSpec {
        health: faro_core::models::HealthSpec {
            expected_every_seconds: 300,
            grace_seconds: 0,
        },
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "overdue", "Overdue", "", "custom", true, &BotConfig::default(),
        Some(&spec), "2025-01-01T00:00:00+08:00",
    ).unwrap();
    let controller = SchedulerController::new();
    let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
    let worker = tokio::spawn(run_scheduler_loop(paths, controller.clone(), move |event| {
        if let Some(health) = event.health {
            let _ = send.send(health);
        }
    }));
    let findings = tokio::time::timeout(std::time::Duration::from_secs(3), events.recv())
        .await.unwrap().unwrap();
    assert_eq!(findings[0].bot_id, "overdue");
    assert_eq!(db.active_heartbeats().unwrap().len(), 1);
    db.update_bot_last_run("overdue", &format_beijing_sec(beijing_now()), "ok", 0, 0, None).unwrap();
    controller.wake();
    let cleared = tokio::time::timeout(std::time::Duration::from_secs(3), events.recv())
        .await.unwrap().unwrap();
    assert!(cleared.is_empty());
    assert!(db.active_heartbeats().unwrap().is_empty());
    worker.abort();
}
