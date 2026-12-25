//! Property-based, stateful, and static regression tests for `apps/gpui`
//! plus GPUI hot-path workload benchmarks (`#[ignore]`).

use std::time::Instant;

use alacritty_terminal::term::TermMode;
use gpui::Modifiers;
use proptest::prelude::*;
use serde_json::json;

use crate::bot_fields::{coerce_params, parse_env_text};
use crate::comparison::{line_diff, NoticeFilter};
use crate::markdown::{split_markdown_segments, strip_markdown_excerpt};
use crate::terminal::{
    alt_scroll_bytes, encode_mouse_report, is_safe_hyperlink_url, sanitize_bracketed_paste,
    TerminalSession,
};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// H12a (`c2e7660`): Bracketed paste sanitization must strip all paste-breakout
    /// escape sequences across arbitrary UTF-8 strings.
    #[test]
    fn prop_bracketed_paste_never_breaks_out(raw in ".*") {
        let clean = sanitize_bracketed_paste(&raw);
        let csi_end = "\u{9b}201~";
        let csi_start = "\u{9b}200~";
        prop_assert!(!clean.contains("\x1b[201~"));
        prop_assert!(!clean.contains("\x1b[200~"));
        prop_assert!(!clean.contains(csi_end));
        prop_assert!(!clean.contains(csi_start));
    }

    /// H12b & OCR #6: Terminal & Markdown hyperlink allowlist only permits http/https.
    #[test]
    fn prop_hyperlink_allowlist_blocks_dangerous_schemes(
        scheme in prop::sample::select(vec!["file", "javascript", "ssh", "vscode", "data", "ftp", "smb"]),
        rest in "[a-zA-Z0-9_./:-]{1,40}"
    ) {
        let bad = format!("{scheme}://{rest}");
        prop_assert!(!is_safe_hyperlink_url(&bad), "allowed unsafe url: {bad}");
        let good = format!("https://example.com/{rest}");
        prop_assert!(is_safe_hyperlink_url(&good), "rejected safe url: {good}");
    }

    /// H12c: X10 mouse encoding produces exact 6-byte raw sequences (never UTF-8 mangled).
    #[test]
    fn prop_x10_mouse_encoding_raw_bytes(
        col in 0usize..222,
        row in 0i32..222,
        btn in 0u8..3
    ) {
        let bytes = encode_mouse_report(
            col,
            row,
            btn,
            true,
            Modifiers::default(),
            TermMode::MOUSE_REPORT_CLICK,
        )
        .expect("x10 mouse packet");
        prop_assert_eq!(bytes.len(), 6);
        prop_assert_eq!(&bytes[..3], b"\x1b[M");
        prop_assert_eq!(bytes[4], (col + 1 + 32) as u8);
        prop_assert_eq!(bytes[5], (row as usize + 1 + 32) as u8);
    }

    /// H16 & OCR #26c: Env parsing round-trips clean key-value maps and preserves
    /// inner `=` inside values (e.g. `GIT_SSH_COMMAND=ssh -o StrictHostKeyChecking=no`).
    #[test]
    fn prop_env_text_roundtrip_and_export_prefix(
        key in "[A-Z][A-Z0-9_]{1,12}",
        val in "[a-zA-Z0-9_./:-]{1,24}"
    ) {
        let text = format!("{key}={val}");
        let parsed = parse_env_text(&text, false).expect("parse plain env");
        prop_assert_eq!(parsed.get(&key), Some(&val));

        let with_export = format!("export {key}={val}");
        let parsed_exp = parse_env_text(&with_export, false).expect("parse export env");
        prop_assert_eq!(parsed_exp.get(&key), Some(&val));

        let expected_ssh = format!("ssh -o StrictHostKeyChecking={val}");
        let inner_eq = format!("GIT_SSH_COMMAND={expected_ssh}");
        let parsed_ssh = parse_env_text(&inner_eq, false).expect("parse inner eq");
        prop_assert_eq!(parsed_ssh.get("GIT_SSH_COMMAND"), Some(&expected_ssh));
    }

    /// Bonus 1 (`f6acfd9`): `coerce_params` for `http-probe` always clamps timeout <= 120.
    #[test]
    fn prop_coerce_params_http_probe_timeout_bounded(t in -1000i64..10_000i64) {
        let input = json!({"timeout_seconds": t});
        let out = coerce_params("http-probe", &input);
        if let Some(v) = out.get("timeout_seconds").and_then(|v| v.as_i64()) {
            prop_assert!((1..=120).contains(&v), "out-of-bounds http timeout: {v}");
        }
    }

    /// OCR #13: Terminal session never panics across arbitrary sequences of feed/resize/clear/copy.
    #[test]
    fn prop_terminal_session_resize_copy_never_panics(
        ops in prop::collection::vec(
            (0u8..4, 2u16..140, 2u16..50, "[a-zA-Z0-9 中文\n\r]{0,80}"),
            1..20
        )
    ) {
        let mut session = TerminalSession::new("test-sess".into(), 80, 24);
        for (kind, cols, rows, text) in ops {
            match kind {
                0 => { let _ = session.feed(text.as_bytes()); }
                1 => { session.clear_screen(); }
                2 => { let _ = session.copy_selection(); }
                _ => {
                    // Exercise bounded resize + feed + copy
                    let _ = session.feed(format!("\x1b[8;{rows};{cols}t{text}").as_bytes());
                    let _ = session.copy_selection();
                }
            }
        }
    }

    /// Diff property: Applying `line_diff(a, b)` reconstructs both `a` and `b` exactly.
    #[test]
    fn prop_line_diff_exact_reconstruction(
        a in prop::collection::vec("[a-z0-9 ]{0,20}", 1..40),
        b in prop::collection::vec("[a-z0-9 ]{0,20}", 1..40),
    ) {
        let sa = a.join("\n");
        let sb = b.join("\n");
        let diff = line_diff(&sa, &sb);
        let recon_a: Vec<&str> = diff.iter().filter(|(k, _)| *k == ' ' || *k == '-').map(|(_, s)| s.as_str()).collect();
        let recon_b: Vec<&str> = diff.iter().filter(|(k, _)| *k == ' ' || *k == '+').map(|(_, s)| s.as_str()).collect();
        let exp_a: Vec<&str> = sa.split('\n').collect();
        let exp_b: Vec<&str> = sb.split('\n').collect();
        prop_assert_eq!(recon_a, exp_a);
        prop_assert_eq!(recon_b, exp_b);
    }

    /// Markdown parser & excerpt stripper never panic on arbitrary Unicode inputs.
    #[test]
    fn prop_markdown_never_panics(raw in ".*") {
        let _ = split_markdown_segments(&raw);
        let excerpt = strip_markdown_excerpt(Some(&raw));
        prop_assert!(excerpt.chars().count() <= 200);
    }
}

