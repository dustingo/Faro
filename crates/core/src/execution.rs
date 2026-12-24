use crate::{
    adapters::{Adapter, AdapterCtx},
    models::{RawObservation, SourceSpec},
};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default)]
pub struct ResolvedEnvironment {
    pub values: BTreeMap<String, String>,
    pub secret_values: Vec<String>,
}

fn host_env_ref(raw: &str) -> Option<&str> {
    let inner = raw.strip_prefix("${")?.strip_suffix('}')?;
    if !inner.is_empty()
        && !inner.starts_with(|c: char| c.is_ascii_digit())
        && inner.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Some(inner)
    } else {
        None
    }
}

async fn resolve_onepassword_ref(key: &str, reference: &str) -> Result<String> {
    let path = std::env::var("PATH").unwrap_or_default();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let full_path = crate::agent_cli::augmented_path(&path, &home);
    let op_bin = crate::agent_cli::find_in_path("op", &full_path)
        .ok_or_else(|| anyhow::anyhow!("环境变量 {key} 使用了 1Password 引用，但未找到 op CLI"))?;
    let mut cmd = tokio::process::Command::new(op_bin);
    cmd.args(["read", "--no-newline", reference])
        .env("PATH", full_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("1Password CLI 读取 {key} 超时（10s），请确认已解锁授权"))?
        .map_err(|e| anyhow::anyhow!("无法启动 1Password CLI 读取 {key}: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        anyhow::bail!(
            "1Password CLI 读取 {key} 失败：{}",
            if stderr.is_empty() {
                format!("exit {}", output.status)
            } else {
                crate::privacy::text(&stderr)
            }
        );
    }
    let val = String::from_utf8(output.stdout)
        .map_err(|_| anyhow::anyhow!("1Password CLI 返回了非 UTF-8 内容（{key}）"))?;
    ensure!(!val.contains('\0'), "1Password CLI 返回值含非法空字符（{key}）");
    Ok(val)
}

/// Upper bound for an explicit numeric timeout (24 hours).
/// Set `Execution::no_timeout = true` for completely unbounded runs.
pub const MAX_EXECUTION_TIMEOUT_SECONDS: u64 = 86_400;

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Execution {
    pub cwd: String,
    pub output_dir: String,
    pub env: BTreeMap<String, String>,
    pub timeout: u64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_timeout: bool,
    pub retries: u8,
}

impl Execution {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.retries <= 3
                && (self.no_timeout || self.timeout <= MAX_EXECUTION_TIMEOUT_SECONDS),
            "最多重试 3 次，超时不超过 86400 秒（或开启不限制超时）"
        );
        ensure!(
            self.cwd.is_empty()
                || (Path::new(&self.cwd).is_absolute() && Path::new(&self.cwd).is_dir()),
            "工作目录必须是已有的绝对路径"
        );
        ensure!(
            self.output_dir.is_empty() || Path::new(&self.output_dir).is_absolute(),
            "输出目录需填写绝对路径"
        );
        for (k, v) in &self.env {
            ensure!(
                !k.is_empty()
                    && !k.starts_with(|c: char| c.is_ascii_digit())
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && !v.contains('\0'),
                "无效的环境变量名或内容"
            );
            ensure!(
                !matches!(
                    k.to_ascii_uppercase().as_str(),
                    "PATH" | "HOME" | "NODE_OPTIONS" | "BASH_ENV" | "ENV" | "FARO_OUTPUT_DIR"
                ) && !k.to_ascii_uppercase().starts_with("DYLD_")
                    && !k.to_ascii_uppercase().starts_with("LD_"),
                "不能覆盖保留变量 {k}"
            );
        }
        Ok(())
    }
    pub fn environment(&self) -> BTreeMap<String, String> {
        let mut map = self.env.clone();
        if !self.output_dir.is_empty() {
            map.insert("FARO_OUTPUT_DIR".into(), self.output_dir.clone());
        }
        map
    }
    /// Resolves runtime environment variables in memory right before process spawn:
    /// - `${HOST_VAR}` reads from the host environment without storing secrets in SQLite.
    /// - `op://vault/item/field` resolves dynamically via the local 1Password CLI.
    ///
    /// Never writes `.env` files to disk; resolved secret values are tracked for output redaction.
    pub async fn resolve_environment(&self) -> Result<ResolvedEnvironment> {
        self.resolve_environment_with(&BTreeMap::new()).await
    }

    /// Resolve shared runtime variables first, then Bot variables. Bot values win
    /// when both layers define the same key.
    pub async fn resolve_environment_with(
        &self,
        shared: &BTreeMap<String, String>,
    ) -> Result<ResolvedEnvironment> {
        self.validate()?;
        let mut merged = shared.clone();
        merged.extend(self.env.clone());
        let mut resolved = resolve_environment_map(&merged).await?;
        if !self.output_dir.is_empty() {
            resolved.values.insert("FARO_OUTPUT_DIR".into(), self.output_dir.clone());
        }
        Ok(resolved)
    }
}

