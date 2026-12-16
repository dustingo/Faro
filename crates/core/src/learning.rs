//! Learning uses task identity, not the mutable Bot name or the time of its last update.
use crate::{
    bots::sha256_hex,
    memory::truncate_chars,
    models::{
        BotConfig, BotRecord, BotSpec, CliTaskParams, CompareOp, Predicate, Severity, SourceSpec,
        ToolRecord,
    },
    privacy, Database,
};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, io::Write, path::Path};

#[derive(Debug, Serialize)]
pub struct LearningStat {
    pub bot_id: String,
    pub bot_name: String,
    pub bot_type: String,
    pub runs: i64,
    pub successful_runs: i64,
    pub active_days: i64,
    pub average_seconds: Option<f64>,
    pub version: String,
    pub matched: i64,
    pub matched_ok: i64,
    pub matched_days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveLearnedCliRequest {
    pub name: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub interpreter: String,
    pub script: String,
    #[serde(default)]
    pub working_dir: String,
    #[serde(default)]
    pub source_bot_id: String,
    #[serde(default)]
    pub create_bot: bool,
    #[serde(default)]
    pub register_tool: bool,
    #[serde(default)]
    pub export_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveLearnedCliResult {
    pub script_path: Option<String>,
    pub tool: Option<ToolRecord>,
    pub bot: Option<BotRecord>,
}

pub fn task_version(bot: &BotRecord) -> String {
    let spec = bot.effective_spec();
    let sources = spec
        .sources
        .iter()
        .filter(|s| s.enabled)
        .collect::<Vec<_>>();
    sha256_hex(
        &json!([
            bot.created_at,
            bot.bot_type,
            sources,
            spec.judge,
            bot.config.execution.cwd,
            bot.config.tool_ids,
            bot.config.chain_trigger
        ])
        .to_string(),
    )
}

fn collect_secrets(db: &Database, bot: &BotRecord, spec: &BotSpec) -> Result<Vec<String>> {
    let mut secrets = Vec::new();
    for (k, v) in &bot.config.execution.env {
        if privacy::sensitive(k) && !v.is_empty() {
            secrets.push(v.clone());
        }
    }
    let mut tool_ids: BTreeSet<String> = bot.config.tool_ids.iter().cloned().collect();
    for src in &spec.sources {
        if src.adapter == "cli" {
            if let Ok(cp) = serde_json::from_value::<CliTaskParams>(src.params.clone()) {
                for step in cp.steps {
                    if !step.tool_id.trim().is_empty() {
                        tool_ids.insert(step.tool_id.trim().to_string());
                    }
                }
            }
        }
    }
    for id in tool_ids {
        if let Some(tool) = db.get_tool(&id)? {
            for (k, v) in tool.env {
                if privacy::sensitive(&k) && !v.is_empty() {
                    secrets.push(v);
                }
            }
        }
    }
    Ok(secrets)
}

fn clean_with_secrets(s: &str, max_chars: usize, secrets: &[String]) -> String {
    truncate_chars(
        &privacy::output(s, secrets.iter().map(String::as_str)),
        max_chars,
    )
}

fn describe_source(
    db: &Database,
    bot: &BotRecord,
    src: &SourceSpec,
    secrets: &[String],
) -> Result<Value> {
    let clean = |s: &str, n| clean_with_secrets(s, n, secrets);
    match src.adapter.as_str() {
        "agent" => {
            let mut bound = db.resolve_bot_tools(&bot.config.tool_ids)?;
            if let Some(ids) = src.params.get("tool_ids").and_then(|v| v.as_array()) {
                bound.retain(|t| ids.iter().any(|id| id.as_str() == Some(&t.id)));
            }
            let tools: Vec<Value> = bound
                .into_iter()
                .map(|t| {
                    let env_keys: Vec<String> = t.env.into_iter().map(|(k, _)| k).collect();
                    json!({
                        "id": t.id,
                        "name": clean(&t.name, 120),
                        "kind": t.kind,
                        "description": clean(&t.description, 200),
                        "command": clean(&t.command, 300),
                        "args_template": t.args_template.iter().map(|a| clean(a, 300)).collect::<Vec<_>>(),
                        "env_keys": env_keys,
                    })
                })
                .collect();
            let instruction = src.params["instruction"].as_str().unwrap_or("");
            Ok(json!({
                "id": src.id,
                "adapter": "agent",
                "instruction": clean(instruction, 3000),
                "tools": tools,
            }))
        }
        "cli" => {
            if let Some(cmd) = src.params["script_command"].as_str() {
                let args = src
                    .params
                    .get("script_args")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .take(32)
                    .map(|a| clean(a, 4000))
                    .collect::<Vec<_>>();
                return Ok(json!({
                    "id": src.id,
                    "adapter": "cli",
                    "mode": "script",
                    "script_command": clean(cmd, 300),
                    "script_args": args,
                }));
            }
            let cp: CliTaskParams =
                serde_json::from_value(src.params.clone()).unwrap_or_default();
            let mut steps = Vec::new();
            for step in cp.steps.into_iter().take(16) {
                let tool = db.get_tool(step.tool_id.trim())?;
                let (tool_name, desc, command, args_template, working_dir, env_keys) = match tool {
                    Some(t) => (
                        clean(&t.name, 120),
                        clean(&t.description, 200),
                        clean(&t.command, 300),
                        t.args_template
                            .iter()
                            .map(|a| clean(a, 300))
                            .collect::<Vec<_>>(),
                        clean(&t.working_dir, 200),
                        t.env.into_iter().map(|(k, _)| k).collect::<Vec<_>>(),
                    ),
                    None => (
                        String::new(),
                        String::new(),
                        String::new(),
                        Vec::new(),
                        String::new(),
                        Vec::new(),
                    ),
                };
                steps.push(json!({
                    "tool_id": step.tool_id,
                    "tool_name": tool_name,
                    "description": desc,
                    "command": command,
                    "args_template": args_template,
                    "args": step.args.iter().map(|a| clean(a, 500)).collect::<Vec<_>>(),
                    "working_dir": working_dir,
                    "env_keys": env_keys,
                    "accept_nonzero": step.accept_nonzero,
                    "timeout_seconds": step.timeout_seconds,
                }));
            }
            Ok(json!({
                "id": src.id,
                "adapter": "cli",
                "mode": "steps",
                "stop_on_failure": cp.stop_on_failure,
                "steps": steps,
            }))
        }
        "http-probe" => {
            let mut targets = Vec::new();
            let default_status = src
                .params
                .get("expect_status")
                .and_then(Value::as_u64)
                .unwrap_or(200);
            let default_keyword = src.params["keyword"].as_str().unwrap_or("");
            let default_name = src.params["name"].as_str().unwrap_or("");
            if let Some(arr) = src.params.get("targets").and_then(Value::as_array) {
                for item in arr.iter().take(20) {
                    if let Some(url) = item.as_str() {
                        targets.push(json!({
                            "name": clean(default_name, 100),
                            "url": clean(url, 400),
                            "expect_status": default_status,
                            "keyword": clean(default_keyword, 200),
                        }));
                    } else if let Some(url) = item.get("url").and_then(Value::as_str) {
                        targets.push(json!({
                            "name": clean(item.get("name").and_then(Value::as_str).unwrap_or(default_name), 100),
                            "url": clean(url, 400),
                            "expect_status": item.get("expect_status").and_then(Value::as_u64).unwrap_or(default_status),
                            "keyword": clean(item.get("keyword").and_then(Value::as_str).unwrap_or(default_keyword), 200),
                        }));
                    }
                }
            }
            if targets.is_empty() && !src.target.trim().is_empty() {
                targets.push(json!({
                    "name": clean(default_name, 100),
                    "url": clean(&src.target, 400),
                    "expect_status": default_status,
                    "keyword": clean(default_keyword, 200),
                }));
            }
            Ok(json!({
                "id": src.id,
                "adapter": "http-probe",
                "targets": targets,
            }))
        }
        "bot-findings" => {
            let from_bot = if !src.target.trim().is_empty() {
                src.target.trim()
            } else {
                src.params["from_bot"].as_str().unwrap_or("").trim()
            };
            let from_bot_name = if from_bot.is_empty() {
                String::new()
            } else {
                db.get_bot(from_bot)?
                    .map(|b| clean(&b.name, 120))
                    .unwrap_or_default()
            };
            Ok(json!({
                "id": src.id,
                "adapter": "bot-findings",
                "from_bot": from_bot,
                "from_bot_name": from_bot_name,
                "within_seconds": src.params.get("within_seconds").and_then(Value::as_u64).unwrap_or(src.window_seconds.max(60)),
            }))
        }
        other => Ok(json!({
            "id": src.id,
            "adapter": other,
            "target": clean(&src.target, 300),
        })),
    }
}

fn build_task_definition(
    db: &Database,
    bot: &BotRecord,
    spec: &BotSpec,
    secrets: &[String],
) -> Result<Value> {
    let clean = |s: &str, n| clean_with_secrets(s, n, secrets);
    let mut env_keys: Vec<String> = bot.config.execution.env.keys().cloned().collect();
    env_keys.sort();

    let mut sources = Vec::new();
    for src in spec.sources.iter().filter(|s| s.enabled).take(6) {
        sources.push(describe_source(db, bot, src, secrets)?);
    }

    let judge_rules: Vec<Value> = spec
        .judge
        .predicates
        .iter()
        .map(|p| {
            json!({
                "metric": p.metric,
                "op": p.op,
                "value": p.value,
                "severity": p.severity,
                "require_windows": p.require_windows,
                "title_template": clean(&p.title_template, 200),
            })
        })
        .collect();

    let chain_trigger = match &bot.config.chain_trigger {
        Some(ct) if ct.enabled => {
            let upstream_name = if ct.upstream_bot_id.trim().is_empty() {
                String::new()
            } else {
                db.get_bot(ct.upstream_bot_id.trim())?
                    .map(|b| clean(&b.name, 120))
                    .unwrap_or_default()
            };
            Some(json!({
                "upstream_bot_id": ct.upstream_bot_id,
                "upstream_bot_name": upstream_name,
                "when": ct.when,
            }))
        }
        _ => None,
    };

    Ok(json!({
        "bot_name": clean(&bot.name, 120),
        "bot_type": bot.bot_type,
        "description": clean(&bot.description, 400),
        "working_dir": clean(&bot.config.execution.cwd, 300),
        "env_keys": env_keys,
        "memory_enabled": bot.config.memory_enabled,
        "sources": sources,
        "judge_rules": judge_rules,
        "chain_trigger": chain_trigger,
    }))
}

fn summarize_observation(obs: &Value, secrets: &[String]) -> Value {
    let clean = |s: &str, n| clean_with_secrets(s, n, secrets);
    let kind = obs["kind"].as_str().unwrap_or("");
    let subject = clean(obs["subject"].as_str().unwrap_or(""), 120);
    let fields = &obs["payload"];
    match kind {
        "cli" => {
            let mut item = json!({
                "subject": subject,
                "kind": kind,
                "tool_name": clean(fields["tool_name"].as_str().unwrap_or(""), 120),
                "script_label": clean(fields["script_label"].as_str().unwrap_or(""), 120),
                "exit_code": fields["exit_code"],
                "duration_ms": fields["duration_ms"],
                "stdout": clean(fields["stdout"].as_str().unwrap_or(""), 1500),
                "stderr": clean(fields["stderr"].as_str().unwrap_or(""), 800),
                "error": clean(fields["error"].as_str().unwrap_or(""), 400),
            });
            if fields["custom_metrics"]
                .as_object()
                .is_some_and(|m| !m.is_empty())
            {
                item["custom_metrics"] = fields["custom_metrics"].clone();
            }
            item
        }
        "http_probe" => json!({
            "subject": subject,
            "kind": kind,
            "url": clean(fields["url"].as_str().unwrap_or(""), 300),
            "ok": fields["ok"],
            "status_code": fields["status_code"],
            "latency_ms": fields["latency_ms"],
            "error": clean(fields["error"].as_str().unwrap_or(""), 300),
        }),
        "agent_text" => json!({
            "subject": subject,
            "kind": kind,
            "text": clean(fields["text"].as_str().unwrap_or(""), 1500),
            "delta": fields["delta"],
            "error": clean(fields["error"].as_str().unwrap_or(""), 400),
        }),
        "upstream_finding" => json!({
            "subject": subject,
            "kind": kind,
            "from_bot": clean(fields["from_bot"].as_str().unwrap_or(""), 120),
            "upstream_severity": fields["upstream_severity"],
            "title": clean(fields["title"].as_str().unwrap_or(""), 200),
            "summary": clean(fields["summary"].as_str().unwrap_or(""), 500),
        }),
        _ => {
            let mut text = String::new();
            for key in ["text", "stdout", "stderr", "error"] {
                if let Some(s) = fields[key].as_str() {
                    if !s.trim().is_empty() {
                        text.push_str(&clean(s, 1200));
                        text.push('\n');
                    }
                }
            }
            json!({
                "subject": subject,
                "kind": kind,
                "result": truncate_chars(text.trim(), 1500),
            })
        }
    }
}

/// Only extract the fields the user can review before sending. Never include env values,
/// entire raw payloads or session IDs.
pub fn evidence(db: &Database, bot_id: &str, version: &str, ids: &[i64]) -> Result<String> {
    ensure!((1..=10).contains(&ids.len()), "请选择 1 至 10 条记录");
    let bot = db.get_bot(bot_id)?.context("Bot 已删除")?;
    ensure!(task_version(&bot) == version, "任务已修改，请刷新学习中心");
    let spec = bot.effective_spec();
    let secrets = collect_secrets(db, &bot, &spec)?;
    let clean = |s: &str, n| clean_with_secrets(s, n, &secrets);

    let mut samples = Vec::new();
    let mut current = false;
    for id in ids {
        let r = db.get_bot_run(bot_id, *id)?.context("记录不存在或已清理")?;
        let payload = &r.output.payload;
        let known = payload["task_version"].as_str();
        ensure!(known.is_none_or(|v| v == version), "不能混用不同任务版本");
        current |= known.is_some();

        let mut events = Vec::new();
        let mut observations = Vec::new();
        for obs in payload["observations"]
            .as_array()
            .into_iter()
            .flatten()
            .take(5)
        {
            let fields = &obs["payload"];
            for event in fields["tool_events"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .take(25)
            {
                if events.len() < 25 {
                    events.push(clean(event, 200));
                }
            }
            observations.push(summarize_observation(obs, &secrets));
        }
        let mut sample = json!({
            "run": id,
            "version": if known.is_some() { "current" } else { "unknown" },
            "status": r.status,
            "events": events,
            "observations": observations,
            "error": clean(r.error.as_deref().unwrap_or(""), 400),
        });
        if observations.is_empty() {
            sample["result"] = Value::String(clean(&r.output.markdown, 1500));
        }
        samples.push(sample);
    }

    // Preserve version-scoping: never include current Bot goals or task definition when none of
    // the selected samples match the current task_version.
    let goals = spec
        .sources
        .iter()
        .filter(|s| s.enabled && current)
        .filter_map(|s| s.params["instruction"].as_str())
        .take(3)
        .map(|s| clean(s, 2000))
        .collect::<Vec<_>>();
    let task_definition = if current {
        Some(build_task_definition(db, &bot, &spec, &secrets)?)
    } else {
        None
    };

    Ok(serde_json::to_string_pretty(&json!({
        "task_definition": task_definition,
        "current_goals": goals,
        "samples": samples,
    }))?)
}

fn valid_learned_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.split('-').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

struct InterpreterSpec {
    command: &'static str,
    inline_flag: &'static str,
    extension: &'static str,
    shebang: &'static str,
}

fn interpreter_spec(raw: &str) -> Result<InterpreterSpec> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bash" | "" => Ok(InterpreterSpec {
            command: "/bin/bash",
            inline_flag: "-c",
            extension: "sh",
            shebang: "#!/usr/bin/env bash",
        }),
        "sh" => Ok(InterpreterSpec {
            command: "/bin/sh",
            inline_flag: "-c",
            extension: "sh",
            shebang: "#!/bin/sh",
        }),
        "zsh" => Ok(InterpreterSpec {
            command: "/bin/zsh",
            inline_flag: "-c",
            extension: "zsh",
            shebang: "#!/usr/bin/env zsh",
        }),
        "python3" | "python" => Ok(InterpreterSpec {
            command: "python3",
            inline_flag: "-c",
            extension: "py",
            shebang: "#!/usr/bin/env python3",
        }),
        "node" => Ok(InterpreterSpec {
            command: "node",
            inline_flag: "-e",
            extension: "mjs",
            shebang: "#!/usr/bin/env node",
        }),
        other => bail!("不支持的脚本解释器：{other}"),
    }
}

