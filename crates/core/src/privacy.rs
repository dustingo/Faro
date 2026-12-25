//! Local configuration privacy, file-permission hardening, and high-speed output redaction.
use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use anyhow::{anyhow, Result};
use regex::{Regex, RegexSet};
use rusqlite::Connection;
use serde_json::Value;
use std::{borrow::Cow, path::Path, sync::OnceLock};

#[cfg(unix)]
pub fn enforce_private_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mode = if meta.is_dir() { 0o700 } else { 0o600 };
        if (meta.permissions().mode() & 0o777) != mode {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
        }
    }
}

#[cfg(not(unix))]
pub fn enforce_private_file(_path: &Path) {}

const PREFIX: &str = "faro-sealed-v1:";

pub(crate) fn sensitive(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    matches!(
        k.as_str(),
        "env" | "api_key" | "apikey" | "authorization" | "cookie" | "password"
            | "secret" | "token" | "delivery_targets" | "egress_proxy_url" | "private_key"
    ) || k.starts_with("webhook_")
        || ["_api_key", "_token", "_secret", "_password"].iter().any(|s| k.ends_with(s))
}

fn has_value(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
        _ => true,
    }
}

fn compiled_rules() -> &'static (RegexSet, Vec<Regex>) {
    static RULES: OnceLock<(RegexSet, Vec<Regex>)> = OnceLock::new();
    RULES.get_or_init(|| {
        const PATTERNS: &[&str] = &[
            r#"(?i)(\b(?:authorization\s*:\s*(?:bearer|basic)|bearer)\s+)[^\s,;"']+"#,
            r#"(?i)(\bcookie\s*:\s*)[^\r\n;"]+"#,
            r#"(?i)(\b(?:[\w-]*token|[\w-]*password|[\w-]*secret|[\w-]*api[_-]?key|webhook[_a-z]*|authorization)["']?\s*[:=]\s*["']?)[^"'\s&,;}]+"#,
            r#"(?i)((?:https?|socks5h?)://)[^/\s@]+(?::[^/\s@]+)?@"#,
            r#"(?i)(/(?:webhooks?|hooks?|open-apis/bot/v2/hook|api/webhooks)/)[^?\s"'&<>]+"#,
            r#"(?i)(hooks\.slack\.com/services/)[^?\s"'&<>]+"#,
            r#"(?i)(/bot)[0-9]+:[A-Za-z0-9_-]+"#,
            r#"(?i)(api\.day\.app/)[^/?\s"'&<>]+"#,
            r#"(?i)([?&](?:key|sig|signature|code|auth)=)[^&\s"']+"#,
        ];
        (RegexSet::new(PATTERNS).unwrap(), PATTERNS.iter().map(|p| Regex::new(p).unwrap()).collect())
    })
}

/// O(1) ASCII pre-filter: all regex rules require len >= 8 and one of `:`, `=`, `/`, `?`, `@`, ` `.
#[inline]
fn may_match_secret_pattern(input: &str) -> bool {
    input.len() >= 8 && input.bytes().any(|b| matches!(b, b':' | b'=' | b'/' | b'?' | b'@' | b' '))
}

pub fn text_cow(input: &str) -> Cow<'_, str> {
    if !may_match_secret_pattern(input) { return Cow::Borrowed(input); }
    let (set, rules) = compiled_rules();
    let hits = set.matches(input);
    if !hits.matched_any() { return Cow::Borrowed(input); }
    let mut s = Cow::Borrowed(input);
    for idx in hits.iter() {
        if let Cow::Owned(t) = rules[idx].replace_all(&s, "${1}[REDACTED]") { s = Cow::Owned(t); }
    }
    s
}

pub fn text(input: &str) -> String { text_cow(input).into_owned() }

/// Single-pass `AhoCorasick` (`LeftmostLongest`, fixes `INV-PRIV-01`) + `RegexSet` redactor.
pub struct Redactor {
    ac: Option<AhoCorasick>,
    replacements: Vec<&'static str>,
}

impl Redactor {
    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a str>) -> Self {
        let mut pats: Vec<&str> = secrets.into_iter().filter(|s| !s.is_empty()).collect();
        pats.sort_unstable();
        pats.dedup();
        if pats.is_empty() { return Self { ac: None, replacements: Vec::new() }; }
        let ac = AhoCorasickBuilder::new().match_kind(MatchKind::LeftmostLongest).build(&pats).ok();
        Self { ac, replacements: vec!["[REDACTED]"; pats.len()] }
    }

    pub fn redact_cow<'a>(&self, value: &'a str) -> Cow<'a, str> {
        let after = match &self.ac {
            Some(ac) if ac.is_match(value) => Cow::Owned(ac.replace_all(value, &self.replacements)),
            _ => Cow::Borrowed(value),
        };
        match text_cow(&after) { Cow::Borrowed(_) => after, Cow::Owned(t) => Cow::Owned(t) }
    }

    pub fn redact(&self, value: &str) -> String { self.redact_cow(value).into_owned() }
}