/// Resolve an environment map without writing it to disk.
pub async fn resolve_environment_map(
    env: &BTreeMap<String, String>,
) -> Result<ResolvedEnvironment> {
    let mut values = BTreeMap::new();
    let mut secret_values = Vec::new();
    for (k, raw) in env {
        validate_environment_entry(k, raw)?;
            let trimmed = raw.trim();
            let (resolved, is_dynamic_secret) = if let Some(var_name) = host_env_ref(trimmed) {
                let val = std::env::var(var_name).map_err(|_| {
                    anyhow::anyhow!("环境变量 {k} 引用的宿主机变量 {var_name} 未设置")
                })?;
                ensure!(!val.contains('\0'), "环境变量 {k} 解析结果含非法空字符");
                (val, true)
            } else if trimmed.starts_with("op://") {
                (resolve_onepassword_ref(k, trimmed).await?, true)
            } else {
                (raw.clone(), false)
            };
            if (is_dynamic_secret || crate::privacy::sensitive(k)) && !resolved.is_empty() {
                secret_values.push(resolved.clone());
            }
            values.insert(k.clone(), resolved);
    }
    Ok(ResolvedEnvironment { values, secret_values })
}

fn validate_environment_entry(key: &str, value: &str) -> Result<()> {
    ensure!(
        !key.is_empty()
            && !key.starts_with(|c: char| c.is_ascii_digit())
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !value.contains('\0'),
        "无效的环境变量名或内容"
    );
    ensure!(
        !matches!(
            key.to_ascii_uppercase().as_str(),
            "PATH" | "HOME" | "NODE_OPTIONS" | "BASH_ENV" | "ENV" | "FARO_OUTPUT_DIR"
        ) && !key.to_ascii_uppercase().starts_with("DYLD_")
            && !key.to_ascii_uppercase().starts_with("LD_"),
        "不能覆盖保留变量 {key}"
    );
    Ok(())
}

impl Execution {
    pub fn directory<'a>(&'a self, default: &'a Path) -> &'a Path {
        if self.cwd.is_empty() {
            default
        } else {
            Path::new(&self.cwd)
        }
    }
    pub fn export(
        &self,
        observations: &[crate::models::Observation],
        errors: &[(String, String)],
    ) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.output_dir)?;
        let mut file = tempfile::Builder::new()
            .prefix("faro-")
            .suffix(".json")
            .tempfile_in(&self.output_dir)?;
        let mut data = serde_json::json!({"observations":observations,"errors":errors});
        crate::privacy::redact(&mut data);
        serde_json::to_writer_pretty(&mut file, &data)?;
        let saved = file.keep()?.1;
        crate::privacy::enforce_private_file(&saved);
        Ok(saved)
    }
}

