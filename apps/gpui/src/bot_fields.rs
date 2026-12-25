use std::collections::BTreeMap;

use serde_json::{Number, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Textarea,
    Password,
    Checkbox,
    Number,
    Lines,
    Arguments,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldValue {
    Str(&'static str),
    Num(f64),
    Bool(bool),
}

#[derive(Clone, Copy, Debug)]
pub struct FieldDef {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub fallback: Option<FieldValue>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

const HTTP_PROBE_FIELDS: &[FieldDef] = &[
    FieldDef {
        key: "name",
        label: "目标名称",
        kind: FieldKind::Text,
        fallback: None,
        min: None,
        max: None,
    },
    FieldDef {
        key: "expect_status",
        label: "预期 HTTP 状态码",
        kind: FieldKind::Number,
        fallback: Some(FieldValue::Num(200.0)),
        min: Some(100.0),
        max: Some(599.0),
    },
    FieldDef {
        key: "keyword",
        label: "响应正文需要包含的关键词",
        kind: FieldKind::Text,
        fallback: None,
        min: None,
        max: None,
    },
    FieldDef {
        key: "timeout_seconds",
        label: "请求超时秒数（留空用全局设置）",
        kind: FieldKind::Number,
        fallback: None,
        min: Some(1.0),
        max: Some(120.0),
    },
];

const CLI_FIELDS: &[FieldDef] = &[
    FieldDef {
        key: "stop_on_failure",
        label: "某一步失败后停止",
        kind: FieldKind::Checkbox,
        fallback: Some(FieldValue::Bool(true)),
        min: None,
        max: None,
    },
    FieldDef {
        key: "max_output_chars",
        label: "每步最大输出字符数",
        kind: FieldKind::Number,
        fallback: Some(FieldValue::Num(20000.0)),
        min: Some(1.0),
        max: Some(200000.0),
    },
];

const AGENT_FIELDS: &[FieldDef] = &[FieldDef {
    key: "instruction",
    label: "Agent 任务指令",
    kind: FieldKind::Textarea,
    fallback: None,
    min: None,
    max: None,
}];

pub fn fields_by_source(kind: &str) -> Option<&'static [FieldDef]> {
    match kind {
        "http-probe" => Some(HTTP_PROBE_FIELDS),
        "cli" => Some(CLI_FIELDS),
        "agent" => Some(AGENT_FIELDS),
        _ => None,
    }
}

/// Kani-verified (`proof_inv_field_01`): rejects `2^63` (`9223372036854775808.0`) which
/// silently saturated to `i64::MAX` under `value <= i64::MAX as f64`.
fn json_number(value: f64) -> Value {
    if value.is_finite()
        && value.fract() == 0.0
        && value >= (i64::MIN as f64)
        && value < 9223372036854775808.0
    {
        Value::Number(Number::from(value as i64))
    } else {
        Number::from_f64(value)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

fn js_to_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
            }
        }
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
}

/// Clamp numeric values back into the field's allowed range before rendering.
pub fn coerce_params(kind: &str, params: &Value) -> Value {
    let Some(fields) = fields_by_source(kind) else {
        return params.clone();
    };
    let Value::Object(map) = params else {
        return params.clone();
    };
    let mut out = map.clone();
    for field in fields {
        if field.kind != FieldKind::Number {
            continue;
        }
        let raw = out.get(field.key).cloned();
        let Some(raw) = raw else {
            continue;
        };
        if raw.is_null() || matches!(&raw, Value::String(s) if s.trim().is_empty()) {
            continue;
        }
        match js_to_number(&raw) {
            None => {
                out.remove(field.key);
            }
            Some(n) => {
                let clamped = if let Some(min) = field.min {
                    if n < min {
                        min
                    } else {
                        n
                    }
                } else {
                    n
                };
                let clamped = if let Some(max) = field.max {
                    if clamped > max {
                        max
                    } else {
                        clamped
                    }
                } else {
                    clamped
                };
                out.insert(field.key.to_string(), json_number(clamped));
            }
        }
    }
    Value::Object(out)
}

pub fn clamp_number(field: &FieldDef, value: f64) -> f64 {
    let mut n = value;
    if let Some(min) = field.min {
        n = n.max(min);
    }
    if let Some(max) = field.max {
        n = n.min(max);
    }
    n
}

pub fn is_shell_command(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return false;
    }
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    matches!(
        base.to_ascii_lowercase().as_str(),
        "sh" | "bash" | "zsh" | "dash" | "ksh"
    )
}

