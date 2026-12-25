//! Representative heavy-workload benchmarks for Faro core hot paths.
//!
//! Run with:
//! `cargo test --release -p faro_core --test perf_benchmarks -- --ignored --nocapture`

use std::time::Instant;

use chrono::{Duration, NaiveDate};
use faro_core::db::Database;
use faro_core::models::{BotConfig, BotRunOutput, Severity};
use faro_core::notifiers::{build_feishu_payload, NotificationItem, NotificationMessage};
use faro_core::privacy;
use serde_json::json;

fn make_heavy_output(i: usize, bot_idx: usize) -> BotRunOutput {
    let mut padding = String::with_capacity(16 * 1024);
    for k in 0..256 {
        padding.push_str(&format!(
            "line-{k:03} service=worker-{bot_idx} metric_latency_ms={} status=ok detail=steady_stream_payload_block\n",
            (i + k) % 997
        ));
    }
    let marker = if i % 40 == 0 {
        "关键错误 timeout 告警 触发重试"
    } else if i % 15 == 0 {
        "巡检汇总 正常完成 latency=12ms"
    } else {
        "routine heartbeat healthy check completed"
    };
    let text = format!("# Report #{i}\n\n**Summary**: {marker}\n\n{padding}");
    BotRunOutput {
        kind: "agent".into(),
        title: format!("Report #{i}"),
        summary: marker.into(),
        item_count: usize::from(i % 40 == 0),
        markdown: text.clone(),
        payload: json!({
            "observations": [{
                "source_id": "main",
                "adapter": "agent",
                "subject": format!("bot_{bot_idx}"),
                "payload": {
                    "text": text,
                    "stdout": marker,
                    "stderr": ""
                },
                "metrics": {
                    "latency_ms": (i % 500) as f64,
                    "status_ok": if i % 40 == 0 { 0.0 } else { 1.0 }
                }
            }],
            "delta": if i % 5 == 0 { "changed" } else { "unchanged" },
            "findings": []
        }),
    }
}

fn measure_us<F: FnMut()>(iters: usize, mut f: F) -> f64 {
    // Warmup
    f();
    let t0 = Instant::now();
    for _ in 0..iters {
        f();
    }
    t0.elapsed().as_secs_f64() * 1_000_000.0 / iters as f64
}

