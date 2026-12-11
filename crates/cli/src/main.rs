use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::Value;
use std::path::PathBuf;
use faro_core::config::{beijing_now, format_beijing_sec, RuntimePaths};
use faro_core::db::Database;
use faro_core::models::{BotConfig, SourceConfig, ToolRecord, VulnScanParams};
use faro_core::pipeline::{
    build_digest_only, ensure_initialized, ingest_external_file, preview_bot_digest, run_bot,
    run_pipeline, BotRunOptions, RunOptions,
};
use faro_core::scheduler::{
    current_scheduler_state, list_schedules_with_next, run_schedule_now, run_scheduler_loop,
    SchedulerController,
};

#[derive(Parser, Debug)]
#[command(
    name = "faro",
    version,
    about = "Faro — 确定性优先的观察系统：规则处理全量，模型只裁决例外"
)]
struct Cli {
    /// 自定义数据目录 (默认自动发现工作区 data/ 或系统应用数据目录)
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// 前台运行守护进程：按各 Bot 的频率观察并判定
    Daemon {
        /// 启动时立即执行一次完整抓取与报告
        #[arg(long)]
        run_now: bool,
    },
    /// 立即执行一次观察、判定与通知
    Run(RunArgs),
    /// 基于本地数据库直接重新生成指定窗口的日报（不重新抓取网络）
    Digest(DigestArgs),
    /// 查看或管理漏洞信源
    Sources {
        #[command(subcommand)]
        action: SourcesAction,
    },
    /// 管理功能 Bot（创建、查看、手动运行、删除）
    Bots {
        #[command(subcommand)]
        action: BotsAction,
    },
    /// 管理多目标定时/计划任务（绑定 1..N 个 Bot）
    Schedules {
        #[command(subcommand)]
        action: SchedulesAction,
    },
    /// 管理可复用工具注册表（CLI / MCP / Skill），供 Bot 引用
    Tools {
        #[command(subcommand)]
        action: ToolsAction,
    },
    /// 导入本地或外部补充的高危漏洞 JSON 文件（如阿里云 AVD 人工导出的高危清单）
    Ingest {
        #[arg(long, default_value = "avd_external")]
        source: String,
        #[arg(long)]
        file: PathBuf,
    },
    /// 查看或更新配置（定时时间、通知渠道、LLM 插槽、代理等）
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// 查看数据库、信源与定时任务状态
    Status {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args, Debug)]
struct RunArgs {
    #[arg(long)]
    bot: Option<String>,
    #[arg(long)]
    date: Option<String>,
    #[arg(long)]
    hours: Option<i64>,
    #[arg(long)]
    all_high: bool,
    #[arg(long)]
    include_backfill: bool,
    #[arg(long)]
    dry_run: bool,
    #[arg(long = "source")]
    sources: Vec<String>,
    #[arg(long = "channel")]
    channels: Vec<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct DigestArgs {
    #[arg(long)]
    bot: Option<String>,
    #[arg(long)]
    date: Option<String>,
    #[arg(long)]
    hours: Option<i64>,
    #[arg(long)]
    all_high: bool,
    #[arg(long)]
    include_backfill: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Subcommand, Debug)]