fn write_executable_script(path: &Path, content: &str) -> Result<()> {
    let parent = path.parent().context("无效脚本路径")?;
    fs::create_dir_all(parent)?;
    privacy::enforce_private_file(parent);
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    f.write_all(content.as_bytes())?;
    f.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(f.path(), fs::Permissions::from_mode(0o700))?;
    }
    f.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn ensure_unique_bot_id(db: &Database, base: &str) -> Result<String> {
    let clean_base = base.trim_matches('_');
    let root = if clean_base.is_empty() {
        "learned_cli"
    } else {
        clean_base
    };
    if db.get_bot(root)?.is_none() {
        return Ok(root.to_string());
    }
    for n in 2..=1000 {
        let candidate = format!("{root}_{n}");
        if db.get_bot(&candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    bail!("无法生成唯一的 Bot ID，请更换名称")
}

/// Persist a distilled CLI script as an executable file, registered Tool, and/or standalone `cli_task` Bot.
pub fn save_learned_cli(
    db: &Database,
    data_dir: &Path,
    req: &SaveLearnedCliRequest,
    now_iso: &str,
) -> Result<SaveLearnedCliResult> {
    let name = req.name.trim();
    ensure!(
        valid_learned_name(name),
        "名称需为 1–64 个小写字母、数字或单连字符，不得以连字符开头或结尾"
    );
    ensure!(
        req.create_bot || req.register_tool || req.export_file,
        "请至少选择一种保存去向（新建脚本 Bot / 注册 Tool / 导出脚本文件）"
    );
    let script_raw = req.script.trim();
    ensure!(
        !script_raw.is_empty() && script_raw.len() <= 64_000 && !script_raw.contains('\0'),
        "请检查脚本正文（不能为空且不超过 64 KB）"
    );
    let spec = interpreter_spec(&req.interpreter)?;
    let title = if req.title.trim().is_empty() {
        name.to_string()
    } else {
        req.title.trim().to_string()
    };
    let description = req.description.trim().to_string();
    let working_dir = req.working_dir.trim().to_string();

    let mut file_body = if script_raw.starts_with("#!") {
        script_raw.to_string()
    } else {
        format!("{}\n\n{}", spec.shebang, script_raw)
    };
    if !file_body.ends_with('\n') {
        file_body.push('\n');
    }

    let script_path = if req.export_file || req.register_tool {
        let target = std::path::absolute(data_dir)?
            .join("scripts")
            .join(format!("{name}.{}", spec.extension));
        write_executable_script(&target, &file_body)?;
        Some(target.to_string_lossy().into_owned())
    } else {
        None
    };

    let tool = if req.register_tool {
        let path_arg = script_path.clone().context("缺少脚本文件路径")?;
        let tool_id = format!("learned_{}", name.replace('-', "_"));
        let record = ToolRecord {
            id: tool_id,
            name: title.clone(),
            kind: "cli".to_string(),
            description: description.clone(),
            enabled: true,
            command: spec.command.to_string(),
            args_template: vec![path_arg],
            working_dir: working_dir.clone(),
            env: Vec::new(),
            timeout_seconds: 120,
            allow_exec: true,
            exclusive: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        Some(db.upsert_tool(&record, now_iso)?)
    } else {
        None
    };

    let bot = if req.create_bot {
        let source_bot = if req.source_bot_id.trim().is_empty() {
            None
        } else {
            db.get_bot(req.source_bot_id.trim())?
        };
        let params = json!({
            "script_command": spec.command,
            "script_args": [spec.inline_flag, script_raw],
            "stop_on_failure": true,
            "max_output_chars": 20000,
        });
        let mut bot_spec = BotSpec::from_legacy("cli_task", &params);
        if let Some(src_bot) = &source_bot {
            let src_spec = src_bot.effective_spec();
            bot_spec.judge = src_spec.judge;
            if !src_spec.routes.is_empty() {
                bot_spec.routes = src_spec.routes;
            }
        }
        if bot_spec.judge.predicates.is_empty() {
            bot_spec.judge.predicates.push(Predicate {
                metric: "failed".to_string(),
                op: CompareOp::Gt,
                value: 0.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "执行失败".to_string(),
            });
        }
        let mut cfg = BotConfig {
            params,
            ..Default::default()
        };
        cfg.execution.cwd = working_dir;
        if let Some(src_bot) = &source_bot {
            cfg.notify_enabled = src_bot.config.notify_enabled;
            cfg.notify_channels = src_bot.config.notify_channels.clone();
            cfg.execution.timeout = src_bot.config.execution.timeout;
        }
        let bot_id = ensure_unique_bot_id(db, &name.replace('-', "_"))?;
        Some(db.upsert_bot_with_spec(
            &bot_id,
            &title,
            &description,
            "cli_task",
            true,
            &cfg,
            Some(&bot_spec),
            now_iso,
        )?)
    } else {
        None
    };

    Ok(SaveLearnedCliResult {
        script_path,
        tool,
        bot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{beijing_now, format_beijing_sec},
        BotConfig, BotRunOutput,
    };
    #[test]
    fn versioned_history_is_scoped_and_redacted() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("faro.db"))?;
        let now = beijing_now();
        let stamp = format_beijing_sec(now);
        let mut cfg = BotConfig {
            params: json!({"instruction":"summarize"}),
            ..Default::default()
        };
        let bot = db.upsert_bot("a", "A", "", "agent_task", true, &cfg, &stamp)?;
        let version = task_version(&bot);
        assert_eq!(db.learning_stats()?[0].runs, 0);
        let mut ids = vec![];
        for days in [1, 2, 3, 4, 5, 6, 40] {
            let time = format_beijing_sec(now - chrono::Duration::days(days));
            let output = BotRunOutput {
                kind: "observation".into(),
                title: "".into(),
                summary: "".into(),
                item_count: 0,
                markdown: "token=hiddenvalue".into(),
                payload: if days == 6 {
                    json!({})
                } else {
                    json!({"task_version":version})
                },
            };
            ids.push(db.save_bot_run(
                "a",
                None,
                "manual",
                &time,
                &time,
                if days == 1 { "failed" } else { "ok" },
                "",
                "",
                "",
                0,
                0,
                false,
                &output,
                &[],
                None,
            )?);
        }
        let r = db.learning_stats()?.remove(0);
        assert_eq!(
            (r.runs, r.matched, r.matched_ok, r.matched_days),
            (6, 5, 4, 5)
        );
        assert!(!evidence(&db, "a", &version, &ids)?.contains("hiddenvalue"));
        assert!(evidence(&db, "b", &version, &ids).is_err());
        cfg.params = json!({"instruction":"different"});
        let edited = db.upsert_bot("a", "A", "", "agent_task", true, &cfg, &stamp)?;
        assert_eq!(db.learning_stats()?[0].matched, 0);
        assert!(evidence(&db, "a", &task_version(&edited), &ids).is_err());
        assert!(!evidence(&db, "a", &task_version(&edited), &ids[5..6])?.contains("different"));
        Ok(())
    }

    #[test]
    fn evidence_includes_task_definition_for_cli_and_agent_and_redacts_secrets() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("faro.db"))?;
        let now = format_beijing_sec(beijing_now());

        let tool = db.upsert_tool(
            &ToolRecord {
                id: "disk_tool".into(),
                name: "Disk Check".into(),
                kind: "cli".into(),
                description: "Inspect disk usage".into(),
                enabled: true,
                command: "/bin/df".into(),
                args_template: vec!["-h".into()],
                working_dir: "".into(),
                env: vec![("API_TOKEN".into(), "super_tool_secret_val".into())],
                timeout_seconds: 30,
                allow_exec: true,
                exclusive: false,
                created_at: String::new(),
                updated_at: String::new(),
            },
            &now,
        )?;
        assert_eq!(tool.id, "disk_tool");

        // 1. CLI Bot with script + env keys + judge predicate + custom_metrics
        let mut cli_cfg = BotConfig {
            params: json!({
                "script_command": "/bin/bash",
                "script_args": ["-c", "echo token=super_bot_secret_val; df -h /"]
            }),
            ..Default::default()
        };
        cli_cfg.execution.cwd = tmp.path().to_string_lossy().into_owned();
        cli_cfg
            .execution
            .env
            .insert("WEBHOOK_SECRET".into(), "super_bot_secret_val".into());
        cli_cfg
            .execution
            .env
            .insert("GIT_SSH_COMMAND".into(), "ssh -p 443".into());
        let mut cli_spec = BotSpec::from_legacy("cli_task", &cli_cfg.params);
        cli_spec.judge.predicates.push(Predicate {
            metric: "disk_used_pct".into(),
            op: CompareOp::Gte,
            value: 90.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "磁盘使用率过高".into(),
        });
        let cli_bot = db.upsert_bot_with_spec(
            "disk_bot",
            "磁盘巡检",
            "每日检查根目录空间",
            "cli_task",
            true,
            &cli_cfg,
            Some(&cli_spec),
            &now,
        )?;
        let cli_ver = task_version(&cli_bot);
        let cli_run_id = db.save_bot_run(
            "disk_bot",
            None,
            "manual",
            &now,
            &now,
            "ok",
            "",
            "",
            "",
            0,
            0,
            false,
            &BotRunOutput {
                kind: "observation".into(),
                title: "".into(),
                summary: "".into(),
                item_count: 0,
                markdown: "ok".into(),
                payload: json!({
                    "task_version": cli_ver,
                    "observations": [{
                        "subject": "cli",
                        "kind": "cli",
                        "payload": {
                            "tool_name": "/bin/bash",
                            "exit_code": 0,
                            "duration_ms": 42,
                            "stdout": "FARO_METRIC disk_used_pct=48\nused=super_bot_secret_val",
                            "stderr": "",
                            "custom_metrics": {"disk_used_pct": 48.0}
                        }
                    }]
                }),
            },
            &[],
            None,
        )?;
        let raw_ev = evidence(&db, "disk_bot", &cli_ver, &[cli_run_id])?;
        assert!(!raw_ev.contains("super_bot_secret_val"));
        assert!(!raw_ev.contains("ssh -p 443"));
        let ev: Value = serde_json::from_str(&raw_ev)?;
        let def = &ev["task_definition"];
        assert_eq!(def["working_dir"], tmp.path().to_string_lossy().as_ref());
        assert_eq!(def["env_keys"], json!(["GIT_SSH_COMMAND", "WEBHOOK_SECRET"]));
        assert_eq!(def["sources"][0]["mode"], "script");
        assert_eq!(def["sources"][0]["script_command"], "/bin/bash");
        assert_eq!(def["judge_rules"][0]["metric"], "disk_used_pct");
        assert_eq!(
            ev["samples"][0]["observations"][0]["custom_metrics"]["disk_used_pct"],
            48.0
        );

        // 2. Agent Bot with bound tool + detailed tool_events + unknown-version isolation
        let mut agent_cfg = BotConfig {
            params: json!({"instruction": "Run disk_tool and report usage"}),
            tool_ids: vec!["disk_tool".into()],
            ..Default::default()
        };
        agent_cfg.execution.cwd = "/tmp".into();
        let agent_bot = db.upsert_bot("agent_disk", "Agent Disk", "", "agent_task", true, &agent_cfg, &now)?;
        let agent_ver = task_version(&agent_bot);
        let agent_run_known = db.save_bot_run(
            "agent_disk",
            None,
            "manual",
            &now,
            &now,
            "ok",
            "",
            "",
            "",
            0,
            0,
            false,
            &BotRunOutput {
                kind: "observation".into(),
                title: "".into(),
                summary: "".into(),
                item_count: 0,
                markdown: "48%".into(),
                payload: json!({
                    "task_version": agent_ver,
                    "observations": [{
                        "subject": "agent_report",
                        "kind": "agent_text",
                        "payload": {
                            "text": "Disk 48% with super_tool_secret_val",
                            "tool_events": ["requested:Bash: df -h /", "completed:command_execution: df -h /"]
                        }
                    }]
                }),
            },
            &[],
            None,
        )?;
        let agent_run_unknown = db.save_bot_run(
            "agent_disk",
            None,
            "manual",
            &now,
            &now,
            "ok",
            "",
            "",
            "",
            0,
            0,
            false,
            &BotRunOutput {
                kind: "observation".into(),
                title: "".into(),
                summary: "".into(),
                item_count: 0,
                markdown: "old".into(),
                payload: json!({}),
            },
            &[],
            None,
        )?;

        let agent_ev_raw = evidence(&db, "agent_disk", &agent_ver, &[agent_run_known])?;
        assert!(!agent_ev_raw.contains("super_tool_secret_val"));
        let agent_ev: Value = serde_json::from_str(&agent_ev_raw)?;
        assert_eq!(agent_ev["task_definition"]["sources"][0]["tools"][0]["id"], "disk_tool");
        assert_eq!(agent_ev["task_definition"]["sources"][0]["tools"][0]["command"], "/bin/df");
        assert_eq!(agent_ev["samples"][0]["events"][0], "requested:Bash: df -h /");

        let unknown_ev: Value = serde_json::from_str(&evidence(
            &db,
            "agent_disk",
            &agent_ver,
            &[agent_run_unknown],
        )?)?;
        assert!(unknown_ev["task_definition"].is_null());
        assert_eq!(unknown_ev["current_goals"], json!([]));

        Ok(())
    }

    #[test]
    fn save_learned_cli_writes_script_registers_tool_and_creates_bot() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("faro.db"))?;
        let now = format_beijing_sec(beijing_now());

        let mut src_cfg = BotConfig {
            params: json!({"instruction": "Check disk"}),
            ..Default::default()
        };
        src_cfg
            .execution
            .env
            .insert("API_TOKEN".into(), "secret_should_not_copy".into());
        let mut src_spec = BotSpec::from_legacy("agent_task", &src_cfg.params);
        src_spec.judge.predicates.push(Predicate {
            metric: "disk_pct".into(),
            op: CompareOp::Gte,
            value: 85.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "空间告警".into(),
        });
        db.upsert_bot_with_spec(
            "src_ai",
            "AI 巡检",
            "",
            "agent_task",
            true,
            &src_cfg,
            Some(&src_spec),
            &now,
        )?;

        // Reject invalid path traversal names
        let bad = SaveLearnedCliRequest {
            name: "../evil".into(),
            title: "Evil".into(),
            description: String::new(),
            interpreter: "bash".into(),
            script: "echo hi".into(),
            working_dir: String::new(),
            source_bot_id: "src_ai".into(),
            create_bot: false,
            register_tool: false,
            export_file: true,
        };
        assert!(save_learned_cli(&db, tmp.path(), &bad, &now).is_err());

        let ok_req = SaveLearnedCliRequest {
            name: "disk-check-cli".into(),
            title: "磁盘巡检（脚本版）".into(),
            description: "Distilled from AI 巡检".into(),
            interpreter: "bash".into(),
            script: "set -euo pipefail\necho FARO_METRIC disk_pct=12".into(),
            working_dir: "/tmp".into(),
            source_bot_id: "src_ai".into(),
            create_bot: true,
            register_tool: true,
            export_file: true,
        };
        let res = save_learned_cli(&db, tmp.path(), &ok_req, &now)?;
        let path = Path::new(res.script_path.as_ref().unwrap());
        assert!(path.exists());
        let disk_text = fs::read_to_string(path)?;
        assert!(disk_text.starts_with("#!/usr/bin/env bash\n"));
        assert!(disk_text.contains("FARO_METRIC disk_pct=12"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path)?.permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }

        let tool = res.tool.unwrap();
        assert_eq!(tool.id, "learned_disk_check_cli");
        assert!(tool.allow_exec);
        assert_eq!(tool.command, "/bin/bash");
        assert_eq!(tool.args_template, vec![path.to_string_lossy().into_owned()]);

        let bot = res.bot.unwrap();
        assert_eq!(bot.id, "disk_check_cli");
        assert_eq!(bot.bot_type, "cli_task");
        assert!(bot.config.execution.env.is_empty());
        assert_eq!(bot.config.execution.cwd, "/tmp");
        let saved_spec = bot.effective_spec();
        assert_eq!(saved_spec.sources[0].adapter, "cli");
        assert_eq!(saved_spec.judge.predicates[0].metric, "disk_pct");

        Ok(())
    }
}