#[test]
#[ignore]
fn heavy_core_workload_benchmarks() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let db_path = tmp.path().join("bench.db");
    let db = Database::open(&db_path).expect("open db");

    const NUM_BOTS: usize = 10;
    const NUM_RUNS: usize = 2_000;
    let base_date = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();

    for b in 0..NUM_BOTS {
        let id = format!("bot_{b:02}");
        let name = if b == 3 {
            format!("异常监控机器人_{b:02}")
        } else {
            format!("Service Monitor {b:02}")
        };
        db.upsert_bot(
            &id,
            &name,
            "Heavy benchmark bot",
            "agent_task",
            true,
            &BotConfig::default(),
            "2026-12-01T00:00:00+08:00",
        )
        .expect("upsert bot");
    }

    let seed_t0 = Instant::now();
    for i in 0..NUM_RUNS {
        let b = i % NUM_BOTS;
        let bot_id = format!("bot_{b:02}");
        let day_offset = ((NUM_RUNS - 1 - i) / 80) as i64;
        let date = base_date - Duration::days(day_offset);
        let date_str = date.format("%Y-%m-%d").to_string();
        let ts = format!("{date_str}T{:02}:{:02}:00+08:00", (i / 60) % 24, i % 60);
        let status = if i % 40 == 0 {
            "failed"
        } else if i % 25 == 0 {
            "partial"
        } else {
            "ok"
        };
        let output = make_heavy_output(i, b);
        let run_id = db
            .save_bot_run(
                &bot_id,
                None,
                "scheduled",
                &ts,
                &ts,
                status,
                &date_str,
                &ts,
                &ts,
                usize::from(status == "failed"),
                0,
                status == "failed",
                &output,
                &[],
                if status == "failed" {
                    Some("upstream timeout error")
                } else {
                    None
                },
            )
            .expect("save run");
        if i % 10 == 0 {
            db.mark_run(&bot_id, run_id, Some(true), Some(i % 200 == 0))
                .expect("mark run");
        }
    }
    let seed_ms = seed_t0.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);

    let run_index_empty_us = measure_us(15, || {
        let rows = db.run_index("").expect("run_index empty");
        assert!(!rows.is_empty());
    });
    let run_index_1char_cjk_us = measure_us(5, || {
        let rows = db.run_index("错").expect("run_index 1-char CJK");
        assert!(!rows.is_empty());
    });
    let run_index_2char_cjk_us = measure_us(5, || {
        let rows = db.run_index("错误").expect("run_index 2-char CJK");
        assert!(!rows.is_empty());
    });
    let run_index_fts_us = measure_us(10, || {
        let rows = db.run_index("timeout").expect("run_index fts");
        assert!(!rows.is_empty());
    });
    let overview_stats_us = measure_us(15, || {
        let stats = db.overview_stats(base_date, 14).expect("overview_stats");
        assert_eq!(stats.totals.total(), NUM_RUNS);
    });
    let active_pi_paths_us = measure_us(5, || {
        let paths = db.list_active_pi_session_paths().expect("pi paths");
        assert!(paths.is_empty());
    });
    let latest_slim_map_us = measure_us(15, || {
        let m = db.get_latest_bot_runs_slim_map().expect("slim map");
        assert_eq!(m.len(), NUM_BOTS);
    });
    let db_reopen_us = measure_us(50, || {
        let reopened = Database::open(&db_path).expect("reopen");
        let _ = reopened.path();
    });

    // Streaming redaction storm: 10,000 short/medium leaves with 6 configured secrets
    let ant_tok = ["sk", "ant", "api03", "SuperSecretToken1234567890"].join("-");
    let gh_tok = ["ghp", "1234567890abcdef1234567890abcdef1234"].join("_");
    let slack_tok = ["xoxb", "123456789012", "1234567890123", "SecretTokenValue"].join("-");
    let secrets = [
        ant_tok.clone(),
        gh_tok,
        slack_tok,
        "Bearer my-very-secret-jwt-token-999999999".to_string(),
        "postgres://admin:TopSecretPass@db.internal:5432/prod".to_string(),
        "custom-api-key-value-abcdef987654".to_string(),
    ];
    let leaves: Vec<String> = (0..10_000)
        .map(|i| {
            if i % 500 == 0 {
                format!("Authorization: Bearer {ant_tok} item={i}")
            } else if i % 3 == 0 {
                "assistant".to_string()
            } else if i % 3 == 1 {
                "text_delta".to_string()
            } else {
                format!("token_chunk_{i}_plain_output")
            }
        })
        .collect();
    let redact_10k_us = measure_us(3, || {
        let mut total_len = 0usize;
        for leaf in &leaves {
            let clean = privacy::output(leaf, secrets.iter().map(String::as_str));
            total_len += clean.len();
        }
        assert!(total_len > 0);
    });
    let redactor = privacy::Redactor::new(secrets.iter().map(String::as_str));
    let redactor_10k_us = measure_us(10, || {
        let mut total_len = 0usize;
        for leaf in &leaves {
            let clean = redactor.redact_cow(leaf);
            total_len += clean.len();
        }
        assert!(total_len > 0);
    });

    // Notification payload formatting on large message
    let items: Vec<NotificationItem> = (0..60)
        .map(|i| NotificationItem {
            subject: format!("service-{i}"),
            title: format!("Alert finding #{i} high latency detected"),
            summary: format!(
                "Observed p99 latency {}ms exceeding threshold 200ms on cluster node-{i}",
                300 + i
            ),
            severity: if i % 5 == 0 {
                Severity::Critical
            } else {
                Severity::High
            },
            url: Some(format!("https://example.com/alerts/{i}")),
            observed_at: Some("2026-12-25T12:00:00+08:00".into()),
        })
        .collect();
    let msg = NotificationMessage {
        bot_id: "bot_01".into(),
        bot_name: "Service Monitor 01".into(),
        digest_date: "2026-12-25".into(),
        sent_at: "2026-12-25T12:00:00+08:00".into(),
        summary_line: "60 findings triggered".into(),
        highest_severity: Severity::Critical,
        items,
        markdown: "# Full Digest\n\nDetails...".into(),
        is_normal_report: false,
    };
    let feishu_payload_us = measure_us(50, || {
        let v = build_feishu_payload(&msg);
        assert!(v.is_object());
    });

    // Budget prune benchmark (shrink DB from ~70MB down to 10MB budget)
    let prune_t0 = Instant::now();
    let pruned = db
        .prune_runs_to_db_budget(10 * 1024 * 1024)
        .expect("prune budget");
    let prune_budget_ms = prune_t0.elapsed().as_secs_f64() * 1000.0;

    let report = json!({
        "dataset": {
            "num_bots": NUM_BOTS,
            "num_runs": NUM_RUNS,
            "db_bytes": db_bytes,
            "seed_ms": (seed_ms * 100.0).round() / 100.0,
        },
        "benchmarks_us": {
            "run_index_empty": (run_index_empty_us * 10.0).round() / 10.0,
            "run_index_1char_cjk": (run_index_1char_cjk_us * 10.0).round() / 10.0,
            "run_index_2char_cjk": (run_index_2char_cjk_us * 10.0).round() / 10.0,
            "run_index_fts_timeout": (run_index_fts_us * 10.0).round() / 10.0,
            "overview_stats": (overview_stats_us * 10.0).round() / 10.0,
            "list_active_pi_session_paths": (active_pi_paths_us * 10.0).round() / 10.0,
            "get_latest_bot_runs_slim_map": (latest_slim_map_us * 10.0).round() / 10.0,
            "database_open_cached": (db_reopen_us * 10.0).round() / 10.0,
            "privacy_redact_10k_leaves": (redact_10k_us * 10.0).round() / 10.0,
            "privacy_redactor_10k_leaves": (redactor_10k_us * 10.0).round() / 10.0,
            "feishu_payload_60_items": (feishu_payload_us * 10.0).round() / 10.0,
            "prune_runs_to_budget_ms": (prune_budget_ms * 100.0).round() / 100.0,
            "pruned_count": pruned,
        }
    });
    println!("BENCHMARK_JSON={}", serde_json::to_string_pretty(&report).unwrap());
}