/// OCR #26i: Static CSS check ensuring every `var(--foo)` in `site/styles.css` is defined.
#[test]
fn static_site_css_variables_all_defined() {
    let css_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/styles.css");
    let css = std::fs::read_to_string(&css_path).expect("read site/styles.css");
    let mut defined = std::collections::HashSet::new();
    for line in css.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("--") {
            if let Some((name, _)) = trimmed.split_once(':') {
                defined.insert(name.trim().to_string());
            }
        }
    }
    let mut rest = css.as_str();
    while let Some(idx) = rest.find("var(--") {
        rest = &rest[idx + 4..];
        let close = rest.find(')').unwrap_or(rest.len());
        let inside = &rest[..close];
        if inside.contains(',') {
            continue; // explicit fallback provided (e.g. runtime JS var)
        }
        let var_name = inside.trim();
        assert!(
            defined.contains(var_name),
            "undefined CSS custom property `{var_name}` in site/styles.css"
        );
    }
}

/// GPUI compute hot-path benchmarks (diff, markdown excerpt stripping, markdown parsing).
/// Run with: `cargo test --release -p faro_gpui gpui_hot_path_benchmarks -- --ignored --nocapture`
#[test]
#[ignore]
fn gpui_hot_path_benchmarks() {
    // 1. 1,100-line report diff with edits near BOTH start and end (worst-case for 2D LCS DP)
    let before: String = (0..1_100)
        .map(|i| format!("row-{i:04} service=api-gw latency={}ms status=ok", i % 200))
        .collect::<Vec<_>>()
        .join("\n");
    let after: String = (0..1_100)
        .map(|i| {
            if i == 1 || i == 1_098 || i % 97 == 0 {
                format!("row-{i:04} service=api-gw latency={}ms status=ALERT", (i + 99) % 500)
            } else {
                format!("row-{i:04} service=api-gw latency={}ms status=ok", i % 200)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let t0 = Instant::now();
    for _ in 0..3 {
        let d = line_diff(&before, &after);
        assert!(!d.is_empty());
    }
    let line_diff_2k_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / 3.0;

    // 2. 1,500x strip_markdown_excerpt (simulating 25 bots x 60fps = 1 second of rail rendering)
    let sample_md = "# Daily Report\n\n**Status**: [Service API](https://example.com) latency `42ms` > **threshold** ~~old~~\n- Check `db-primary` OK\n- Queue depth: 12\n";
    let t1 = Instant::now();
    for _ in 0..1_500 {
        let s = strip_markdown_excerpt(Some(sample_md));
        assert!(!s.is_empty());
    }
    let strip_1500_us = t1.elapsed().as_secs_f64() * 1_000_000.0;

    // 3. Large markdown parse (300 lines with tables, headings, code fences)
    let mut big_md = String::with_capacity(24 * 1024);
    for i in 0..30 {
        big_md.push_str(&format!("## Section {i}\n\nSummary for **service-{i}** with `code_{i}` and [link](https://example.com/{i}).\n\n| Metric | Value |\n|---|---|\n| p99 | {i}0ms |\n| err | 0.{i}% |\n\n```json\n{{\"id\": {i}}}\n```\n\n"));
    }
    let t2 = Instant::now();
    for _ in 0..50 {
        let b = split_markdown_segments(&big_md);
        assert!(!b.is_empty());
    }
    let md_parse_us = t2.elapsed().as_secs_f64() * 1_000_000.0 / 50.0;

    // Keep unused imports exercised
    let _ = alt_scroll_bytes(1);
    let _ = NoticeFilter::default();

    println!(
        "GPUI_BENCH_JSON={}",
        serde_json::to_string_pretty(&json!({
            "line_diff_2000_lines_us": (line_diff_2k_us * 10.0).round() / 10.0,
            "strip_markdown_excerpt_1500x_us": (strip_1500_us * 10.0).round() / 10.0,
            "parse_markdown_blocks_large_us": (md_parse_us * 10.0).round() / 10.0,
        }))
        .unwrap()
    );
}