/// True for the direct-script shape of a CLI source (`script_command` string or no steps).
pub fn is_cli_script_params(params: &Value) -> bool {
    let script_command = params
        .get("script_command")
        .map(Value::is_string)
        .unwrap_or(false);
    let steps_empty_or_missing = params
        .get("steps")
        .and_then(Value::as_array)
        .map(|steps| steps.is_empty())
        .unwrap_or(true);
    script_command || steps_empty_or_missing
}

fn split_lines_crlf(raw: &str) -> Vec<&str> {
    raw.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

pub fn parse_arguments_text(
    raw: &str,
    previous: Option<&[String]>,
    initial_text: Option<&str>,
    command: Option<&str>,
) -> Vec<String> {
    if let (Some(initial), Some(prev)) = (initial_text, previous) {
        if raw == initial {
            return prev.to_vec();
        }
    }
    if raw.is_empty() {
        return Vec::new();
    }
    let lines = split_lines_crlf(raw);
    if lines.len() > 2 {
        let first = lines[0].trim();
        let is_c_flag = first.len() >= 2
            && first.starts_with('-')
            && first.ends_with('c')
            && first[1..].chars().all(|ch| ch.is_ascii_alphabetic());
        let shell_command = command.map(is_shell_command).unwrap_or(false);
        let previous_c = previous
            .map(|prev| prev.len() == 2 && prev[0] == lines[0])
            .unwrap_or(false);
        if is_c_flag && (shell_command || previous_c) {
            return vec![lines[0].to_string(), lines[1..].join("\n")];
        }
    }
    lines.into_iter().map(String::from).collect()
}

fn is_env_name_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_env_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if is_env_name_start(first) => chars.all(is_env_name_char),
        _ => false,
    }
}

fn starts_valid_assignment(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        Some(first) if is_env_name_start(first) => {}
        _ => return false,
    }
    for ch in chars.by_ref() {
        if ch == '=' {
            return true;
        }
        if !is_env_name_char(ch) {
            return false;
        }
    }
    false
}

fn starts_export_assignment(rest: &str) -> bool {
    let Some(after) = rest.strip_prefix("export") else {
        return false;
    };
    let after = after.trim_start_matches(|ch: char| ch.is_whitespace());
    if after.len() == rest.len() - "export".len() {
        return false;
    }
    starts_valid_assignment(after)
}

fn strip_export_prefix(part: &str) -> &str {
    if let Some(after) = part.strip_prefix("export") {
        let trimmed = after.trim_start_matches(|ch: char| ch.is_whitespace());
        if trimmed.len() < after.len() {
            return trimmed;
        }
    }
    part
}

