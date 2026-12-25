//! Built-in AI Bot Builder helpers: single-source Skill loading, strictly desensitized
//! workspace context snapshots, temporary builder session directory setup, and read-only
//! `bundle.json` inspection/validation.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::agent_cli::DetectedAgentCli;
use crate::config::{local_tz_label, RuntimePaths};
use crate::db::Database;
use crate::portability::{preview_import_bots, BotExportBundle, ImportPreview};
use crate::privacy::enforce_private_file;

pub const DEFAULT_BOT_BUILDER_SKILL_MD: &str =
    include_str!("../../../config/prompts/bot_builder_skill.md");
pub const BUILDER_SKILL_FILENAME: &str = "SKILL.md";
pub const BUILDER_CONTEXT_FILENAME: &str = "workspace_context.json";
pub const BUILDER_BUNDLE_FILENAME: &str = "bundle.json";

/// Load the Bot Builder Skill, preferring a non-empty disk override at
/// `<prompts_dir>/bot_builder_skill.md` and falling back to the embedded copy.
pub fn load_bot_builder_skill(prompts_dir: Option<&Path>) -> String {
    prompts_dir
        .map(|d| d.join("bot_builder_skill.md"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BOT_BUILDER_SKILL_MD.to_string())
}

/// Default directory where AI-generated helper scripts are stored so they survive
/// temporary builder session cleanup.
pub fn managed_scripts_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("scripts")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderSelectedRuntime {
    pub cli_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderCliSummary {
    pub cli_id: String,
    pub name: String,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderSharedRuntimeSummary {
    pub id: String,
    pub name: String,
    pub cli_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderDeliveryTargetSummary {
    pub id: String,
    pub name: String,
    pub channel: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderBotSummary {
    pub id: String,
    pub name: String,
    pub bot_type: String,
    pub adapters: Vec<String>,
    pub description: String,
    pub enabled: bool,
}

/// Read-only, strictly desensitized workspace snapshot exposed to the Builder Agent CLI.
/// Contains NO webhook URLs, NO `app_secret`, NO proxy URLs, and NO environment variable values.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderWorkspaceContext {
    pub platform: String,
    pub timezone: String,
    pub managed_scripts_dir: String,
    pub bundle_output_path: String,
    pub selected_builder_runtime: BuilderSelectedRuntime,
    pub available_clis: Vec<BuilderCliSummary>,
    pub shared_runtimes: Vec<BuilderSharedRuntimeSummary>,
    pub delivery_targets: Vec<BuilderDeliveryTargetSummary>,
    pub existing_bots: Vec<BuilderBotSummary>,
}

pub fn build_workspace_context(
    db: &Database,
    data_dir: &Path,
    available_clis: &[DetectedAgentCli],
    selected_cli_id: &str,
    selected_model: &str,
) -> Result<BuilderWorkspaceContext> {
    let settings = db.get_settings()?;
    let bots = db.list_bots()?;
    let scripts_dir = managed_scripts_dir(data_dir);

    let clis = available_clis
        .iter()
        .filter(|c| c.runnable)
        .map(|c| BuilderCliSummary {
            cli_id: c.id.clone(),
            name: c.name.clone(),
            models: c.models.iter().map(|m| m.id.clone()).collect(),
        })
        .collect();

    let shared_runtimes = settings
        .agent_runtimes
        .into_iter()
        .map(|r| BuilderSharedRuntimeSummary {
            id: r.id,
            name: r.name,
            cli_id: r.cli_id,
            model: r.model,
        })
        .collect();

    let delivery_targets = settings
        .delivery_targets
        .into_iter()
        .map(|t| BuilderDeliveryTargetSummary {
            id: t.id,
            name: t.name,
            channel: t.channel,
            enabled: t.enabled,
        })
        .collect();

    let existing_bots = bots
        .into_iter()
        .map(|b| {
            let adapters = b.effective_spec().adapters();
            BuilderBotSummary {
                id: b.id,
                name: b.name,
                bot_type: b.bot_type,
                adapters,
                description: b.description,
                enabled: b.enabled,
            }
        })
        .collect();

    Ok(BuilderWorkspaceContext {
        platform: std::env::consts::OS.to_string(),
        timezone: local_tz_label(),
        managed_scripts_dir: scripts_dir.display().to_string(),
        bundle_output_path: format!("./{BUILDER_BUNDLE_FILENAME}"),
        selected_builder_runtime: BuilderSelectedRuntime {
            cli_id: selected_cli_id.to_string(),
            model: selected_model.to_string(),
        },
        available_clis: clis,
        shared_runtimes,
        delivery_targets,
        existing_bots,
    })
}

/// Prepare a temporary builder working directory with `SKILL.md` and `workspace_context.json`,
/// and ensure the managed scripts directory exists with private (`0700`) permissions.
pub fn prepare_builder_dir(
    builder_root: &Path,
    paths: &RuntimePaths,
    db: &Database,
    available_clis: &[DetectedAgentCli],
    selected_cli_id: &str,
    selected_model: &str,
) -> Result<PathBuf> {
    std::fs::create_dir_all(builder_root)
        .with_context(|| format!("无法创建工作台目录 {}", builder_root.display()))?;
    let scripts_dir = managed_scripts_dir(&paths.data_dir);
    std::fs::create_dir_all(&scripts_dir)
        .with_context(|| format!("无法创建脚本目录 {}", scripts_dir.display()))?;
    enforce_private_file(&scripts_dir);

    let skill_md = load_bot_builder_skill(paths.prompts_dir.as_deref());
    let skill_path = builder_root.join(BUILDER_SKILL_FILENAME);
    std::fs::write(&skill_path, skill_md)
        .with_context(|| format!("无法写入 {}", skill_path.display()))?;

    let ctx = build_workspace_context(
        db,
        &paths.data_dir,
        available_clis,
        selected_cli_id,
        selected_model,
    )?;
    let ctx_path = builder_root.join(BUILDER_CONTEXT_FILENAME);
    let ctx_json = serde_json::to_string_pretty(&ctx)?;
    std::fs::write(&ctx_path, format!("{ctx_json}\n"))
        .with_context(|| format!("无法写入 {}", ctx_path.display()))?;
    enforce_private_file(&ctx_path);

    Ok(builder_root.to_path_buf())
}

/// Concise system instruction injected into interactive Builder Agent CLIs.
pub fn builder_system_prompt() -> String {
    format!(
        "你是 Faro 内置的 AI Bot 创建助手。请先阅读当前目录中的 `./{BUILDER_SKILL_FILENAME}`（完整规范与五维度评估标准）和 `./{BUILDER_CONTEXT_FILENAME}`（脱敏工作区快照）。\n\
         - 按五维度评估用户需求，决定单 Bot 还是多 Bot 联动，并配齐全部设置；\n\
         - 如需编写脚本，仅写入 `workspace_context.json` 的 `managed_scripts_dir` 目录并 `chmod +x`；绝不要直接读取或写入 `faro.db`，也不要硬编码任何密钥；\n\
         - 方案确认或调整完成后，将合法的 `faro-bots-v1` JSON 写入当前目录的 `./{BUILDER_BUNDLE_FILENAME}`（修改时保持原有 Bot/Schedule ID 原地覆盖更新）。"
    )
}

/// Default kickoff prompt used when the user starts the Builder terminal without typing
/// an initial requirement.
pub fn default_kickoff_prompt() -> &'static str {
    "请先阅读当前目录的 SKILL.md 和 workspace_context.json，简短说明你已了解当前环境，然后问我想创建什么 Faro Bot。"
}

/// Read and pre-validate `./bundle.json` without mutating SQLite.
/// Returns `Ok(None)` if the file does not exist yet or is empty.
pub fn inspect_builder_bundle(
    db: &Database,
    bundle_path: &Path,
    allowed_overwrite_bots: &HashSet<String>,
    allowed_overwrite_schedules: &HashSet<String>,
    prior_bot_remaps: &HashMap<String, String>,
    prior_schedule_remaps: &HashMap<String, String>,
) -> Result<Option<(BotExportBundle, ImportPreview)>> {
    if !bundle_path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(bundle_path)
        .with_context(|| format!("读取 {} 失败", bundle_path.display()))?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let bundle: BotExportBundle =
        serde_json::from_str(&raw).map_err(|e| anyhow::anyhow!("bundle.json JSON 格式无效：{e}"))?;
    let preview = preview_import_bots(
        db,
        &bundle,
        allowed_overwrite_bots,
        allowed_overwrite_schedules,
        prior_bot_remaps,
        prior_schedule_remaps,
    )?;
    Ok(Some((bundle, preview)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_cli::AgentModel;
    use crate::config::{AgentRuntime, AppSettings, DeliveryTarget, ResolvedAgentRuntime};
    use crate::models::{BotConfig, BotSpec, ChainTrigger, RouteSpec, SourceSpec};
    use crate::portability::{import_bots_scoped, ExportedBot, ExportedSchedule, EXPORT_SCHEMA_V1};
    use std::collections::BTreeMap;

    #[test]
    fn workspace_context_strictly_excludes_all_secrets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path().join("faro.db"))?;
        let mut settings = AppSettings::default();
        settings.egress_proxy_url = "http://alice:super-proxy-pass@proxy.local:8080".into();
        settings.delivery_targets.push(DeliveryTarget {
            id: "feishu_ops".into(),
            name: "运维群".into(),
            channel: "feishu".into(),
            url: "https://open.feishu.cn/open-apis/bot/v2/hook/secret-hook-token-999".into(),
            app_id: "cli_secret_app".into(),
            app_secret: "telegram-super-secret-value".into(),
            target_kind: "chat".into(),
            target: "oc_123".into(),
            enabled: true,
        });
        settings.agent_runtimes.push(AgentRuntime {
            id: "rt_work".into(),
            name: "工作环境".into(),
            cli_id: "claude".into(),
            command: "/opt/homebrew/bin/claude".into(),
            env: BTreeMap::from([("ANTHROPIC_API_KEY".into(), "sk-ant-top-secret".into())]),
            model: "claude-sonnet-4-5".into(),
        });
        db.save_settings(&settings, "2026-12-25T14:00:00+08:00")?;

        let mut bot_cfg = BotConfig::default();
        bot_cfg
            .execution
            .env
            .insert("MY_PRIVATE_TOKEN".into(), "bot-env-top-secret".into());
        bot_cfg.agent_runtime = Some(ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: "/opt/homebrew/bin/claude".into(),
            model: "claude-sonnet-4-5".into(),
            env: BTreeMap::from([("INLINE_RT_SECRET".into(), "inline-rt-secret-val".into())]),
        });
        let bot_spec = BotSpec {
            sources: vec![SourceSpec {
                id: "cli".into(),
                adapter: "cli".into(),
                params: serde_json::json!({"script_command": "/bin/echo", "script_args": ["ok"]}),
                ..SourceSpec::default()
            }],
            routes: vec![RouteSpec::default()],
            ..BotSpec::default()
        };
        db.upsert_bot_with_spec(
            "existing_bot",
            "现有巡检",
            "测试机器人",
            "cli_task",
            true,
            &bot_cfg,
            Some(&bot_spec),
            "2026-12-25T14:00:00+08:00",
        )?;

        let clis = vec![
            DetectedAgentCli {
                id: "codex".into(),
                name: "Codex".into(),
                command: "/opt/homebrew/bin/codex".into(),
                version: "1.0".into(),
                models: vec![AgentModel {
                    id: "gpt-5".into(),
                    label: "GPT-5".into(),
                    description: "".into(),
                }],
                note: "".into(),
                runnable: true,
            },
            DetectedAgentCli {
                id: "opencode".into(),
                name: "OpenCode".into(),
                command: "/opt/homebrew/bin/opencode".into(),
                version: "1.0".into(),
                models: vec![],
                note: "".into(),
                runnable: false,
            },
        ];

        let ctx = build_workspace_context(&db, dir.path(), &clis, "codex", "gpt-5")?;
        let json = serde_json::to_string_pretty(&ctx)?;

        // Must exclude ALL sensitive values and URLs.
        for secret in [
            "super-proxy-pass",
            "proxy.local",
            "secret-hook-token-999",
            "open.feishu.cn",
            "telegram-super-secret-value",
            "cli_secret_app",
            "sk-ant-top-secret",
            "bot-env-top-secret",
            "inline-rt-secret-val",
        ] {
            assert!(
                !json.contains(secret),
                "workspace_context leaked secret '{secret}':\n{json}"
            );
        }

        // Must include safe catalog fields needed for Bot creation.
        assert_eq!(ctx.delivery_targets.len(), 1);
        assert_eq!(ctx.delivery_targets[0].id, "feishu_ops");
        assert_eq!(ctx.delivery_targets[0].name, "运维群");
        assert_eq!(ctx.delivery_targets[0].channel, "feishu");
        assert_eq!(ctx.available_clis.len(), 1);
        assert_eq!(ctx.available_clis[0].cli_id, "codex");
        assert_eq!(ctx.shared_runtimes.len(), 1);
        assert_eq!(ctx.shared_runtimes[0].id, "rt_work");
        assert_eq!(ctx.existing_bots.len(), 1);
        assert_eq!(ctx.existing_bots[0].id, "existing_bot");
        assert_eq!(ctx.existing_bots[0].adapters, vec!["cli"]);
        Ok(())
    }

    #[test]
    fn prepare_builder_dir_writes_skill_context_and_scripts_dir() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let data_dir = dir.path().join("data");
        let builder_dir = dir.path().join("builder");
        let paths = RuntimePaths::from_data_dir(&data_dir);
        let db = Database::open(&paths.db_path)?;

        let out = prepare_builder_dir(&builder_dir, &paths, &db, &[], "claude", "")?;
        assert_eq!(out, builder_dir);
        assert!(managed_scripts_dir(&data_dir).is_dir());
        assert!(builder_dir.join(BUILDER_SKILL_FILENAME).is_file());
        assert!(builder_dir.join(BUILDER_CONTEXT_FILENAME).is_file());
        let skill = std::fs::read_to_string(builder_dir.join(BUILDER_SKILL_FILENAME))?;
        assert!(skill.contains("name: faro-bot-builder"));
        assert!(skill.contains("bundle.json"));
        Ok(())
    }

    #[test]
    fn inspect_builder_bundle_handles_missing_invalid_and_valid_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path().join("faro.db"))?;
        let bundle_path = dir.path().join(BUILDER_BUNDLE_FILENAME);
        let empty_set = HashSet::new();
        let empty_map = HashMap::new();

        // Missing -> Ok(None)
        assert!(inspect_builder_bundle(
            &db,
            &bundle_path,
            &empty_set,
            &empty_set,
            &empty_map,
            &empty_map
        )?
        .is_none());

        // Malformed JSON -> Err
        std::fs::write(&bundle_path, "{ not valid json")?;
        assert!(inspect_builder_bundle(
            &db,
            &bundle_path,
            &empty_set,
            &empty_set,
            &empty_map,
            &empty_map
        )
        .is_err());

        // Valid 2-Bot chain + schedule -> Ok(Some)
        let bundle = BotExportBundle {
            schema: EXPORT_SCHEMA_V1.into(),
            exported_at: "2026-12-25T14:00:00+08:00".into(),
            bots: vec![
                ExportedBot {
                    id: "probe_up".into(),
                    name: "探活".into(),
                    description: "".into(),
                    bot_type: "cli_task".into(),
                    enabled: true,
                    config: BotConfig::default(),
                    spec: BotSpec {
                        sources: vec![SourceSpec {
                            id: "probe".into(),
                            adapter: "http-probe".into(),
                            params: serde_json::json!({"targets": [{"url": "https://example.com"}]}),
                            ..SourceSpec::default()
                        }],
                        routes: vec![RouteSpec {
                            channels: vec!["missing_slack".into()],
                            ..RouteSpec::default()
                        }],
                        ..BotSpec::default()
                    },
                },
                ExportedBot {
                    id: "triage_down".into(),
                    name: "归因".into(),
                    description: "".into(),
                    bot_type: "agent_task".into(),
                    enabled: true,
                    config: BotConfig {
                        chain_trigger: Some(ChainTrigger {
                            enabled: true,
                            upstream_bot_id: "probe_up".into(),
                            when: "on_attention".into(),
                        }),
                        ..BotConfig::default()
                    },
                    spec: BotSpec {
                        sources: vec![SourceSpec {
                            id: "agent".into(),
                            adapter: "agent".into(),
                            params: serde_json::json!({"instruction": "分析"}),
                            ..SourceSpec::default()
                        }],
                        ..BotSpec::default()
                    },
                },
            ],
            schedules: vec![ExportedSchedule {
                id: "sch_probe".into(),
                name: "每 5 分钟".into(),
                enabled: true,
                hour: 9,
                minute: 0,
                weekdays: vec![1, 2, 3, 4, 5, 6, 7],
                recurrence: "interval:5".into(),
                bot_ids: vec!["probe_up".into()],
            }],
        };
        std::fs::write(&bundle_path, serde_json::to_string_pretty(&bundle)?)?;
        let (_, preview) = inspect_builder_bundle(
            &db,
            &bundle_path,
            &empty_set,
            &empty_set,
            &empty_map,
            &empty_map,
        )?
        .expect("should return preview");
        assert_eq!(preview.bots.len(), 2);
        assert_eq!(preview.bots[0].id, "probe_up");
        assert_eq!(preview.bots[1].upstream_bot_id.as_deref(), Some("probe_up"));
        assert_eq!(preview.schedules.len(), 1);
        assert!(!preview.warnings.is_empty());
        // Preview must not write to SQLite
        assert!(db.list_bots()?.is_empty());

        // Scoped import + verify second update reuses same IDs
        let out = import_bots_scoped(
            &db,
            &bundle,
            false,
            &empty_set,
            &empty_set,
            &empty_map,
            &empty_map,
        )?;
        assert_eq!(out.imported_bot_ids, vec!["probe_up", "triage_down"]);
        Ok(())
    }
}