enum BotsAction {
    List {
        #[arg(long)]
        json: bool,
    },
    Create {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        description: String,
        /// faro | rss_digest | http_monitor | ai_brief
        #[arg(long, default_value = "faro")]
        bot_type: String,
        /// 类型专属 JSON 参数 (可选)
        #[arg(long)]
        params: Option<String>,
        /// faro 快捷参数：逗号分隔信源 ID
        #[arg(long, default_value = "")]
        sources: String,
        #[arg(long, default_value_t = 24)]
        hours: i64,
        #[arg(long)]
        all_high: bool,
        /// 逗号分隔的工具 ID，绑定到该 Bot
        #[arg(long, default_value = "")]
        tools: String,
    },
    Run {
        id: String,
        #[arg(long)]
        hours: Option<i64>,
        #[arg(long)]
        all_high: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    Delete { id: String },
}

#[derive(Subcommand, Debug)]
enum SchedulesAction {
    List {
        #[arg(long)]
        json: bool,
    },
    Create {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        /// 格式 HH:MM，例如 09:00
        #[arg(long, default_value = "09:00")]
        time: String,
        /// 逗号分隔目标 Bot ID（支持多选）
        #[arg(long)]
        bots: String,
        /// 逗号分隔星期 1..7（1=周一..7=周日，默认每天）
        #[arg(long, default_value = "1,2,3,4,5,6,7")]
        weekdays: String,
    },
    Run { id: String },
    Enable { id: String },
    Disable { id: String },
    Delete { id: String },
}

#[derive(Subcommand, Debug)]
enum SourcesAction {
    List {
        #[arg(long)]
        json: bool,
    },
    Enable { id: String },
    Disable { id: String },
    Add {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        kind: String,
        #[arg(long, default_value = "T1_5")]
        tier: String,
        #[arg(long, default_value = "{}")]
        config: String,
    },
}

#[derive(Subcommand, Debug)]
enum ToolsAction {
    List {
        #[arg(long)]
        json: bool,
    },
    /// 注册或更新一个工具
    Add {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        /// cli | mcp | skill
        #[arg(long, default_value = "cli")]
        kind: String,
        #[arg(long, default_value = "")]
        description: String,
        /// cli: 可执行文件路径；mcp: server 命令；skill: 含 SKILL.md 的目录
        #[arg(long)]
        command: String,
        /// 固定前置参数（可重复）
        #[arg(long = "arg")]
        args: Vec<String>,
        #[arg(long, default_value = "")]
        working_dir: String,
        /// 环境变量 KEY=VALUE（可重复）
        #[arg(long = "env")]
        env: Vec<String>,
        #[arg(long, default_value_t = 120)]
        timeout: u64,
        /// 必须显式授权才允许执行
        #[arg(long)]
        allow_exec: bool,
        /// 独占：只允许一个 Bot 绑定，避免互相影响
        #[arg(long)]
        exclusive: bool,
    },
    Remove {
        id: String,
    },
    /// 试运行一次工具（不写入数据库）
    Test {
        id: String,
        #[arg(long = "arg")]
        args: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigAction {
    Show {
        #[arg(long)]
        json: bool,
    },
    Set {
        #[arg(long)]
        schedule_enabled: Option<bool>,
        /// 格式 HH:MM，例如 09:00
        #[arg(long)]
        schedule_time: Option<String>,
        #[arg(long)]
        lookback_hours: Option<i64>,
        #[arg(long)]
        all_high: Option<bool>,
        #[arg(long)]
        notify_enabled: Option<bool>,
        /// 逗号分隔渠道列表，如 file,feishu,dingtalk,wecom,generic
        #[arg(long)]
        notify_channels: Option<String>,
        #[arg(long)]
        webhook_feishu: Option<String>,
        #[arg(long)]
        webhook_dingtalk: Option<String>,
        #[arg(long)]
        webhook_wecom: Option<String>,
        #[arg(long)]
        webhook_generic: Option<String>,
        #[arg(long)]
        llm_enabled: Option<bool>,
        #[arg(long)]
        llm_base_url: Option<String>,
        #[arg(long)]
        llm_api_key: Option<String>,
        #[arg(long)]
        llm_model: Option<String>,
        #[arg(long)]
        egress_proxy: Option<String>,
        #[arg(long)]
        allow_private_network: Option<bool>,
    },
}

fn check_bot_run_status(run: &faro_core::BotRunRecord) -> Result<()> {
    if run.status == "failed" {
        bail!("Bot '{}' 执行失败：{}", run.bot_id, run.error.as_deref().unwrap_or("请查看运行记录"));
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = RuntimePaths::discover(cli.data_dir, None);
    let db = Database::open(&paths.db_path)?;
    ensure_initialized(&db, &paths)?;
    if let Err(error) = faro_core::agent_cli::remove_legacy_explore_files(&paths.data_dir) {
        eprintln!("Faro 无法清理旧探索文件：{error}");
    }

    match cli.command {
        Commands::Daemon { run_now } => {
            let schedules = list_schedules_with_next(&db)?;
            let state = current_scheduler_state(&db, false)?;
            println!(
                "[faro daemon] 数据目录: {} | 定时规则: {} 条 (已启用 {} 条) | 最近触发: {}",
                paths.data_dir.display(),
                schedules.len(),
                schedules.iter().filter(|s| s.enabled).count(),
                state.next_run_at
            );
            for s in &schedules {
                println!(
                    "  - [{}] {} {:02}:{:02} (+08:00) -> bots=[{}] | 下次: {}",
                    if s.enabled { "ON" } else { "OFF" },
                    s.name,
                    s.hour,
                    s.minute,
                    s.bot_ids.join(", "),
                    s.next_run_at
                );
            }

            let controller = SchedulerController::new();
            if run_now {
                println!("[faro daemon] 正在立即运行所有已启用定时任务...");
                for s in schedules.iter().filter(|s| s.enabled) {
                    let runs = run_schedule_now(&db, &paths, &controller, &s.id, "cli", None).await?;
                    println!(
                        "[faro daemon] 任务 {} 完成: {} 个 Bot",
                        s.id,
                        runs.len()
                    );
                }
            }

            let paths_cl = paths.clone();
            tokio::select! {
                _ = run_scheduler_loop(paths_cl, controller, |tick| {
                    let ts = format_beijing_sec(beijing_now());
                    if let Some(findings) = tick.health {
                        for finding in findings {
                            eprintln!("[{ts}] bot={} {} · {}", finding.bot_id, finding.title, finding.summary);
                        }
                    } else if let Some(e) = tick.error {
                        eprintln!("[{ts}] {} schedule={}: {e}", tick.event, tick.schedule_id);
                    } else {
                        if let Some(status) = tick.status {
                            println!("[{ts}] schedule={} status={status}", tick.schedule_id);
                        }
                        for r in &tick.runs {
                            println!(
                                "[{ts}] {} schedule={} bot={} status={} focus={} secondary={}",
                                tick.event,
                                tick.schedule_id,
                                r.bot_id,
                                r.status,
                                r.focus_count,
                                r.secondary_count
                            );
                        }
                    }
                }) => {}
                _ = tokio::signal::ctrl_c() => {
                    println!("\n[faro daemon] 收到退出信号，安全退出。");
                }
            }
        }
        Commands::Run(args) => {
            if let Some(bot_id) = args.bot {
                let opts = BotRunOptions {
                    date: args.date,
                    lookback_hours: args.hours,
                    all_high: if args.all_high { Some(true) } else { None },
                    include_backfill: if args.include_backfill { Some(true) } else { None },
                    dry_run: args.dry_run,
                    deliver: true,
                    schedule_id: None,
                    trigger_type: "cli".to_string(),
                    ..BotRunOptions::default()
                };
                let run_rec = run_bot(&db, &paths, &bot_id, &opts).await?;
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&run_rec)?);
                } else {
                    println!("{}", run_rec.output.markdown);
                    println!("---");
                    println!("Bot `{}` 投递结果:", run_rec.bot_id);
                    for d in &run_rec.deliveries {
                        println!("  - {}: [{}] {}", d.channel_id, d.status, d.detail);
                    }
                }
                check_bot_run_status(&run_rec)?;
            } else {
                let opts = RunOptions {
                    date: args.date,
                    lookback_hours: args.hours,
                    all_high: if args.all_high { Some(true) } else { None },
                    include_backfill: args.include_backfill,
                    dry_run: args.dry_run,
                    deliver: true,
                    channels: if args.channels.is_empty() {
                        None
                    } else {
                        Some(args.channels)
                    },
                    source_filter: if args.sources.is_empty() {
                        None
                    } else {
                        Some(args.sources)
                    },
                };
                let res = run_pipeline(&db, &paths, &opts).await?;
                if args.json {
                    println!("{}", serde_json::to_string_pretty(&res)?);
                } else {
                    println!("{}", res.digest.markdown);
                    println!("---");
                    println!("投递结果:");
                    for d in &res.deliveries {
                        println!("  - {}: [{}] {}", d.channel_id, d.status, d.detail);
                    }
                }
            }
        }
        Commands::Digest(args) => {
            let digest = if let Some(bot_id) = args.bot {
                preview_bot_digest(
                    &db,
                    &paths,
                    &bot_id,
                    args.date.as_deref(),
                    args.hours,
                    if args.all_high { Some(true) } else { None },
                )
                .await?
            } else {
                build_digest_only(
                    &db,
                    &paths,
                    args.date.as_deref(),
                    args.hours,
                    if args.all_high { Some(true) } else { None },
                    args.include_backfill,
                )
                .await?
            };
            if args.json {
                println!("{}", serde_json::to_string_pretty(&digest)?);
            } else {
                println!("{}", digest.markdown);
            }
        }
        Commands::Sources { action } => {
            let now_iso = format_beijing_sec(beijing_now());
            match action {
                SourcesAction::List { json } => {
                    let list = db.list_sources(false)?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else {
                        println!("{:<16} {:<24} {:<10} {:<6} {:<8} {}", "ID", "名称", "类型", "层级", "状态", "最近错误");
                        for s in list {
                            println!(
                                "{:<16} {:<24} {:<10} {:<6} {:<8} {}",
                                s.id,
                                s.name,
                                s.kind,
                                s.tier,
                                if s.enabled { "enabled" } else { "disabled" },
                                s.last_error.as_deref().unwrap_or("-")
                            );
                        }
                    }
                }
                SourcesAction::Enable { id } => {
                    if !db.set_source_enabled(&id, true, &now_iso)? {
                        bail!("未找到信源 ID: {id}");
                    }
                    println!("已启用信源: {id}");
                }
                SourcesAction::Disable { id } => {
                    if !db.set_source_enabled(&id, false, &now_iso)? {
                        bail!("未找到信源 ID: {id}");
                    }
                    println!("已停用信源: {id}");
                }
                SourcesAction::Add {
                    id,
                    name,
                    kind,
                    tier,
                    config,
                } => {
                    let cfg_val: Value = serde_json::from_str(&config)?;
                    db.upsert_source(
                        &SourceConfig {
                            id: id.clone(),
                            name,
                            kind,
                            tier,
                            enabled: true,
                            config: cfg_val,
                        },
                        &now_iso,
                    )?;
                    println!("已添加/更新信源: {id}");
                }
            }
        }
        Commands::Bots { action } => {
            let now_iso = format_beijing_sec(beijing_now());
            match action {
                BotsAction::List { json } => {
                    let list = db.list_bots()?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else {
                        println!("{:<22} {:<14} {:<22} {:<8} {:<10} {}", "ID", "类型", "名称", "状态", "最近状态", "摘要");
                        for b in list {
                            println!(
                                "{:<22} {:<14} {:<22} {:<8} {:<10} {}",
                                b.id,
                                b.bot_type,
                                b.name,
                                if b.enabled { "enabled" } else { "paused" },
                                b.last_status.as_deref().unwrap_or("-"),
                                b.description
                            );
                        }
                    }
                }
                BotsAction::Create {
                    id,
                    name,
                    description,
                    bot_type,
                    params,
                    sources,
                    hours,
                    all_high,
                    tools,
                } => {
                    let params_val = if let Some(raw_p) = params {
                        serde_json::from_str(&raw_p)?
                    } else if bot_type == "faro" || bot_type == "radar" || bot_type == "sentinel" {
                        let source_ids: Vec<String> = sources
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        serde_json::to_value(VulnScanParams {
                            source_ids,
                            lookback_hours: hours.max(1),
                            all_high,
                            ..VulnScanParams::default()
                        })?
                    } else {
                        serde_json::json!({})
                    };
                    let tool_ids: Vec<String> = tools
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let cfg = BotConfig {
                        params: params_val,
                        tool_ids,
                        ..BotConfig::default()
                    };
                    let bot = db.upsert_bot(&id, &name, &description, &bot_type, true, &cfg, &now_iso)?;
                    println!("已创建 Bot: {} [{}] ({})", bot.id, bot.bot_type, bot.name);
                }
                BotsAction::Run {
                    id,
                    hours,
                    all_high,
                    dry_run,
                    json,
                } => {
                    let opts = BotRunOptions {
                        lookback_hours: hours,
                        all_high: if all_high { Some(true) } else { None },
                        dry_run,
                        trigger_type: "cli".to_string(),
                        ..BotRunOptions::default()
                    };
                    let rec = run_bot(&db, &paths, &id, &opts).await?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&rec)?);
                    } else {
                        println!("{}", rec.output.markdown);
                    }
                    check_bot_run_status(&rec)?;
                }
                BotsAction::Delete { id } => {
                    if !db.delete_bot(&id, &now_iso)? {
                        bail!("未找到 Bot: {id}");
                    }
                    println!("已删除 Bot: {id}");
                }
            }
        }
        Commands::Schedules { action } => {
            let now_iso = format_beijing_sec(beijing_now());
            match action {
                SchedulesAction::List { json } => {
                    let list = list_schedules_with_next(&db)?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else {
                        println!("{:<18} {:<22} {:<7} {:<8} {:<22} {}", "ID", "名称", "时间", "状态", "下次触发", "目标 Bots");
                        for s in list {
                            println!(
                                "{:<18} {:<22} {:02}:{:02}   {:<8} {:<22} {}",
                                s.id,
                                s.name,
                                s.hour,
                                s.minute,
                                if s.enabled { "enabled" } else { "paused" },
                                s.next_run_at,
                                s.bot_ids.join(",")
                            );
                        }
                    }
                }
                SchedulesAction::Create {
                    id,
                    name,
                    time,
                    bots,
                    weekdays,
                } => {
                    let parts: Vec<&str> = time.split(':').collect();
                    if parts.len() != 2 {
                        bail!("--time 格式应为 HH:MM，例如 09:00");
                    }
                    let h: u32 = parts[0].parse()?;
                    let m: u32 = parts[1].parse()?;
                    let bot_ids: Vec<String> = bots
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let wds: Vec<u8> = weekdays
                        .split(',')
                        .filter_map(|s| s.trim().parse::<u8>().ok())
                        .filter(|&d| (1..=7).contains(&d))
                        .collect();
                    let sched = db.upsert_schedule(&id, &name, true, h, m, &wds, &bot_ids, &now_iso)?;
                    println!("已保存定时任务: {} ({:02}:{:02}) -> {:?}", sched.id, sched.hour, sched.minute, sched.bot_ids);
                }
                SchedulesAction::Run { id } => {
                    let controller = SchedulerController::new();
                    let runs = run_schedule_now(&db, &paths, &controller, &id, "cli", None).await?;
                    for r in runs {
                        println!("Bot {} -> status={} focus={} secondary={}", r.bot_id, r.status, r.focus_count, r.secondary_count);
                    }
                }
                SchedulesAction::Enable { id } => {
                    if !db.set_schedule_enabled(&id, true, &now_iso)? {
                        bail!("未找到定时任务: {id}");
                    }
                    println!("已启用定时任务: {id}");
                }
                SchedulesAction::Disable { id } => {
                    if !db.set_schedule_enabled(&id, false, &now_iso)? {
                        bail!("未找到定时任务: {id}");
                    }
                    println!("已暂停定时任务: {id}");
                }
                SchedulesAction::Delete { id } => {
                    if !db.delete_schedule(&id)? {
                        bail!("未找到定时任务: {id}");
                    }
                    println!("已删除定时任务: {id}");
                }
            }
        }
        Commands::Tools { action } => {
            let now_iso = format_beijing_sec(beijing_now());
            match action {
                ToolsAction::List { json } => {
                    let list = db.list_tools()?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else {
                        println!(
                            "{:<18} {:<22} {:<7} {:<6} {:<6} {}",
                            "ID", "名称", "类型", "启用", "授权", "命令"
                        );
                        for t in list {
                            println!(
                                "{:<18} {:<22} {:<7} {:<6} {:<6} {}",
                                t.id,
                                t.name,
                                t.kind,
                                if t.enabled { "是" } else { "否" },
                                if t.allow_exec { "是" } else { "否" },
                                t.command
                            );
                        }
                    }
                }
                ToolsAction::Add {
                    id,
                    name,
                    kind,
                    description,
                    command,
                    args,
                    working_dir,
                    env,
                    timeout,
                    allow_exec,
                    exclusive,
                } => {
                    let env_pairs: Vec<(String, String)> = env
                        .iter()
                        .filter_map(|kv| {
                            kv.split_once('=')
                                .map(|(k, v)| (k.trim().to_string(), v.to_string()))
                        })
                        .collect();
                    let tool = ToolRecord {
                        id: id.clone(),
                        name,
                        kind,
                        description,
                        enabled: true,
                        command,
                        args_template: args,
                        working_dir,
                        env: env_pairs,
                        timeout_seconds: timeout,
                        allow_exec,
                        exclusive,
                        ..ToolRecord::default()
                    };
                    faro_core::tools::validate_tool(&tool)?;
                    let saved = db.upsert_tool(&tool, &now_iso)?;
                    println!("已保存工具: {} [{}] ({})", saved.id, saved.kind, saved.name);
                    if !saved.allow_exec {
                        println!("提示: 该工具尚未开启执行许可（allow_exec），Bot 运行时会被拦截。");
                    }
                }
                ToolsAction::Remove { id } => {
                    if !db.delete_tool(&id)? {
                        bail!("未找到工具: {id}");
                    }
                    let touched = db.detach_tool_from_bots(&id, &now_iso)?;
                    println!("已删除工具: {id}（已从 {touched} 个 Bot 解除绑定）");
                }
                ToolsAction::Test { id, args } => {
                    let tool = db
                        .get_tool(&id)?
                        .ok_or_else(|| anyhow::anyhow!("未找到工具: {id}"))?;
                    let run_dir = paths.data_dir.join("runs").join("_tool_test");
                    let inv = faro_core::tools::invoke_tool(
                        &tool, &args, &run_dir, None, false, 20000,
                    )
                    .await;
                    println!("状态: {} · 退出码: {:?} · 耗时: {}ms", inv.status, inv.exit_code, inv.duration_ms);
                    if let Some(e) = &inv.error {
                        println!("错误: {e}");
                    }
                    if !inv.stdout.trim().is_empty() {
                        println!("--- stdout ---\n{}", inv.stdout.trim_end());
                    }
                    if !inv.stderr.trim().is_empty() {
                        println!("--- stderr ---\n{}", inv.stderr.trim_end());
                    }
                }
            }
        }
        Commands::Ingest { source, file } => {
            let (high_count, new_count) = ingest_external_file(&db, &paths, &source, &file)?;
            println!(
                "导入完成: source={source}, 高危处理={high_count}, 新增入库={new_count}"
            );
        }
        Commands::Config { action } => match action {
            ConfigAction::Show { json } => {
                let mut settings = db.get_settings()?;
                if !settings.llm_api_key.is_empty() {
                    settings.llm_api_key = "***REDACTED***".to_string();
                }
                if json {
                    println!("{}", serde_json::to_string_pretty(&settings)?);
                } else {
                    println!("{}", serde_json::to_string_pretty(&settings)?);
                }
            }
            ConfigAction::Set {
                schedule_enabled,
                schedule_time,
                lookback_hours,
                all_high,
                notify_enabled,
                notify_channels,
                webhook_feishu,
                webhook_dingtalk,
                webhook_wecom,
                webhook_generic,
                llm_enabled,
                llm_base_url,
                llm_api_key,
                llm_model,
                egress_proxy,
                allow_private_network,
            } => {
                let mut settings = db.get_settings()?;
                if let Some(v) = schedule_enabled {
                    settings.schedule_enabled = v;
                }
                if let Some(t) = schedule_time {
                    let parts: Vec<&str> = t.split(':').collect();
                    if parts.len() != 2 {
                        bail!("schedule-time 格式应为 HH:MM，例如 09:00");
                    }
                    let h: u32 = parts[0].parse()?;
                    let m: u32 = parts[1].parse()?;
                    if h > 23 || m > 59 {
                        bail!("时间范围无效: {t}");
                    }
                    settings.schedule_hour = h;
                    settings.schedule_minute = m;
                }
                if let Some(v) = lookback_hours {
                    settings.lookback_hours = v.max(1);
                }
                if let Some(v) = all_high {
                    settings.all_high = v;
                }
                if let Some(v) = notify_enabled {
                    settings.notify_enabled = v;
                }
                if let Some(v) = notify_channels {
                    settings.notify_channels = v
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                if let Some(v) = webhook_feishu {
                    settings.webhook_feishu = v;
                }
                if let Some(v) = webhook_dingtalk {
                    settings.webhook_dingtalk = v;
                }
                if let Some(v) = webhook_wecom {
                    settings.webhook_wecom = v;
                }
                if let Some(v) = webhook_generic {
                    settings.webhook_generic = v;
                }
                if let Some(v) = llm_enabled {
                    settings.llm_enabled = v;
                }
                if let Some(v) = llm_base_url {
                    settings.llm_base_url = v;
                }
                if let Some(v) = llm_api_key {
                    settings.llm_api_key = v;
                }
                if let Some(v) = llm_model {
                    settings.llm_model = v;
                }
                if let Some(v) = egress_proxy {
                    settings.egress_proxy_url = v;
                }
                if let Some(v) = allow_private_network {
                    settings.allow_private_network = v;
                }
                let now_iso = format_beijing_sec(beijing_now());
                db.save_settings(&settings, &now_iso)?;
                println!("配置已保存至 {}", paths.db_path.display());
            }
        },
        Commands::Status { json } => {
            let status = db.status_summary()?;
            let sched = current_scheduler_state(&db, false)?;
            if json {
                let out = serde_json::json!({
                    "status": status,
                    "scheduler": sched,
                });
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!("DB 路径: {}", status.db_path);
                println!(
                    "漏洞累计: {} | 高危累计: {} | LLM 凭据: {}",
                    status.vulnerabilities_total,
                    status.high_risk_total,
                    status.completed_llm_receipts
                );
                println!(
                    "内置定时: {} {:02}:{:02} (+08:00) | 上次执行日期: {} | 下次触发: {}",
                    if sched.enabled { "已启用" } else { "已暂停" },
                    sched.hour,
                    sched.minute,
                    sched.last_run_date.as_deref().unwrap_or("无"),
                    sched.next_run_at
                );
            }
        }
    }

    Ok(())
}
