use std::collections::BTreeMap;
use serde_json::{Number, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind { Text, Textarea, Password, Checkbox, Number, Lines, Arguments }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldValue { Str(&'static str), Num(f64), Bool(bool) }

#[derive(Clone, Copy, Debug)]
pub struct FieldDef {
    pub key: &'static str, pub label: &'static str, pub kind: FieldKind,
    pub fallback: Option<FieldValue>, pub min: Option<f64>, pub max: Option<f64>,
}

const fn fd(key: &'static str, label: &'static str, kind: FieldKind, fallback: Option<FieldValue>, min: Option<f64>, max: Option<f64>) -> FieldDef {
    FieldDef { key, label, kind, fallback, min, max }
}

const HTTP_PROBE_FIELDS: &[FieldDef] = &[
    fd("name", "目标名称", FieldKind::Text, None, None, None),
    fd("expect_status", "预期 HTTP 状态码", FieldKind::Number, Some(FieldValue::Num(200.0)), Some(100.0), Some(599.0)),
    fd("keyword", "响应正文需要包含的关键词", FieldKind::Text, None, None, None),
    fd("timeout_seconds", "请求超时秒数（留空用全局设置）", FieldKind::Number, None, Some(1.0), Some(120.0)),
];
const CLI_FIELDS: &[FieldDef] = &[
    fd("stop_on_failure", "某一步失败后停止", FieldKind::Checkbox, Some(FieldValue::Bool(true)), None, None),
    fd("max_output_chars", "每步最大输出字符数", FieldKind::Number, Some(FieldValue::Num(20000.0)), Some(1.0), Some(200000.0)),
];
const AGENT_FIELDS: &[FieldDef] = &[fd("instruction", "Agent 任务指令", FieldKind::Textarea, None, None, None)];

pub fn fields_by_source(kind: &str) -> Option<&'static [FieldDef]> {
    match kind { "http-probe" => Some(HTTP_PROBE_FIELDS), "cli" => Some(CLI_FIELDS), "agent" => Some(AGENT_FIELDS), _ => None }
}

/// Kani-verified (`proof_inv_field_01`): rejects `2^63` (`9223372036854775808.0`) which
/// silently saturated to `i64::MAX` under `value <= i64::MAX as f64`.
fn json_number(v: f64) -> Value {
    if v.is_finite() && v.fract() == 0.0 && v >= (i64::MIN as f64) && v < 9223372036854775808.0 {
        Value::Number(Number::from(v as i64))
    } else {
        Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
    }
}

fn js_to_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::String(s) => { let t = s.trim(); if t.is_empty() { Some(0.0) } else { t.parse().ok().filter(|n: &f64| n.is_finite()) } }
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
}

pub fn clamp_number(field: &FieldDef, mut n: f64) -> f64 {
    if let Some(min) = field.min { n = n.max(min); }
    if let Some(max) = field.max { n = n.min(max); }
    n
}

pub fn coerce_params(kind: &str, params: &Value) -> Value {
    let (Some(fields), Value::Object(map)) = (fields_by_source(kind), params) else { return params.clone() };
    let mut out = map.clone();
    for f in fields.iter().filter(|f| f.kind == FieldKind::Number) {
        let Some(raw) = out.get(f.key).cloned() else { continue };
        if raw.is_null() || matches!(&raw, Value::String(s) if s.trim().is_empty()) { continue; }
        match js_to_number(&raw) {
            None => { out.remove(f.key); }
            Some(n) => { out.insert(f.key.into(), json_number(clamp_number(f, n))); }
        }
    }
    Value::Object(out)
}

pub fn is_shell_command(command: &str) -> bool {
    let t = command.trim();
    if t.is_empty() { return false; }
    let base = t.rsplit(['/', '\\']).next().unwrap_or(t);
    matches!(base.to_ascii_lowercase().as_str(), "sh" | "bash" | "zsh" | "dash" | "ksh")
}

pub fn is_cli_script_params(params: &Value) -> bool {
    params.get("script_command").is_some_and(Value::is_string)
        || params.get("steps").and_then(Value::as_array).is_none_or(Vec::is_empty)
}

fn split_lines_crlf(raw: &str) -> Vec<&str> { raw.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect() }

pub fn parse_arguments_text(raw: &str, previous: Option<&[String]>, initial_text: Option<&str>, command: Option<&str>) -> Vec<String> {
    if let (Some(init), Some(prev)) = (initial_text, previous) { if raw == init { return prev.to_vec(); } }
    if raw.is_empty() { return Vec::new(); }
    let lines = split_lines_crlf(raw);
    if lines.len() > 2 {
        let first = lines[0].trim();
        let is_c = first.len() >= 2 && first.starts_with('-') && first.ends_with('c') && first[1..].chars().all(|c| c.is_ascii_alphabetic());
        let prev_c = previous.is_some_and(|p| p.len() == 2 && p[0] == lines[0]);
        if is_c && (command.is_some_and(is_shell_command) || prev_c) {
            return vec![lines[0].into(), lines[1..].join("\n")];
        }
    }
    lines.into_iter().map(String::from).collect()
}

fn is_env_start(c: char) -> bool { c.is_ascii_alphabetic() || c == '_' }
fn is_env_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' }
fn is_valid_env_name(name: &str) -> bool { let mut cs = name.chars(); cs.next().is_some_and(is_env_start) && cs.all(is_env_char) }
fn starts_valid_assignment(rest: &str) -> bool {
    let mut cs = rest.chars();
    if !cs.next().is_some_and(is_env_start) { return false; }
    for c in cs { if c == '=' { return true; } else if !is_env_char(c) { return false; } }
    false
}
fn strip_export_prefix(s: &str) -> &str {
    s.strip_prefix("export").map(|r| r.trim_start()).filter(|r| r.len() + 6 < s.len()).unwrap_or(s)
}
fn starts_export_assignment(rest: &str) -> bool {
    let trimmed = strip_export_prefix(rest);
    trimmed.len() < rest.len() && starts_valid_assignment(trimmed)
}

fn split_env_line(line: &str) -> Vec<String> {
    let cs: Vec<char> = line.chars().collect();
    let (mut out, mut quote, mut start, mut i) = (Vec::new(), None::<char>, 0usize, 0usize);
    while i < cs.len() {
        let c = cs[i];
        if let Some(q) = quote { if c == q && (i == 0 || cs[i - 1] != '\\') { quote = None; } i += 1; continue; }
        if c == '"' || c == '\'' { quote = Some(c); i += 1; continue; }
        if matches!(c, ' ' | '\t' | ';') {
            let mut j = i;
            while j < cs.len() && matches!(cs[j], ' ' | '\t' | ';') { j += 1; }
            let rest: String = cs[j..].iter().collect();
            let seg: String = cs[start..i].iter().collect();
            let compact = !strip_export_prefix(seg.trim()).chars().any(char::is_whitespace) && starts_valid_assignment(&rest);
            if seg.contains('=') && (starts_export_assignment(&rest) || compact) {
                out.push(seg.trim().into()); start = j; i = j; continue;
            }
        }
        i += 1;
    }
    let tail: String = cs[start..].iter().collect();
    if !tail.trim().is_empty() { out.push(tail.trim().into()); }
    out
}

fn unwrap_env_value(val: &str) -> String {
    let t = val.trim();
    let b = t.as_bytes();
    if b.len() >= 2 && ((b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'')) {
        t[1..t.len() - 1].into()
    } else { val.into() }
}

pub fn parse_env_text(raw: &str, validate: bool) -> Result<BTreeMap<String, String>, String> {
    let mut env = BTreeMap::new();
    for line in split_lines_crlf(raw).into_iter().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        for part in split_env_line(line) {
            let cleaned = strip_export_prefix(&part);
            let pos = cleaned.find('=');
            let key = pos.filter(|&i| i > 0).map(|i| cleaned[..i].trim()).unwrap_or("");
            if validate && (key.is_empty() || !is_valid_env_name(key) || env.contains_key(key)) {
                return Err("环境变量需为 KEY=value，每行一个且名称不能重复".into());
            }
            if let Some(i) = pos.filter(|&i| i > 0) {
                if is_valid_env_name(key) { env.insert(key.into(), unwrap_env_value(&cleaned[i + 1..])); }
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