pub fn redact(v: &mut Value) {
    match v {
        Value::Object(m) => for (k, val) in m {
            if sensitive(k) && has_value(val) { *val = Value::String("[REDACTED]".into()); }
            else { redact(val); }
        },
        Value::Array(a) => a.iter_mut().for_each(redact),
        Value::String(s) => if let Cow::Owned(clean) = text_cow(s) { *s = clean; },
        _ => {}
    }
}

pub fn display_json<T: serde::Serialize>(t: &T) -> Result<String> {
    let mut value = serde_json::to_value(t)?;
    redact(&mut value);
    Ok(serde_json::to_string_pretty(&value)?)
}

pub fn output<'a>(value: &str, secrets: impl IntoIterator<Item = &'a str>) -> String {
    Redactor::new(secrets.into_iter().filter(|s| !s.is_empty() && value.contains(*s))).redact(value)
}

#[cfg(target_os = "macos")]
mod vault {
    use super::*;
    use anyhow::{ensure, Context};
    use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
    use security_framework::passwords::get_generic_password;
    use std::{collections::HashMap, sync::{Arc, Mutex}};
    type Key = Arc<LessSafeKey>;

    fn key(account: &str) -> Result<Key> {
        ensure!(account.len() == 32 && account.bytes().all(|b| b.is_ascii_hexdigit()), "配置密钥标识损坏");
        static CACHE: OnceLock<Mutex<HashMap<String, Key>>> = OnceLock::new();
        let mut cache = CACHE.get_or_init(Default::default).lock().map_err(|_| anyhow!("密钥缓存不可用"))?;
        if let Some(k) = cache.get(account) { return Ok(k.clone()); }
        let bytes = get_generic_password("io.faro.desktop.config.v1", account)
            .context("无法读取旧版 Faro 钥匙串密钥，请解锁原 macOS 账户的登录钥匙串")?;
        let k = Arc::new(LessSafeKey::new(UnboundKey::new(&aead::AES_256_GCM, &bytes).map_err(|_| anyhow!("配置密钥无效"))?));
        cache.insert(account.into(), k.clone());
        Ok(k)
    }

    pub fn open(slot: &str, raw: &str) -> Result<String> {
        let mut parts = raw.split(':');
        let id = parts.next().context("密钥标识缺失")?;
        let nonce = Nonce::try_assume_unique_for_key(&hex::decode(parts.next().unwrap_or(""))?)
            .map_err(|_| anyhow!("配置随机数损坏"))?;
        let mut data = hex::decode(parts.next().unwrap_or(""))?;
        ensure!(parts.next().is_none(), "配置格式损坏");
        let plain = key(id)?.open_in_place(nonce, Aad::from(slot.as_bytes()), &mut data)
            .map_err(|_| anyhow!("配置完整性校验失败，已拒绝加载"))?;
        Ok(std::str::from_utf8(plain)?.to_owned())
    }
}

pub fn encode(_db: &Connection, _slot: &str, json: String) -> Result<String> { Ok(json) }

pub fn decode(slot: &str, raw: String) -> rusqlite::Result<String> {
    if let Some(data) = raw.strip_prefix(PREFIX) {
        #[cfg(target_os = "macos")] let res = vault::open(slot, data);
        #[cfg(not(target_os = "macos"))] let res: Result<String> = Err(anyhow!("请在原 macOS 钥匙串环境中打开旧版加密配置"));
        let _ = (data, slot);
        return res.map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into()));
    }
    if raw.starts_with("faro-sealed-") { return Err(rusqlite::Error::InvalidQuery); }
    Ok(raw)
}

pub fn migrate(db: &Connection) -> Result<()> {
    if db.query_row("SELECT EXISTS (SELECT 1 FROM settings WHERE key='vault_unsealed_v2')", [], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    for (table, col, id, cond) in [
        ("settings", "value_json", "key", "key='app_settings'"),
        ("bots", "config_json", "id", "1"),
        ("bots", "spec_json", "id", "spec_json IS NOT NULL"),
    ] {
        let mut stmt = db.prepare(&format!("SELECT {id},{col} FROM {table} WHERE {cond}"))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (record, raw) in rows.into_iter().filter(|(_, r)| r.starts_with(PREFIX)) {
            let plain = decode(&format!("{table}.{col}:{record}"), raw)?;
            db.execute(&format!("UPDATE {table} SET {col}=? WHERE {id}=?"), [plain, record])?;
        }
    }
    db.execute("INSERT OR REPLACE INTO settings VALUES ('vault_unsealed_v2','true',datetime('now'))", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hides_credentials_and_custom_environment() {
        let doc = serde_json::json!({"execution":{"env":{"FOO":"private"}},"webhook_generic":"https://foo/hook/value","api_key":"private"});
        let shown = display_json(&doc).unwrap();
        assert!(!shown.contains("private") && !shown.contains("foo"));
        assert!(!text(
            "Authorization: Bearer secret123 access_token=secret123 https://a/hook/secret123"
        )
        .contains("secret123"));
    }

    #[test]
    fn encode_does_not_seal_into_keychain() {
        let db = Connection::open_in_memory().unwrap();
        let doc = r#"{"llm_api_key":"fixture-secret"}"#.to_string();
        assert_eq!(encode(&db, "a", doc.clone()).unwrap(), doc);
    }
}
