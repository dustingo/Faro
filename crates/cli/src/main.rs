use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use faro_core::config::{format_local_sec, local_now, RuntimePaths};
use faro_core::db::Database;
use faro_core::models::BotConfig;
use faro_core::pipeline::{ensure_initialized, run_bot, BotRunOptions};
use faro_core::portability::{export_bots, import_bots, BotExportBundle};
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
    /// 管理功能 Bot（创建、查看、手动运行、导出导入、删除）
    Bots {
        #[command(subcommand)]
        action: BotsAction,
    },
    /// 查看历史运行记录与详细输出
    Runs {
        #[command(subcommand)]
        action: RunsAction,
    },
    /// 管理多目标定时/计划任务（绑定 1..N 个 Bot）
    Schedules {
        #[command(subcommand)]
        action: SchedulesAction,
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
    },
    Run {
        id: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    Delete {
        id: String,
    },
    /// 导出 Bot 配置为可迁移 JSON（自动脱敏明文密钥，保留 ${VAR} 与 op:// 引用）
    Export {
        /// 指定要导出的 Bot ID（留空导出全部）
        ids: Vec<String>,
        /// 同时包含关联的上下游联动链
        #[arg(long)]
        with_chain: bool,
        /// 同时包含关联的定时计划
        #[arg(long)]
        with_schedules: bool,
        /// 输出文件路径（留空输出到 stdout）
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// 从 JSON 文件导入 Bot 配置
    Import {
        /// 导入文件路径
        file: PathBuf,
        /// 若 Bot ID 已存在则覆盖（默认自动重命名并保持链内引用）
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
enum RunsAction {
    /// 列出近期运行记录
    List {
        /// 仅查看指定 Bot
        #[arg(long)]
        bot: Option<String>,
        /// 按状态筛选：ok | partial | failed
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// 查看单条运行记录详情（含 stdout/stderr、Markdown 报告、投递结果）
    Show {
        /// 运行记录 ID
        id: i64,
        /// 可选校验所属 Bot ID
        #[arg(long)]
        bot: Option<String>,
        #[arg(long)]
        json: bool,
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
        notify_enabled: Option<bool>,
        /// 逗号分隔渠道或投递目标 ID，如 file,feishu,slack
        #[arg(long)]
        notify_channels: Option<String>,
        #[arg(long)]
        egress_proxy: Option<String>,
        #[arg(long)]
        allow_private_network: Option<bool>,
        /// 历史数据保留天数（默认 30，0=不限制）
        #[arg(long)]
        retention_days: Option<u32>,
        /// 每个 Bot 自动保留历史条数（0=不限制）
        #[arg(long)]
        max_runs: Option<usize>,
        /// 数据库体积软上限（MB，默认 256，0=不限制）
        #[arg(long)]
        max_db_mb: Option<u32>,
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

fn print_run_detail(run: &faro_core::BotRunRecord) {
    println!(
        "Run #{} · bot={} · status={} · trigger={}",
        run.id, run.bot_id, run.status, run.trigger_type
    );
    println!(
        "时间: {} → {} · 重点={} · 次要={}",
        run.started_at, run.finished_at, run.focus_count, run.secondary_count
    );
    if let Some(pid) = run.parent_run_id {
        println!(
            "联动来源: parent_bot={} parent_run=#{} root_run=#{} depth={}",
            run.parent_bot_id.as_deref().unwrap_or("-"),
            pid,
            run.root_run_id.unwrap_or(pid),
            run.chain_depth
        );
    }
    if let Some(err) = run.error.as_deref().filter(|s| !s.trim().is_empty()) {
        println!("错误: {}", faro_core::privacy::text(err));
    }
    if let Some(obs_list) = run
        .output
        .payload
        .get("observations")
        .and_then(|v| v.as_array())
    {
        for obs in obs_list {
            let Some(p) = obs.get("payload") else {
                continue;
            };
            if let Some(text) = p
                .get("text")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                println!("\n--- AI 输出 ---\n{}", faro_core::privacy::text(text));
            }
            if let Some(stdout) = p
                .get("stdout")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                println!("\n--- stdout ---\n{}", faro_core::privacy::text(stdout));
            }
            if let Some(stderr) = p
                .get("stderr")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                println!("\n--- stderr ---\n{}", faro_core::privacy::text(stderr));
            }
        }
    } else if !run.output.markdown.trim().is_empty() {
        println!(
            "\n--- 报告 ---\n{}",
            faro_core::privacy::text(&run.output.markdown)
        );
    }
    if !run.deliveries.is_empty() {
        println!("\n--- 投递结果 ---");
        for d in &run.deliveries {
            println!(
                "  - {}: [{}] {}",
                d.channel_id,
                d.status,
                faro_core::privacy::text(&d.detail)
            );
        }
    }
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
                    "  - [{}] {} {} ({}) -> bots=[{}] | 下次: {}",
                    if s.enabled { "ON" } else { "OFF" },
                    s.name,
                    if s.recurrence.is_empty() {
                        format!("{:02}:{:02}", s.hour, s.minute)
                    } else {
                        s.recurrence.clone()
                    },
                    faro_core::config::local_tz_label(),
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
            if let Some(ref d) = args.date {
                faro_core::config::validate_date_str(d)?;
            }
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
                } => {
                    faro_core::config::validate_safe_path_segment("Bot ID", &id)?;
                    let params_val = if let Some(raw_p) = params {
                        serde_json::from_str(&raw_p)?
                    } else {
                        serde_json::json!({})
                    };
                    let cfg = BotConfig {
                        params: params_val,
                        ..BotConfig::default()
                    };
                    let bot =
                        db.upsert_bot(&id, &name, &description, &bot_type, true, &cfg, &now_iso)?;
                    println!("已创建 Bot: {} [{}] ({})", bot.id, bot.bot_type, bot.name);
                }
                BotsAction::Run { id, dry_run, json } => {
                    let opts = BotRunOptions {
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
                BotsAction::Export {
                    ids,
                    with_chain,
                    with_schedules,
                    output,
                } => {
                    let outcome = export_bots(&db, &ids, with_chain, with_schedules)?;
                    let json = serde_json::to_string_pretty(&outcome.bundle)?;
                    if let Some(path) = output {
                        if let Some(parent) = path.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent)?;
                            }
                        }
                        std::fs::write(&path, format!("{json}\n"))?;
                        faro_core::privacy::enforce_private_file(&path);
                        println!(
                            "已导出 {} 个 Bot（{} 条定时计划）至 {}",
                            outcome.bundle.bots.len(),
                            outcome.bundle.schedules.len(),
                            path.display()
                        );
                        if !outcome.sanitized_env_keys.is_empty() {
                            eprintln!(
                                "提示：已将 {} 项明文敏感环境变量替换为 ${{KEY}} 占位符。",
                                outcome.sanitized_env_keys.len()
                            );
                        }
                    } else {
                        println!("{json}");
                    }
                }
                BotsAction::Import {
                    file,
                    overwrite,
                    json,
                } => {
                    let raw = std::fs::read_to_string(&file)?;
                    let bundle: BotExportBundle = serde_json::from_str(&raw)?;
                    let outcome = import_bots(&db, &bundle, overwrite)?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&outcome)?);
                    } else {
                        println!(
                            "已导入 {} 个 Bot：{}",
                            outcome.imported_bot_ids.len(),
                            outcome.imported_bot_ids.join(", ")
                        );
                        if !outcome.imported_schedule_ids.is_empty() {
                            println!(
                                "已导入 {} 条定时计划：{}",
                                outcome.imported_schedule_ids.len(),
                                outcome.imported_schedule_ids.join(", ")
                            );
                        }
                        for (old_id, new_id) in &outcome.id_remaps {
                            println!("  - ID 冲突重命名：{old_id} -> {new_id}");
                        }
                        for w in &outcome.warnings {
                            eprintln!("警告：{w}");
                        }
                    }
                }
            }
        }
        Commands::Runs { action } => match action {
            RunsAction::List {
                bot,
                status,
                limit,
                json,
            } => {
                let runs = db.list_runs_filtered(bot.as_deref(), status.as_deref(), limit)?;
                if json {
                    println!("{}", faro_core::privacy::display_json(&runs)?);
                } else {
                    println!(
                        "{:<8} {:<22} {:<9} {:<10} {:<20} 摘要",
                        "ID", "Bot", "状态", "触发", "完成时间"
                    );
                    for r in runs {
                        let summary = r
                            .error
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&r.output.summary);
                        let clipped: String = summary.chars().take(60).collect();
                        println!(
                            "{:<8} {:<22} {:<9} {:<10} {:<20} {}",
                            r.id,
                            r.bot_id,
                            r.status,
                            r.trigger_type,
                            r.finished_at.get(0..19).unwrap_or(&r.finished_at),
                            faro_core::privacy::text(&clipped)
                        );
                    }
                }
            }
            RunsAction::Show { id, bot, json } => {
                let run = match bot.as_deref() {
                    Some(bid) => db.get_bot_run(bid, id)?,
                    None => db.get_run_by_id(id)?,
                };
                let Some(run) = run else {
                    bail!("未找到运行记录 #{id}");
                };
                if json {
                    println!("{}", faro_core::privacy::display_json(&run)?);
                } else {
                    print_run_detail(&run);
                }
            }
        },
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
                    faro_core::config::validate_safe_path_segment("定时任务 ID", &id)?;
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
                    let mut wds: Vec<u8> = Vec::new();
                    for raw in weekdays.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        let d: u8 = raw
                            .parse()
                            .map_err(|_| anyhow::anyhow!("--weekdays 包含无效星期值 '{raw}'（应为 1..7）"))?;
                        if !(1..=7).contains(&d) {
                            bail!("--weekdays 数值 '{d}' 超出 1..7 范围");
                        }
                        if !wds.contains(&d) {
                            wds.push(d);
                        }
                    }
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
        Commands::Config { action } => match action {
            ConfigAction::Show { json: _ } => {
                let settings = db.get_settings()?;
                println!("{}", faro_core::privacy::display_json(&settings)?);
            }
            ConfigAction::Set {
                schedule_enabled,
                schedule_time,
                notify_enabled,
                notify_channels,
                egress_proxy,
                allow_private_network,
                retention_days,
                max_runs,
                max_db_mb,
            } => {
                let mut settings = db.get_raw_settings()?;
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
                if let Some(v) = egress_proxy {
                    settings.egress_proxy_url = v;
                }
                if let Some(v) = allow_private_network {
                    settings.allow_private_network = v;
                }
                if let Some(v) = retention_days {
                    settings.retention_days = v;
                }
                if let Some(v) = max_runs {
                    settings.max_runs_per_bot = v;
                }
                if let Some(v) = max_db_mb {
                    settings.max_db_size_mb = v;
                }
                let now_iso = format_local_sec(local_now());
                db.save_settings(&settings, &now_iso)?;
                let _ = faro_core::run_storage_maintenance(&db, &paths, &settings, false);
                println!("配置已保存至 {}", paths.db_path.display());
            }
        },
        Commands::Status { json } => {
            let status = db.status_summary()?;
            let sched = current_scheduler_state(&db, false)?;
            let storage = db.storage_stats()?;
            if json {
                let out = serde_json::json!({
                    "status": status,
                    "scheduler": sched,
                    "storage": storage,
                });
                println!("{}", faro_core::privacy::display_json(&out)?);
            } else {
                println!("DB 路径: {}", status.db_path);
                println!(
                    "Bots 总数: {} | 运行记录: {} | DB 体积: {:.2} MB",
                    status.bots_total,
                    status.runs_total,
                    storage.db_bytes as f64 / (1024.0 * 1024.0)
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

        let runs_list =
            Cli::try_parse_from(["faro", "runs", "list", "--bot", "hello", "--status", "failed"])
                .unwrap();
        assert!(matches!(
            runs_list.command,
            Commands::Runs {
                action: RunsAction::List { .. }
            }
        ));

        let runs_show = Cli::try_parse_from(["faro", "runs", "show", "42", "--json"]).unwrap();
        assert!(matches!(
            runs_show.command,
            Commands::Runs {
                action: RunsAction::Show {
                    id: 42,
                    json: true,
                    ..
                }
            }
        ));

        let export = Cli::try_parse_from([
            "faro",
            "bots",
            "export",
            "hello",
            "--with-chain",
            "-o",
            "bundle.json",
        ])
        .unwrap();
        assert!(matches!(
            export.command,
            Commands::Bots {
                action: BotsAction::Export {
                    with_chain: true,
                    ..
                }
            }
        ));

        let status = Cli::try_parse_from(["faro", "status", "--json"]).unwrap();
        assert!(matches!(status.command, Commands::Status { json: true }));

        assert!(Cli::try_parse_from(["faro", "tools", "list"]).is_err());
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
