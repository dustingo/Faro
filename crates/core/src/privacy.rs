//! Configuration envelopes are authenticated against their table, column and row.
//! Only a random key identifier is stored in SQLite. Never fall back to a blank
//! config on a keychain or authentication error.
use anyhow::{anyhow, Result};
use rusqlite::Connection;
use serde_json::Value;
use std::sync::OnceLock;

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
fn needs_protection(v: &Value) -> bool {
    match v {
        Value::Object(m) => m
            .iter()
            .any(|(k, v)| sensitive(k) && has_value(v) || needs_protection(v)),
        Value::Array(a) => a.iter().any(needs_protection),
        Value::String(s) => text(s) != *s,
        _ => false,
    }
}
pub fn text(input: &str) -> String {
    static RULES: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    let rules=RULES.get_or_init(||[
        r#"(?i)(\b(?:authorization\s*:\s*(?:bearer|basic)|bearer)\s+)[^\s,;"']+"#,
        r#"(?i)(\b(?:[\w-]*token|[\w-]*password|[\w-]*secret|[\w-]*api[_-]?key|webhook[_a-z]*|authorization)["']?\s*[:=]\s*["']?)[^"'\s&,;}]+"#,
        r#"(?i)(https?://)[^/\s@]+:[^/\s@]+@"#,
        r#"(?i)(/(?:webhook|hooks?|open-apis/bot/v2/hook)/)[^?\s"'&<>]+"#,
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
    use ring::{
        aead::{self, Aad, LessSafeKey, Nonce, UnboundKey},
        rand::{SecureRandom, SystemRandom},
    };
    use rusqlite::OptionalExtension;
    use security_framework::passwords::{get_generic_password, set_generic_password};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };
    const SERVICE: &str = "io.faro.desktop.config.v1";
    type Key = Arc<LessSafeKey>;
    fn random<const N: usize>() -> Result<[u8; N]> {
        let mut buf = [0; N];
        SystemRandom::new()
            .fill(&mut buf)
            .map_err(|_| anyhow!("无法生成加密随机数"))?;
        Ok(buf)
    }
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
            .context("无法读取 Faro 钥匙串密钥，请解锁原 macOS 账户的登录钥匙串")?;
        let k = Arc::new(LessSafeKey::new(
            UnboundKey::new(&aead::AES_256_GCM, &bytes).map_err(|_| anyhow!("配置密钥无效"))?,
        ));
        cache.insert(account.into(), k.clone());
        Ok(k)
    }
    fn account(db: &Connection) -> Result<String> {
        let read = || {
            db.query_row(
                "SELECT value_json FROM settings WHERE key='vault_id'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
        };
        if let Some(id) = read()? {
            return Ok(id);
        }
        let id = hex::encode(random::<16>()?);
        set_generic_password(SERVICE, &id, &random::<32>()?)
            .context("无法写入系统钥匙串，已取消保存")?;
        if db.execute("INSERT OR IGNORE INTO settings(key,value_json,updated_at) VALUES ('vault_id',?,datetime('now'))",[&id])?==0{
            let _=security_framework::passwords::delete_generic_password(SERVICE,&id);
        }
        read()?.context("无法初始化配置密钥")
    }

    pub fn seal(db: &Connection, slot: &str, json: &str) -> Result<String> {
        let id = account(db)?;
        let nonce = random::<12>()?;
        let mut data = json.as_bytes().to_vec();
        key(&id)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(slot.as_bytes()),
                &mut data,
            )
            .map_err(|_| anyhow!("加密配置失败"))?;
        Ok(format!(
            "{PREFIX}{id}:{}:{}",
            hex::encode(nonce),
            hex::encode(data)
        ))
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

pub fn encode(db: &Connection, slot: &str, json: String) -> Result<String> {
    #[cfg(target_os = "macos")]
    if (slot.starts_with("tools.env_json:") && json != "[]")
        || needs_protection(&serde_json::from_str(&json)?)
    {
        return vault::seal(db, slot, &json);
    }
    let _ = (db, slot);
    Ok(json)
}

pub fn decode(slot: &str, raw: String) -> rusqlite::Result<String> {
    if let Some(data) = raw.strip_prefix(PREFIX) {
        #[cfg(target_os = "macos")]
        let result = vault::open(slot, data);
        #[cfg(not(target_os = "macos"))]
        let result: Result<String> = Err(anyhow!("请在原 macOS 钥匙串环境中打开加密配置"));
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

pub fn migrate(db: &Connection) -> Result<()> {
    if !cfg!(target_os = "macos")
        || db.query_row(
            "SELECT EXISTS (SELECT 1 FROM settings WHERE key='vault_migrated_v1')",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(());
    }
    for (table, col, id, condition) in [
        ("settings", "value_json", "key", "key='app_settings'"),
        ("bots", "config_json", "id", "1"),
        ("bots", "spec_json", "id", "spec_json IS NOT NULL"),
        ("tools", "env_json", "id", "1"),
    ] {
        let mut stmt = db.prepare(&format!("SELECT {id},{col} FROM {table} WHERE {condition}"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (record, raw) in rows {
            if raw.starts_with(PREFIX) {
                continue;
            }
            let slot = format!("{table}.{col}:{record}");
            let value = encode(db, &slot, raw.clone())?;
            if raw != value {
                db.execute(
                    &format!("UPDATE {table} SET {col}=? WHERE {id}=?"),
                    [value, record],
                )?;
            }
        }
    }
    db.execute(
        "INSERT INTO settings VALUES ('vault_migrated_v1','true',datetime('now'))",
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
        assert!(needs_protection(&doc));
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses a temporary real Keychain item"]
    fn keychain_roundtrip() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE settings(key TEXT PRIMARY KEY,value_json TEXT,updated_at TEXT)",
        )
        .unwrap();
        let doc = r#"{"llm_api_key":"fixture-secret"}"#;
        let sealed = encode(&db, "a", doc.into()).unwrap();
        assert!(!sealed.contains("fixture-secret"));
        assert_eq!(decode("a", sealed.clone()).unwrap(), doc);
        assert!(decode("b", sealed.clone()).is_err());
        let account = sealed.split(':').nth(1).unwrap();
        security_framework::passwords::delete_generic_password(
            "io.faro.desktop.config.v1",
            account,
        )
        .unwrap();
    }
}
