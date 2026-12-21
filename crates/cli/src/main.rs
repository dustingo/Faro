use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use faro_core::config::{format_local_sec, local_now, RuntimePaths};
use faro_core::db::Database;
use faro_core::models::{BotConfig, ToolRecord};
use faro_core::pipeline::{ensure_initialized, run_bot, BotRunOptions};
use faro_core::scheduler::{
    current_scheduler_state, list_schedules_with_next, run_schedule_now, run_scheduler_loop,
    SchedulerController,
};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "faro",
    version,
    about = "Faro · 管理本机 AI 和脚本 Bot，运行任务并查看结果"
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
    /// 立即运行指定 Bot
    Run(RunArgs),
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
    /// 查看或更新配置（定时时间、通知渠道、代理等）
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// 查看数据库与定时任务状态
    Status {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args, Debug)]
struct RunArgs {
    #[arg(long)]
    bot: String,
    #[arg(long)]
    date: Option<String>,
    #[arg(long)]
    dry_run: bool,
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
        /// agent_task | cli_task | custom
        #[arg(long, default_value = "agent_task")]
        bot_type: String,
        /// 类型专属 JSON 参数 (可选)
        #[arg(long)]
        params: Option<String>,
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
    Delete {
        id: String,
    },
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
        /// interval:15、monthly:1、once:2027-01-01T09:00 或 "cron:0 9 * * 1-5"
        #[arg(long, default_value = "")]
        recurrence: String,
    },
    Run {
        id: String,
    },
    Enable {
        id: String,
    },
    Disable {
        id: String,
    },
    Delete {
        id: String,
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
#[allow(clippy::large_enum_variant)]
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
        bail!(
            "Bot '{}' 执行失败：{}",
            run.bot_id,
            run.error.as_deref().unwrap_or("请查看运行记录")
        );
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
    if let Err(error) = faro_core::agent_cli::cleanup_orphaned_pi_sessions(
        &db,
        &paths.data_dir,
        faro_core::agent_cli::ORPHAN_PI_SESSION_MIN_AGE,
    ) {
        eprintln!("Faro 无法清理过期 pi 会话文件：{error}");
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
                    "  - [{}] {} {} (+08:00) -> bots=[{}] | 下次: {}",
                    if s.enabled { "ON" } else { "OFF" },
                    s.name,
                    if s.recurrence.is_empty() {
                        format!("{:02}:{:02}", s.hour, s.minute)
                    } else {
                        s.recurrence.clone()
                    },
                    s.bot_ids.join(", "),
                    s.next_run_at
                );
            }

            let controller = SchedulerController::new();
            if run_now {
                println!("[faro daemon] 正在立即运行所有已启用定时任务...");
                for s in schedules.iter().filter(|s| s.enabled) {
                    let runs =
                        run_schedule_now(&db, &paths, &controller, &s.id, "cli", None).await?;
                    println!("[faro daemon] 任务 {} 完成: {} 个 Bot", s.id, runs.len());
                }
            }

            let paths_cl = paths.clone();
            tokio::select! {
                _ = run_scheduler_loop(paths_cl, controller, |tick| {
                    let ts = format_local_sec(local_now());
                    if let Some(e) = tick.error {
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
            let opts = BotRunOptions {
                date: args.date,
                dry_run: args.dry_run,
                deliver: true,
                schedule_id: None,
                trigger_type: "cli".to_string(),
                ..BotRunOptions::default()
            };
            let run_rec = run_bot(&db, &paths, &args.bot, &opts).await?;
            if args.json {
                println!("{}", faro_core::privacy::display_json(&run_rec)?);
            } else {
                println!("{}", run_rec.output.markdown);
                println!("---");
                println!("Bot `{}` 投递结果:", run_rec.bot_id);
                for d in &run_rec.deliveries {
                    println!("  - {}: [{}] {}", d.channel_id, d.status, d.detail);
                }
            }
            check_bot_run_status(&run_rec)?;
        }
        Commands::Bots { action } => {
            let now_iso = format_local_sec(local_now());
            match action {
                BotsAction::List { json } => {
                    let list = db.list_bots()?;
                    if json {
                        println!("{}", faro_core::privacy::display_json(&list)?);
                    } else {
                        println!(
                            "{:<22} {:<14} {:<22} {:<8} {:<10} 摘要",
                            "ID", "类型", "名称", "状态", "最近状态"
                        );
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
                    tools,
                } => {
                    let params_val = if let Some(raw_p) = params {
                        serde_json::from_str(&raw_p)?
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
                    let bot =
                        db.upsert_bot(&id, &name, &description, &bot_type, true, &cfg, &now_iso)?;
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
                        println!("{}", faro_core::privacy::display_json(&rec)?);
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
            let now_iso = format_local_sec(local_now());
            match action {
                SchedulesAction::List { json } => {
                    let list = list_schedules_with_next(&db)?;
                    if json {
                        println!("{}", faro_core::privacy::display_json(&list)?);
                    } else {
                        println!(
                            "{:<18} {:<22} {:<7} {:<8} {:<22} 目标 Bots",
                            "ID", "名称", "时间", "状态", "下次触发"
                        );
                        for s in list {
                            println!(
                                "{:<18} {:<22} {:<18} {:<8} {:<22} {}",
                                s.id,
                                s.name,
                                if s.recurrence.is_empty() {
                                    format!("{:02}:{:02}", s.hour, s.minute)
                                } else if s.recurrence.starts_with("monthly:") {
                                    format!("{} {:02}:{:02}", s.recurrence, s.hour, s.minute)
                                } else {
                                    s.recurrence.clone()
                                },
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
                    recurrence,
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
                    if h > 23 || m > 59 {
                        bail!("--time 需要在 00:00 到 23:59 之间");
                    }
                    let sched = db.upsert_recurring_schedule(
                        &id,
                        &name,
                        true,
                        h,
                        m,
                        &wds,
                        &bot_ids,
                        &now_iso,
                        &recurrence,
                    )?;
                    println!(
                        "已保存定时任务 {} {} -> {:?}",
                        sched.id,
                        if recurrence.is_empty() {
                            time
                        } else {
                            recurrence
                        },
                        sched.bot_ids
                    );
                }
                SchedulesAction::Run { id } => {
                    let controller = SchedulerController::new();
                    let runs = run_schedule_now(&db, &paths, &controller, &id, "cli", None).await?;
                    for r in runs {
                        println!(
                            "Bot {} -> status={} focus={} secondary={}",
                            r.bot_id, r.status, r.focus_count, r.secondary_count
                        );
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
            let now_iso = format_local_sec(local_now());
            match action {
                ToolsAction::List { json } => {
                    let list = db.list_tools()?;
                    if json {
                        println!("{}", faro_core::privacy::display_json(&list)?);
                    } else {
                        println!(
                            "{:<18} {:<22} {:<7} {:<6} {:<6} 命令",
                            "ID", "名称", "类型", "启用", "授权"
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
                        println!(
                            "提示: 该工具尚未开启执行许可（allow_exec），Bot 运行时会被拦截。"
                        );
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
                    let inv =
                        faro_core::tools::invoke_tool(&tool, &args, &run_dir, None, false, 20000)
                            .await;
                    println!(
                        "状态: {} · 退出码: {:?} · 耗时: {}ms",
                        inv.status, inv.exit_code, inv.duration_ms
                    );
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
        Commands::Config { action } => match action {
            ConfigAction::Show { json: _ } => {
                let mut settings = db.get_settings()?;
                if !settings.llm_api_key.is_empty() {
                    settings.llm_api_key = "***REDACTED***".to_string();
                }
                println!("{}", faro_core::privacy::display_json(&settings)?);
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
                let now_iso = format_local_sec(local_now());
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
                println!("{}", faro_core::privacy::display_json(&out)?);
            } else {
                println!("DB 路径: {}", status.db_path);
                println!(
                    "Bots 总数: {} | 运行记录: {}",
                    status.bots_total, status.runs_total
                );
                println!(
                    "内置定时: {} {:02}:{:02} ({}) | 上次执行日期: {} | 下次触发: {}",
                    if sched.enabled {
                        "已启用"
                    } else {
                        "已暂停"
                    },
                    sched.hour,
                    sched.minute,
                    faro_core::config::local_tz_label(),
                    sched.last_run_date.as_deref().unwrap_or("无"),
                    sched.next_run_at
                );
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_core_subcommands() {
        let parsed = Cli::try_parse_from([
            "faro",
            "--data-dir",
            "/tmp/faro-test",
            "bots",
            "create",
            "--id",
            "hello",
            "--name",
            "Hello",
            "--bot-type",
            "cli_task",
            "--params",
            r#"{"script_command":"/usr/bin/printf","script_args":["hi"]}"#,
        ])
        .unwrap();
        assert_eq!(
            parsed.data_dir.as_deref(),
            Some(std::path::Path::new("/tmp/faro-test"))
        );
        assert!(matches!(
            parsed.command,
            Commands::Bots {
                action: BotsAction::Create { .. }
            }
        ));

        let status = Cli::try_parse_from(["faro", "status", "--json"]).unwrap();
        assert!(matches!(status.command, Commands::Status { json: true }));

        assert!(Cli::try_parse_from(["faro", "nonexistent"]).is_err());
    }

    #[test]
    fn check_bot_run_status_rejects_failed_runs() {
        let mut run = faro_core::BotRunRecord {
            id: 1,
            bot_id: "demo".into(),
            schedule_id: None,
            trigger_type: "cli".into(),
            started_at: String::new(),
            finished_at: String::new(),
            status: "ok".into(),
            digest_date: String::new(),
            window_start: String::new(),
            window_end: String::new(),
            focus_count: 0,
            secondary_count: 0,
            all_sources_failed: false,
            output: faro_core::BotRunOutput {
                kind: "observation".into(),
                title: String::new(),
                summary: String::new(),
                item_count: 0,
                markdown: String::new(),
                payload: serde_json::json!({}),
            },
            deliveries: Vec::new(),
            error: None,
            parent_run_id: None,
            parent_bot_id: None,
            root_run_id: None,
            chain_depth: 0,
        };
        assert!(check_bot_run_status(&run).is_ok());

        run.status = "failed".into();
        run.error = Some("exit code 1".into());
        let err = check_bot_run_status(&run).unwrap_err();
        assert!(err.to_string().contains("exit code 1"));
    }
}
