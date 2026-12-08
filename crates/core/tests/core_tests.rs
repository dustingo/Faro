use chrono::TimeZone;
use serde_json::json;
use std::collections::BTreeSet;
use vuln_radar_core::config::{beijing_tz, format_beijing_sec, resolve_window, AppSettings, RuntimePaths};
use vuln_radar_core::db::Database;
use vuln_radar_core::digest::build_digest;
use vuln_radar_core::http::{assert_public_ip_literal, HttpClient};
use vuln_radar_core::models::{
    AiBriefParams, BotConfig, BotRunOutput, HttpMonitorParams, HttpMonitorTarget, RawVulnItem,
    RssDigestParams, ScheduleRecord, SourceConfig, SourceRunStat, VulnRadarParams, Vulnerability,
};
use vuln_radar_core::normalize::{
    canonical_identity, is_focus_vulnerability, parse_beijing_date_with_precision,
};
use vuln_radar_core::notifiers::{deliver_digest, deliver_digest_for_bot};
use vuln_radar_core::pipeline::{ensure_initialized, run_bot, BotRunOptions};
use vuln_radar_core::scheduler::{
    is_schedule_due, is_schedule_record_due, next_schedule_run_for, next_schedule_run_for_record,
    next_scheduled_run,
};
use vuln_radar_core::summarizer::verify_summary_grounded;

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
        params: serde_json::to_value(VulnRadarParams {
            source_ids: vec!["ghsa".into()],
            lookback_hours: 48,
            ..VulnRadarParams::default()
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
    assert_eq!(http_run.output.kind, "http_monitor");
    // SSRF block causes check to report failure safely without panicking
    assert_eq!(http_run.status, "failed");
    assert_eq!(http_run.focus_count, 1);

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
