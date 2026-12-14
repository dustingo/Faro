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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Execution {
    pub cwd: String,
    pub output_dir: String,
    pub env: BTreeMap<String, String>,
    pub timeout: u64,
    pub retries: u8,
}

impl Execution {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.retries <= 3 && self.timeout <= 1800,
            "最多重试 3 次，超时不超过 1800 秒"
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
        Ok(file.keep()?.1)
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