fn split_env_line(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == q && (i == 0 || chars[i - 1] != '\\') {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if ch == ' ' || ch == '\t' || ch == ';' {
            let mut j = i;
            while j < chars.len() && (chars[j] == ' ' || chars[j] == '\t' || chars[j] == ';') {
                j += 1;
            }
            let rest: String = chars[j..].iter().collect();
            let seg: String = chars[start..i].iter().collect();
            let is_export_next = starts_export_assignment(&rest);
            let seg_body = strip_export_prefix(seg.trim());
            let is_compact_pair =
                !seg_body.chars().any(|c| c.is_whitespace()) && starts_valid_assignment(&rest);
            if seg.contains('=') && (is_export_next || is_compact_pair) {
                out.push(seg.trim().to_string());
                start = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    let tail: String = chars[start..].iter().collect();
    let tail = tail.trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

fn unwrap_env_value(val: &str) -> String {
    let trimmed = val.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() >= 2
        && ((chars[0] == '"' && chars[chars.len() - 1] == '"')
            || (chars[0] == '\'' && chars[chars.len() - 1] == '\''))
    {
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    val.to_string()
}

/// Parses `KEY=value` lines and also tolerates shell-style single-line pastes
/// such as `export HTTPS_PROXY=... HTTP_PROXY=... NO_PROXY=...`.
pub fn parse_env_text(raw: &str, validate: bool) -> Result<BTreeMap<String, String>, String> {
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    for raw_line in split_lines_crlf(raw) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        for part in split_env_line(trimmed) {
            let cleaned = strip_export_prefix(&part);
            let pos = cleaned.find('=');
            let key = match pos {
                Some(index) if index > 0 => cleaned[..index].trim().to_string(),
                _ => String::new(),
            };
            if validate
                && (pos.map(|index| index < 1).unwrap_or(true)
                    || !is_valid_env_name(&key)
                    || env.contains_key(&key))
            {
                return Err("环境变量需为 KEY=value，每行一个且名称不能重复".to_string());
            }
            if let Some(index) = pos {
                if index > 0 && is_valid_env_name(&key) {
                    env.insert(key, unwrap_env_value(&cleaned[index + 1..]));
                }
            }
        }
    }
    Ok(env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn script_arguments_preserve_order_spaces_and_empty_lines() {
        assert_eq!(
            parse_arguments_text(
                "--target\n/Volumes/backup/",
                Some(&["--target".to_string(), "/Volumes/backup/".to_string()]),
                Some("--target\n/Volumes/backup/"),
                None,
            ),
            vec!["--target", "/Volumes/backup/"]
        );
        assert_eq!(
            parse_arguments_text("", Some(&["".to_string()]), Some(""), None),
            vec![""]
        );
        assert_eq!(
            parse_arguments_text(
                "\n foo ",
                Some(&["".to_string(), " foo ".to_string()]),
                Some("\n foo "),
                None,
            ),
            vec!["", " foo "]
        );
        assert_eq!(
            parse_arguments_text("--flag\n  spaced  \n\nlast", None, None, None),
            vec!["--flag", "  spaced  ", "", "last"]
        );
        assert!(parse_arguments_text("", None, None, None).is_empty());
    }

    #[test]
    fn shell_c_multiline_scripts_stay_two_argv_elements() {
        assert_eq!(
            parse_arguments_text(
                "-c\nset -eu\necho hi\ncargo sweep --all",
                Some(&["-c".to_string(), "set -eu\necho hi".to_string()]),
                Some("-c\nset -eu\necho hi"),
                Some("/bin/sh"),
            ),
            vec!["-c", "set -eu\necho hi\ncargo sweep --all"]
        );
        assert_eq!(
            parse_arguments_text("-c\necho a\necho b", None, None, Some("/bin/bash")),
            vec!["-c", "echo a\necho b"]
        );
        assert_eq!(
            parse_arguments_text("-c\nfoo\nbar", None, None, Some("/usr/bin/mytool")),
            vec!["-c", "foo", "bar"]
        );
    }

    #[test]
    fn env_parser_splits_shell_style_pastes() {
        assert_eq!(
            parse_env_text(
                "HTTPS_PROXY=http://127.0.0.1:10808 HTTP_PROXY=http://127.0.0.1:10808 NO_PROXY=localhost,127.0.0.1,::1",
                true,
            )
            .unwrap(),
            BTreeMap::from([
                (
                    "HTTPS_PROXY".to_string(),
                    "http://127.0.0.1:10808".to_string()
                ),
                (
                    "HTTP_PROXY".to_string(),
                    "http://127.0.0.1:10808".to_string()
                ),
                (
                    "NO_PROXY".to_string(),
                    "localhost,127.0.0.1,::1".to_string()
                ),
            ])
        );
        assert_eq!(
            parse_env_text(
                "export https_proxy=http://127.0.0.1:7890; export http_proxy=http://127.0.0.1:7890",
                true,
            )
            .unwrap(),
            BTreeMap::from([
                (
                    "https_proxy".to_string(),
                    "http://127.0.0.1:7890".to_string()
                ),
                (
                    "http_proxy".to_string(),
                    "http://127.0.0.1:7890".to_string()
                ),
            ])
        );
    }

    #[test]
    fn env_parser_preserves_spaces_quotes_and_git_ssh_command() {
        assert_eq!(
            parse_env_text(
                "GREETING=hello world\nAPI_URL=https://example.com?a=1&b=2\nQUOTED=\"x=1 y=2\"",
                true,
            )
            .unwrap(),
            BTreeMap::from([
                ("GREETING".to_string(), "hello world".to_string()),
                (
                    "API_URL".to_string(),
                    "https://example.com?a=1&b=2".to_string()
                ),
                ("QUOTED".to_string(), "x=1 y=2".to_string()),
            ])
        );
        let cmd = "ssh -o Hostname=ssh.github.com -o Port=443 -o StrictHostKeyChecking=accept-new -o ConnectTimeout=10";
        assert_eq!(
            parse_env_text(&format!("GIT_SSH_COMMAND={cmd}"), true).unwrap(),
            BTreeMap::from([("GIT_SSH_COMMAND".to_string(), cmd.to_string())])
        );
    }

    #[test]
    fn env_parser_validates_names_and_duplicates() {
        assert!(parse_env_text("NO_EQUALS", true).is_err());
        assert!(parse_env_text("1BAD=x", true).is_err());
        assert!(parse_env_text("A=1\nA=2", true).is_err());
        assert_eq!(
            parse_env_text("# comment\n\nA=1\nA=2", false).unwrap(),
            BTreeMap::from([("A".to_string(), "2".to_string())])
        );
        assert_eq!(
            parse_env_text(
                "export HTTPS_PROXY=http://127.0.0.1:7890 HTTP_PROXY=http://127.0.0.1:7890 NO_PROXY=localhost",
                true
            )
            .unwrap(),
            BTreeMap::from([
                ("HTTPS_PROXY".to_string(), "http://127.0.0.1:7890".to_string()),
                ("HTTP_PROXY".to_string(), "http://127.0.0.1:7890".to_string()),
                ("NO_PROXY".to_string(), "localhost".to_string()),
            ])
        );
    }

    #[test]
    fn field_defs_and_coercion_clamp_numbers() {
        assert_eq!(fields_by_source("http-probe").unwrap().len(), 4);
        assert!(fields_by_source("unknown").is_none());
        let coerced = coerce_params(
            "http-probe",
            &json!({"expect_status": 999, "timeout_seconds": 0, "keyword": "ok"}),
        );
        assert_eq!(coerced["expect_status"], json!(599));
        assert_eq!(coerced["timeout_seconds"], json!(1));
        assert_eq!(coerced["keyword"], json!("ok"));
        let cleaned = coerce_params(
            "http-probe",
            &json!({"expect_status": "not-a-number", "timeout_seconds": ""}),
        );
        assert!(cleaned.get("expect_status").is_none());
        assert_eq!(cleaned["timeout_seconds"], json!(""));
        assert!(is_shell_command("/bin/zsh"));
        assert!(!is_shell_command("/usr/bin/mytool"));
        assert!(is_cli_script_params(&json!({"script_command": "echo"})));
        assert!(is_cli_script_params(&json!({"steps": []})));
        assert!(!is_cli_script_params(&json!({"steps": [{"tool_id": "t"}]})));
    }
}
