//! Local configuration privacy, file-permission hardening, and output redaction.
//!
//! New writes are stored in a `0600`-protected SQLite database without macOS
//! Keychain prompts; runtime secrets are injected into child processes in memory
//! (including `${VAR}` and `op://` dynamic references) and never written to `.env`.
//! Existing `faro-sealed-v1:` envelopes from earlier versions are decoded and
//! migrated once on startup so user configuration is preserved.
use anyhow::{anyhow, Result};
use rusqlite::Connection;
use serde_json::Value;
use std::path::Path;
use std::sync::OnceLock;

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
        "env"
            | "api_key"
            | "apikey"
            | "authorization"
            | "cookie"
            | "password"
            | "secret"
            | "token"
            | "delivery_targets"
            | "egress_proxy_url"
            | "private_key"
    ) || k.starts_with("webhook_")
        || ["_api_key", "_token", "_secret", "_password"]
            .iter()
            .any(|suffix| k.ends_with(suffix))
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
pub fn text(input: &str) -> String {
    static RULES: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    let rules=RULES.get_or_init(||[
        r#"(?i)(\b(?:authorization\s*:\s*(?:bearer|basic)|bearer)\s+)[^\s,;"']+"#,
        r#"(?i)(\b(?:[\w-]*token|[\w-]*password|[\w-]*secret|[\w-]*api[_-]?key|webhook[_a-z]*|authorization)["']?\s*[:=]\s*["']?)[^"'\s&,;}]+"#,
        r#"(?i)(https?://)[^/\s@]+:[^/\s@]+@"#,
        r#"(?i)(/(?:webhooks?|hooks?|open-apis/bot/v2/hook|api/webhooks)/)[^?\s"'&<>]+"#,
        r#"(?i)(hooks\.slack\.com/services/)[^?\s"'&<>]+"#,
        r#"(?i)(/bot)[0-9]+:[A-Za-z0-9_-]+"#,
        r#"(?i)(api\.day\.app/)[^/?\s"'&<>]+"#,
        r#"(?i)([?&](?:key|sig|signature|code|auth)=)[^&\s"']+"#,
    ].into_iter().map(|p|regex::Regex::new(p).unwrap()).collect());
    let mut s = std::borrow::Cow::Borrowed(input);
    for rule in rules {
        if let std::borrow::Cow::Owned(t) = rule.replace_all(&s, "${1}[REDACTED]") {
            s = std::borrow::Cow::Owned(t);
        }
    }
    s.into_owned()
}

pub fn redact(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (key, val) in m {
                if sensitive(key) && has_value(val) {
                    *val = Value::String("[REDACTED]".into())
                } else {
                    redact(val)
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(redact),
        Value::String(s) => *s = text(s),
        _ => {}
    }
}

pub fn display_json<T: serde::Serialize>(t: &T) -> Result<String> {
    let mut value = serde_json::to_value(t)?;
    redact(&mut value);
    Ok(serde_json::to_string_pretty(&value)?)
}

pub fn output<'a>(value: &str, secrets: impl IntoIterator<Item = &'a str>) -> String {
    let mut clean = value.to_string();
    let mut sorted: Vec<_> = secrets.into_iter().filter(|s| !s.is_empty()).collect();
    sorted.sort_unstable_by_key(|s| std::cmp::Reverse(s.len()));
    for secret in sorted {
        clean = clean.replace(secret, "[REDACTED]");
    }
    text(&clean)
}

#[cfg(target_os = "macos")]
mod vault {
    use super::*;
    use anyhow::{ensure, Context};
    use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
    use security_framework::passwords::get_generic_password;
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };
    const SERVICE: &str = "io.faro.desktop.config.v1";
    type Key = Arc<LessSafeKey>;

    fn key(account: &str) -> Result<Key> {
        ensure!(
            account.len() == 32 && account.bytes().all(|b| b.is_ascii_hexdigit()),
            "配置密钥标识损坏"
        );
        static CACHE: OnceLock<Mutex<HashMap<String, Key>>> = OnceLock::new();
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| anyhow!("密钥缓存不可用"))?;
        if let Some(k) = cache.get(account) {
            return Ok(k.clone());
        }
        let bytes = get_generic_password(SERVICE, account)
            .context("无法读取旧版 Faro 钥匙串密钥，请解锁原 macOS 账户的登录钥匙串")?;
        let k = Arc::new(LessSafeKey::new(
            UnboundKey::new(&aead::AES_256_GCM, &bytes).map_err(|_| anyhow!("配置密钥无效"))?,
        ));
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
        let plain = key(id)?
            .open_in_place(nonce, Aad::from(slot.as_bytes()), &mut data)
            .map_err(|_| anyhow!("配置完整性校验失败，已拒绝加载"))?;
        Ok(std::str::from_utf8(plain)?.to_owned())
    }
}

pub fn encode(_db: &Connection, _slot: &str, json: String) -> Result<String> {
    Ok(json)
}

pub fn decode(slot: &str, raw: String) -> rusqlite::Result<String> {
    if let Some(data) = raw.strip_prefix(PREFIX) {
        #[cfg(target_os = "macos")]
        let result = vault::open(slot, data);
        #[cfg(not(target_os = "macos"))]
        let result: Result<String> = Err(anyhow!("请在原 macOS 钥匙串环境中打开旧版加密配置"));
        let _ = (data, slot);
        return result.map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into())
        });
    }
    if raw.starts_with("faro-sealed-") {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(raw)
}

/// One-time migration: unseals legacy Keychain-encrypted envelopes back into the
/// `0600`-protected SQLite database so subsequent launches never trigger macOS
/// Keychain password prompts. Fresh databases never touch Keychain at all.
pub fn migrate(db: &Connection) -> Result<()> {
    if db.query_row(
        "SELECT EXISTS (SELECT 1 FROM settings WHERE key='vault_unsealed_v2')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    for (table, col, id, condition) in [
        ("settings", "value_json", "key", "key='app_settings'"),
        ("bots", "config_json", "id", "1"),
        ("bots", "spec_json", "id", "spec_json IS NOT NULL"),
    ] {
        let mut stmt = db.prepare(&format!("SELECT {id},{col} FROM {table} WHERE {condition}"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (record, raw) in rows {
            if !raw.starts_with(PREFIX) {
                continue;
            }
            let slot = format!("{table}.{col}:{record}");
            let plain = decode(&slot, raw)?;
            db.execute(
                &format!("UPDATE {table} SET {col}=? WHERE {id}=?"),
                [plain, record],
            )?;
        }
    }
    db.execute(
        "INSERT OR REPLACE INTO settings VALUES ('vault_unsealed_v2','true',datetime('now'))",
        [],
    )?;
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