// Retry a single source only. Delivery, judgment and downstream Bots run once.
pub(crate) async fn fetch(
    adapter: &dyn Adapter,
    ctx: &AdapterCtx<'_>,
    source: &SourceSpec,
    dry: bool,
) -> Result<Vec<RawObservation>> {
    if !(source.adapter == "agent"
        || (source.adapter == "cli" && source.params["script_command"].is_string()))
    {
        return adapter.fetch(ctx, source).await;
    }
    let cfg = ctx.execution;
    cfg.validate()?;
    if !cfg.output_dir.is_empty() && !dry {
        std::fs::create_dir_all(&cfg.output_dir)?;
    }
    let mut attempt = 0;
    loop {
        ensure!(
            !ctx.cancel
                .as_ref()
                .is_some_and(|token| token.is_cancelled()),
            "任务已手动停止"
        );
        let mut result = adapter.fetch(ctx, source).await;
        let failed = result.as_ref().map_or(true, |rows| {
            rows.iter()
                .any(|r| r.payload["failed"].as_f64() == Some(1.0))
        });
        if dry || !failed || attempt >= cfg.retries {
            if let Ok(rows) = &mut result {
                for row in rows {
                    for field in ["text", "next_memory", "error", "stdout", "stderr"] {
                        if let Some(text) =
                            row.payload.get(field).and_then(serde_json::Value::as_str)
                        {
                            row.payload[field] =
                                serde_json::Value::String(crate::privacy::text(text));
                        }
                    }
                    row.payload["attempts"] = serde_json::json!(attempt + 1);
                }
            }
            return result;
        }
        attempt += 1;
        crate::pipeline::emit_progress(
            &ctx.progress,
            ctx.bot_id,
            "retry",
            format!("执行失败，准备重试 {attempt}/{}", cfg.retries),
            None,
        );
        let delay = tokio::time::sleep(std::time::Duration::from_secs(1 << (attempt - 1)));
        if let Some(token) = &ctx.cancel {
            tokio::select! { _=delay=>{}, _=token.cancelled()=>anyhow::bail!("任务已手动停止") }
        } else {
            delay.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn resolve_environment_reads_host_refs_and_marks_them_secret() {
        let var_name = "FARO_TEST_HOST_SECRET_REF";
        std::env::set_var(var_name, "super-secret-value-99");
        let exec = Execution {
            env: BTreeMap::from([
                ("PLAIN_VAR".into(), "plain-123".into()),
                ("DYNAMIC_REF".into(), format!("${{{var_name}}}")),
                ("API_TOKEN".into(), "inline-tok-42".into()),
            ]),
            ..Execution::default()
        };
        let resolved = exec.resolve_environment().await.unwrap();
        std::env::remove_var(var_name);

        assert_eq!(resolved.values.get("PLAIN_VAR").map(String::as_str), Some("plain-123"));
        assert_eq!(
            resolved.values.get("DYNAMIC_REF").map(String::as_str),
            Some("super-secret-value-99")
        );
        assert!(resolved
            .secret_values
            .iter()
            .any(|v| v == "super-secret-value-99"));
        assert!(resolved.secret_values.iter().any(|v| v == "inline-tok-42"));
        assert!(!resolved.secret_values.iter().any(|v| v == "plain-123"));
    }

    #[tokio::test]
    async fn shared_environment_is_overridden_by_bot_environment() {
        let mut shared = BTreeMap::new();
        shared.insert("HTTP_PROXY".into(), "http://shared".into());
        shared.insert("HTTPS_PROXY".into(), "http://shared-secure".into());
        let mut execution = Execution::default();
        execution.env.insert("HTTP_PROXY".into(), "http://bot".into());
        execution.env.insert("AGENT_FLAG".into(), "1".into());
        let resolved = execution.resolve_environment_with(&shared).await.unwrap();
        assert_eq!(resolved.values.get("HTTP_PROXY"), Some(&"http://bot".to_string()));
        assert_eq!(resolved.values.get("HTTPS_PROXY"), Some(&"http://shared-secure".to_string()));
        assert_eq!(resolved.values.get("AGENT_FLAG"), Some(&"1".to_string()));
    }

    #[tokio::test]
    async fn resolve_environment_errors_when_host_ref_missing() {
        let exec = Execution {
            env: BTreeMap::from([(
                "MISSING_REF".into(),
                "${FARO_DEFINITELY_UNSET_VAR_98765}".into(),
            )]),
            ..Execution::default()
        };
        let err = exec.resolve_environment().await.unwrap_err().to_string();
        assert!(err.contains("FARO_DEFINITELY_UNSET_VAR_98765"), "{err}");
    }

    #[test]
    fn execution_validate_allows_no_timeout_and_24h_ceiling() {
        let ok_24h = Execution {
            timeout: MAX_EXECUTION_TIMEOUT_SECONDS,
            ..Execution::default()
        };
        assert!(ok_24h.validate().is_ok());

        let too_large = Execution {
            timeout: MAX_EXECUTION_TIMEOUT_SECONDS + 1,
            no_timeout: false,
            ..Execution::default()
        };
        assert!(too_large.validate().is_err());

        let unlimited = Execution {
            timeout: MAX_EXECUTION_TIMEOUT_SECONDS + 1,
            no_timeout: true,
            ..Execution::default()
        };
        assert!(unlimited.validate().is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn database_open_sets_0600_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("private").join("faro.db");
        let _db = crate::db::Database::open(&db_path).unwrap();
        let dir_mode = std::fs::metadata(db_path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        let file_mode = std::fs::metadata(&db_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
    }
}
