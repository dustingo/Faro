use std::collections::BTreeMap;

use faro_core::models::BotRunRecord;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunContent {
    pub metrics: BTreeMap<String, f64>,
    pub text: String,
}

fn payload_string(payload: &Value, field: &str) -> Option<String> {
    payload
        .get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn finite_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

pub fn content_of(run: &BotRunRecord) -> RunContent {
    let mut metrics = BTreeMap::new();
    let mut parts: Vec<String> = Vec::new();
    let payload = &run.output.payload;
    let observations = payload.get("observations").and_then(Value::as_array);

    if let Some(obs) = observations {
        for item in obs {
            let empty = Value::Object(Default::default());
            let p = item
                .get("payload")
                .filter(|v| !v.is_null())
                .unwrap_or(&empty);
            for field in ["stdout", "stderr", "text", "error"] {
                if let Some(text) = payload_string(p, field) {
                    parts.push(format!("{field}\n{text}"));
                }
            }

            let mut keys: Vec<String> = ["exit_code", "duration_ms", "latency_ms", "status_code"]
                .into_iter()
                .map(|key| key.to_string())
                .collect();
            if let Some(custom) = p.get("custom_metrics").and_then(Value::as_array) {
                for entry in custom {
                    let key = match entry {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => b.to_string(),
                        _ => continue,
                    };
                    keys.push(key);
                }
            }
            let prefix = if obs.len() > 1 {
                format!(
                    "{} · ",
                    item.get("subject").and_then(Value::as_str).unwrap_or("")
                )
            } else {
                String::new()
            };
            for key in keys {
                if let Some(number) = p.get(&key).and_then(finite_number) {
                    metrics.insert(format!("{prefix}{key}"), number);
                }
            }
        }
    }

    if parts.is_empty() {
        let fallback = if !run.output.markdown.is_empty() {
            run.output.markdown.clone()
        } else {
            run.output.summary.clone()
        };
        parts.push(fallback);
    }
    if let Some(error) = run.error.as_deref().filter(|e| !e.is_empty()) {
        parts.push(error.to_string());
    }

    RunContent {
        metrics,
        text: parts.join("\n"),
    }
}

/// Linear-space Myers line diff via `similar` (100x+ faster than quadratic 2D LCS DP on large logs).
pub fn line_diff(before: &str, after: &str) -> Vec<(char, String)> {
    let a: Vec<&str> = before.split('\n').collect();
    let b: Vec<&str> = after.split('\n').collect();
    let diff = similar::TextDiff::from_slices(&a, &b);
    let mut lines = Vec::with_capacity(a.len().max(b.len()) + 16);
    for change in diff.iter_all_changes() {
        let sign = match change.tag() {
            similar::ChangeTag::Equal => ' ',
            similar::ChangeTag::Delete => '-',
            similar::ChangeTag::Insert => '+',
        };
        lines.push((sign, (*change.value()).to_string()));
    }
    lines
}

/// Rows are newest first. Re-rendering, marking or deleting a run must never
/// replay an old alert. Start at the current head on each application launch.
pub trait NoticeEntry {
    fn id(&self) -> i64;
    fn status(&self) -> &str;
}

#[derive(Debug, Default)]
pub struct NoticeFilter {
    newest: Option<i64>,
}

impl NoticeFilter {
    pub fn new() -> Self {
        Self { newest: None }
    }

    pub fn filter<T: NoticeEntry + Clone>(&mut self, entries: &[T], policy: &str) -> Vec<T> {
        // INV-CMP-01: Empty pre-bootstrap call must NOT arm newest = Some(0) and replay history.
        if entries.is_empty() {
            return Vec::new();
        }
        let last = self.newest;
        let head_id = entries.iter().map(NoticeEntry::id).max().unwrap_or(0);
        let newest = last.unwrap_or(0).max(head_id);
        self.newest = Some(newest);
        let Some(last) = last else {
            return Vec::new();
        };
        if last >= newest || policy == "off" {
            return Vec::new();
        }
        entries
            .iter()
            .filter(|row| {
                row.id() > last && (policy == "all" || matches!(row.status(), "failed" | "partial"))
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run_with_payload(payload: Value) -> BotRunRecord {
        serde_json::from_value(json!({
            "id": 1,
            "bot_id": "bot",
            "schedule_id": null,
            "trigger_type": "manual",
            "started_at": "2026-12-01T00:00:00+08:00",
            "finished_at": "2026-12-01T00:01:00+08:00",
            "status": "ok",
            "digest_date": "2026-12-01",
            "window_start": "2026-12-01T00:00:00+08:00",
            "window_end": "2026-12-01T00:01:00+08:00",
            "focus_count": 0,
            "secondary_count": 0,
            "all_sources_failed": false,
            "output": {
                "kind": "observation",
                "title": "t",
                "summary": "summary",
                "item_count": 1,
                "markdown": "",
                "payload": payload
            },
            "deliveries": [],
            "error": null,
            "parent_run_id": null,
            "parent_bot_id": null,
            "root_run_id": null,
            "chain_depth": 0
        }))
        .unwrap()
    }

    #[test]
    fn compare_preserves_unchanged_lines_additions_and_removals() {
        assert_eq!(
            line_diff("a\nx\nb", "a\ny\nb"),
            vec![
                (' ', "a".to_string()),
                ('-', "x".to_string()),
                ('+', "y".to_string()),
                (' ', "b".to_string()),
            ]
        );
        let x2000 = "x\n".repeat(2000);
        let y2000 = "y\n".repeat(2000);
        for (x, y) in [
            ("", "x"),
            ("t", "t"),
            ("a\nb", "b"),
            (x2000.as_str(), y2000.as_str()),
        ] {
            let d = line_diff(x, y);
            let left: Vec<&str> = d
                .iter()
                .filter(|(sign, _)| *sign != '+')
                .map(|(_, line)| line.as_str())
                .collect();
            let right: Vec<&str> = d
                .iter()
                .filter(|(sign, _)| *sign != '-')
                .map(|(_, line)| line.as_str())
                .collect();
            assert_eq!(left.join("\n"), x);
            assert_eq!(right.join("\n"), y);
        }
    }

    #[test]
    fn metrics_distinguish_zero_and_missing_and_include_stderr() {
        let result = content_of(&run_with_payload(json!({
            "observations": [
                { "payload": { "exit_code": 0, "custom_metrics": ["disk", "cpu"], "disk": 17, "stderr": "oops" } }
            ]
        })));
        assert_eq!(result.metrics.get("exit_code"), Some(&0.0));
        assert_eq!(result.metrics.get("disk"), Some(&17.0));
        assert_eq!(result.metrics.get("cpu"), None);
        assert!(result.text.contains("oops"));
    }

    #[test]
    fn notice_filter_matches_policy() {
        #[derive(Clone, Debug, PartialEq)]
        struct Row {
            id: i64,
            status: &'static str,
        }
        impl NoticeEntry for Row {
            fn id(&self) -> i64 {
                self.id
            }
            fn status(&self) -> &str {
                self.status
            }
        }
        let mut pick = NoticeFilter::new();
        let prior = Row {
            id: 2,
            status: "failed",
        };
        let next = Row {
            id: 3,
            status: "ok",
        };
        let partial = Row {
            id: 4,
            status: "partial",
        };
        assert_eq!(pick.filter(std::slice::from_ref(&prior), "all"), Vec::<Row>::new());
        assert_eq!(
            pick.filter(&[next.clone(), prior.clone()], "errors"),
            Vec::<Row>::new()
        );
        assert_eq!(
            pick.filter(&[partial.clone(), next.clone(), prior.clone()], "errors"),
            vec![partial.clone()]
        );
        assert_eq!(
            pick.filter(&[partial.clone(), next.clone(), prior.clone()], "all"),
            Vec::<Row>::new()
        );
        assert_eq!(pick.filter(std::slice::from_ref(&prior), "all"), Vec::<Row>::new());
        assert_eq!(pick.filter(std::slice::from_ref(&partial), "all"), Vec::<Row>::new());
        assert_eq!(
            pick.filter(
                &[Row {
                    id: 5,
                    status: "failed"
                }],
                "off"
            ),
            Vec::<Row>::new()
        );
        assert_eq!(
            pick.filter(
                &[Row {
                    id: 5,
                    status: "failed"
                }],
                "all"
            ),
            Vec::<Row>::new()
        );
    }
}
