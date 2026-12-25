use std::path::PathBuf;

use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand};
use faro_core::config::{format_local_sec, local_now, validate_safe_path_segment, RuntimePaths};
use faro_core::db::Database;
use faro_core::models::BotConfig;
use faro_core::pipeline::{ensure_initialized, run_bot, BotRunOptions};
use faro_core::portability::{export_bots, import_bots, BotExportBundle};
use faro_core::privacy;
use faro_core::scheduler::{
    current_scheduler_state, list_schedules_with_next, run_schedule_now, run_scheduler_loop,
    SchedulerController,
};

#[derive(Parser, Debug)]
#[command(name = "faro", version, about = "Faro · 管理本机 AI 和脚本 Bot，运行任务并查看结果")]
struct Cli {
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    Daemon { #[arg(long)] run_now: bool },
    Run(RunArgs),
    Bots { #[command(subcommand)] action: BotsAction },
    Runs { #[command(subcommand)] action: RunsAction },
    Schedules { #[command(subcommand)] action: SchedulesAction },
    Config { #[command(subcommand)] action: ConfigAction },
    Status { #[arg(long)] json: bool },
}

#[derive(Args, Debug)]
struct RunArgs {
    #[arg(long)] bot: String,
    #[arg(long)] date: Option<String>,
    #[arg(long)] dry_run: bool,
    #[arg(long)] json: bool,
}

#[derive(Subcommand, Debug)]
enum BotsAction {
    List { #[arg(long)] json: bool },
    Create {
        #[arg(long)] id: String,
        #[arg(long)] name: String,
        #[arg(long, default_value = "")] description: String,
        #[arg(long, default_value = "agent_task")] bot_type: String,
        #[arg(long)] params: Option<String>,
    },
    Run { id: String, #[arg(long)] dry_run: bool, #[arg(long)] json: bool },
    Delete { id: String },
    Export {
        ids: Vec<String>,
        #[arg(long)] with_chain: bool,
        #[arg(long)] with_schedules: bool,
        #[arg(short, long)] output: Option<PathBuf>,
    },
    Import { file: PathBuf, #[arg(long)] overwrite: bool, #[arg(long)] json: bool },
}

#[derive(Subcommand, Debug)]
enum RunsAction {
    List {
        #[arg(long)] bot: Option<String>,
        #[arg(long)] status: Option<String>,
        #[arg(long, default_value_t = 20)] limit: usize,
        #[arg(long)] json: bool,
    },
    Show { id: i64, #[arg(long)] bot: Option<String>, #[arg(long)] json: bool },
}

#[derive(Subcommand, Debug)]
enum SchedulesAction {
    List { #[arg(long)] json: bool },
    Create {
        #[arg(long)] id: String,
        #[arg(long)] name: String,
        #[arg(long, default_value = "09:00")] time: String,
        #[arg(long)] bots: String,
        #[arg(long, default_value = "1,2,3,4,5,6,7")] weekdays: String,
        #[arg(long, default_value = "")] recurrence: String,
    },
    Run { id: String },
    Enable { id: String },
    Disable { id: String },
    Delete { id: String },
}

#[derive(Subcommand, Debug)]
enum ConfigAction {
    Show { #[arg(long)] json: bool },
    Set {
        #[arg(long)] schedule_enabled: Option<bool>,
        #[arg(long)] schedule_time: Option<String>,
        #[arg(long)] notify_enabled: Option<bool>,
        #[arg(long)] notify_channels: Option<String>,
        #[arg(long)] egress_proxy: Option<String>,
        #[arg(long)] allow_private_network: Option<bool>,
        #[arg(long)] retention_days: Option<u32>,
        #[arg(long)] max_runs: Option<usize>,
        #[arg(long)] max_db_mb: Option<u32>,
    },
}

fn check_bot_run_status(run: &faro_core::BotRunRecord) -> Result<()> {
    if run.status == "failed" {
        bail!("Bot '{}' 执行失败：{}", run.bot_id, run.error.as_deref().unwrap_or("请查看运行记录"));
    }
    Ok(())
}

fn parse_hhmm(raw: &str, flag: &str) -> Result<(u32, u32)> {
    let Some((hs, ms)) = raw.split_once(':') else { bail!("{flag} 格式应为 HH:MM，例如 09:00") };
    if ms.contains(':') { bail!("{flag} 格式应为 HH:MM，例如 09:00") }
    let (h, m): (u32, u32) = (hs.parse()?, ms.parse()?);
    if h > 23 || m > 59 { bail!("{flag} 需要在 00:00 到 23:59 之间") }
    Ok((h, m))
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

fn print_json<T: serde::Serialize>(val: &T) -> Result<()> {
    println!("{}", privacy::display_json(val)?);
    Ok(())
}

fn schedule_when(s: &faro_core::ScheduleRecord) -> String {
    if s.recurrence.is_empty() { format!("{:02}:{:02}", s.hour, s.minute) }
    else if s.recurrence.starts_with("monthly:") { format!("{} {:02}:{:02}", s.recurrence, s.hour, s.minute) }
    else { s.recurrence.clone() }
}

fn print_run_detail(run: &faro_core::BotRunRecord) {
    println!("Run #{} · bot={} · status={} · trigger={}", run.id, run.bot_id, run.status, run.trigger_type);
    println!("时间: {} → {} · 重点={} · 次要={}", run.started_at, run.finished_at, run.focus_count, run.secondary_count);
    if let Some(pid) = run.parent_run_id {
        println!(
            "联动来源: parent_bot={} parent_run=#{} root_run=#{} depth={}",
            run.parent_bot_id.as_deref().unwrap_or("-"), pid, run.root_run_id.unwrap_or(pid), run.chain_depth
        );
    }
    if let Some(err) = run.error.as_deref().filter(|s| !s.trim().is_empty()) {
        println!("错误: {}", privacy::text(err));
    }
    if let Some(obs_list) = run.output.payload.get("observations").and_then(|v| v.as_array()) {
        for p in obs_list.iter().filter_map(|o| o.get("payload")) {
            for (key, label) in [("text", "AI 输出"), ("stdout", "stdout"), ("stderr", "stderr")] {
                if let Some(v) = p.get(key).and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                    println!("\n--- {label} ---\n{}", privacy::text(v));
                }
            }
        }
    } else if !run.output.markdown.trim().is_empty() {
        println!("\n--- 报告 ---\n{}", privacy::text(&run.output.markdown));
    }
    if !run.deliveries.is_empty() {
        println!("\n--- 投递结果 ---");
        for d in &run.deliveries {
            println!("  - {}: [{}] {}", d.channel_id, d.status, privacy::text(&d.detail));
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = RuntimePaths::discover(cli.data_dir, None);
    let db = Database::open(&paths.db_path)?;
    ensure_initialized(&db, &paths)?;
    if let Err(e) = faro_core::agent_cli::remove_legacy_explore_files(&paths.data_dir) {
        eprintln!("Faro 无法清理旧探索文件：{e}");
    }
    if let Err(e) = faro_core::agent_cli::cleanup_orphaned_pi_sessions(&db, &paths.data_dir, faro_core::agent_cli::ORPHAN_PI_SESSION_MIN_AGE) {
        eprintln!("Faro 无法清理过期 pi 会话文件：{e}");
    }
    let now_iso = format_local_sec(local_now());

    match cli.command {
        Commands::Daemon { run_now } => {
            let schedules = list_schedules_with_next(&db)?;
            let state = current_scheduler_state(&db, false)?;
            println!(
                "[faro daemon] 数据目录: {} | 定时规则: {} 条 (已启用 {} 条) | 最近触发: {}",
                paths.data_dir.display(), schedules.len(), schedules.iter().filter(|s| s.enabled).count(), state.next_run_at
            );
            for s in &schedules {
                println!(
                    "  - [{}] {} {} ({}) -> bots=[{}] | 下次: {}",
                    if s.enabled { "ON" } else { "OFF" }, s.name, schedule_when(s),
                    faro_core::config::local_tz_label(), s.bot_ids.join(", "), s.next_run_at
                );
            }
            let controller = SchedulerController::new();
            if run_now {
                println!("[faro daemon] 正在立即运行所有已启用定时任务...");
                for s in schedules.iter().filter(|s| s.enabled) {
                    let runs = run_schedule_now(&db, &paths, &controller, &s.id, "cli", None).await?;
                    println!("[faro daemon] 任务 {} 完成: {} 个 Bot", s.id, runs.len());
                }
            }
            tokio::select! {
                _ = run_scheduler_loop(paths.clone(), controller, |tick| {
                    let ts = format_local_sec(local_now());
                    if let Some(e) = tick.error { eprintln!("[{ts}] {} schedule={}: {e}", tick.event, tick.schedule_id); }
                    else {
                        if let Some(status) = tick.status { println!("[{ts}] schedule={} status={status}", tick.schedule_id); }
                        for r in &tick.runs {
                            println!("[{ts}] {} schedule={} bot={} status={} focus={} secondary={}", tick.event, tick.schedule_id, r.bot_id, r.status, r.focus_count, r.secondary_count);
                        }
                    }
                }) => {}
                _ = tokio::signal::ctrl_c() => println!("\n[faro daemon] 收到退出信号，安全退出。"),
            }
        }
        Commands::Run(args) => {
            if let Some(ref d) = args.date { faro_core::config::validate_date_str(d)?; }
            let opts = BotRunOptions { date: args.date, dry_run: args.dry_run, deliver: true, trigger_type: "cli".into(), ..Default::default() };
            let rec = run_bot(&db, &paths, &args.bot, &opts).await?;
            if args.json { print_json(&rec)?; }
            else {
                println!("{}\n---\nBot `{}` 投递结果:", rec.output.markdown, rec.bot_id);
                for d in &rec.deliveries { println!("  - {}: [{}] {}", d.channel_id, d.status, d.detail); }
            }
            check_bot_run_status(&rec)?;
        }
        Commands::Bots { action } => match action {
            BotsAction::List { json } => {
                let list = db.list_bots()?;
                if json { print_json(&list)?; }
                else {
                    println!("{:<22} {:<14} {:<22} {:<8} {:<10} 摘要", "ID", "类型", "名称", "状态", "最近状态");
                    for b in list {
                        println!("{:<22} {:<14} {:<22} {:<8} {:<10} {}", b.id, b.bot_type, b.name, if b.enabled { "enabled" } else { "paused" }, b.last_status.as_deref().unwrap_or("-"), b.description);
                    }
                }
            }
            BotsAction::Create { id, name, description, bot_type, params } => {
                validate_safe_path_segment("Bot ID", &id)?;
                let params = params.map(|p| serde_json::from_str(&p)).transpose()?.unwrap_or_else(|| serde_json::json!({}));
                let bot = db.upsert_bot(&id, &name, &description, &bot_type, true, &BotConfig { params, ..Default::default() }, &now_iso)?;
                println!("已创建 Bot: {} [{}] ({})", bot.id, bot.bot_type, bot.name);
            }
            BotsAction::Run { id, dry_run, json } => {
                let rec = run_bot(&db, &paths, &id, &BotRunOptions { dry_run, trigger_type: "cli".into(), ..Default::default() }).await?;
                if json { print_json(&rec)?; } else { println!("{}", rec.output.markdown); }
                check_bot_run_status(&rec)?;
            }
            BotsAction::Delete { id } => {
                if !db.delete_bot(&id, &now_iso)? { bail!("未找到 Bot: {id}"); }
                println!("已删除 Bot: {id}");
            }
            BotsAction::Export { ids, with_chain, with_schedules, output } => {
                let outcome = export_bots(&db, &ids, with_chain, with_schedules)?;
                let json = serde_json::to_string_pretty(&outcome.bundle)?;
                if let Some(path) = output {
                    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) { std::fs::create_dir_all(parent)?; }
                    std::fs::write(&path, format!("{json}\n"))?;
                    privacy::enforce_private_file(&path);
                    println!("已导出 {} 个 Bot（{} 条定时计划）至 {}", outcome.bundle.bots.len(), outcome.bundle.schedules.len(), path.display());
                    if !outcome.sanitized_env_keys.is_empty() {
                        eprintln!("提示：已将 {} 项明文敏感环境变量替换为 ${{KEY}} 占位符。", outcome.sanitized_env_keys.len());
                    }
                } else { println!("{json}"); }
            }
            BotsAction::Import { file, overwrite, json } => {
                let bundle: BotExportBundle = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
                let outcome = import_bots(&db, &bundle, overwrite)?;
                if json { println!("{}", serde_json::to_string_pretty(&outcome)?); }
                else {
                    println!("已导入 {} 个 Bot：{}", outcome.imported_bot_ids.len(), outcome.imported_bot_ids.join(", "));
                    if !outcome.imported_schedule_ids.is_empty() {
                        println!("已导入 {} 条定时计划：{}", outcome.imported_schedule_ids.len(), outcome.imported_schedule_ids.join(", "));
                    }
                    for (o, n) in &outcome.id_remaps { println!("  - ID 冲突重命名：{o} -> {n}"); }
                    for w in &outcome.warnings { eprintln!("警告：{w}"); }
                }
            }
        },
        Commands::Runs { action } => match action {
            RunsAction::List { bot, status, limit, json } => {
                let runs = db.list_runs_filtered(bot.as_deref(), status.as_deref(), limit)?;
                if json { print_json(&runs)?; }
                else {
                    println!("{:<8} {:<22} {:<9} {:<10} {:<20} 摘要", "ID", "Bot", "状态", "触发", "完成时间");
                    for r in runs {
                        let summary = r.error.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&r.output.summary);
                        let clipped: String = summary.chars().take(60).collect();
                        println!("{:<8} {:<22} {:<9} {:<10} {:<20} {}", r.id, r.bot_id, r.status, r.trigger_type, r.finished_at.get(0..19).unwrap_or(&r.finished_at), privacy::text(&clipped));
                    }
                }
            }
            RunsAction::Show { id, bot, json } => {
                let run = match bot.as_deref() { Some(b) => db.get_bot_run(b, id)?, None => db.get_run_by_id(id)? }
                    .ok_or_else(|| anyhow::anyhow!("未找到运行记录 #{id}"))?;
                if json { print_json(&run)?; } else { print_run_detail(&run); }
            }
        },
        Commands::Schedules { action } => match action {
            SchedulesAction::List { json } => {
                let list = list_schedules_with_next(&db)?;
                if json { print_json(&list)?; }
                else {
                    println!("{:<18} {:<22} {:<7} {:<8} {:<22} 目标 Bots", "ID", "名称", "时间", "状态", "下次触发");
                    for s in list {
                        println!("{:<18} {:<22} {:<18} {:<8} {:<22} {}", s.id, s.name, schedule_when(&s), if s.enabled { "enabled" } else { "paused" }, s.next_run_at, s.bot_ids.join(","));
                    }
                }
            }
            SchedulesAction::Create { id, name, time, bots, weekdays, recurrence } => {
                validate_safe_path_segment("定时任务 ID", &id)?;
                let (h, m) = parse_hhmm(&time, "--time")?;
                let mut wds = Vec::new();
                for raw in split_csv(&weekdays) {
                    let d: u8 = raw.parse().map_err(|_| anyhow::anyhow!("--weekdays 包含无效星期值 '{raw}'（应为 1..7）"))?;
                    if !(1..=7).contains(&d) { bail!("--weekdays 数值 '{d}' 超出 1..7 范围"); }
                    if !wds.contains(&d) { wds.push(d); }
                }
                let sched = db.upsert_recurring_schedule(&id, &name, true, h, m, &wds, &split_csv(&bots), &now_iso, &recurrence)?;
                println!("已保存定时任务 {} {} -> {:?}", sched.id, if recurrence.is_empty() { time } else { recurrence }, sched.bot_ids);
            }
            SchedulesAction::Run { id } => {
                for r in run_schedule_now(&db, &paths, &SchedulerController::new(), &id, "cli", None).await? {
                    println!("Bot {} -> status={} focus={} secondary={}", r.bot_id, r.status, r.focus_count, r.secondary_count);
                }
            }
            SchedulesAction::Enable { id } => {
                if !db.set_schedule_enabled(&id, true, &now_iso)? { bail!("未找到定时任务: {id}"); }
                println!("已启用定时任务: {id}");
            }
            SchedulesAction::Disable { id } => {
                if !db.set_schedule_enabled(&id, false, &now_iso)? { bail!("未找到定时任务: {id}"); }
                println!("已暂停定时任务: {id}");
            }
            SchedulesAction::Delete { id } => {
                if !db.delete_schedule(&id)? { bail!("未找到定时任务: {id}"); }
                println!("已删除定时任务: {id}");
            }
        },
        Commands::Config { action } => match action {
            ConfigAction::Show { json: _ } => print_json(&db.get_settings()?)?,
            ConfigAction::Set {
                schedule_enabled, schedule_time, notify_enabled, notify_channels,
                egress_proxy, allow_private_network, retention_days, max_runs, max_db_mb,
            } => {
                // INV-CLI-01: load raw un-expanded settings so `${ENV}` references are never overwritten.
                let mut s = db.get_raw_settings()?;
                if let Some(v) = schedule_enabled { s.schedule_enabled = v; }
                if let Some(t) = schedule_time { let (h, m) = parse_hhmm(&t, "schedule-time")?; s.schedule_hour = h; s.schedule_minute = m; }
                if let Some(v) = notify_enabled { s.notify_enabled = v; }
                if let Some(v) = notify_channels { s.notify_channels = split_csv(&v); }
                if let Some(v) = egress_proxy { s.egress_proxy_url = v; }
                if let Some(v) = allow_private_network { s.allow_private_network = v; }
                if let Some(v) = retention_days { s.retention_days = v; }
                if let Some(v) = max_runs { s.max_runs_per_bot = v; }
                if let Some(v) = max_db_mb { s.max_db_size_mb = v; }
                db.save_settings(&s, &now_iso)?;
                let _ = faro_core::run_storage_maintenance(&db, &paths, &s, false);
                println!("配置已保存至 {}", paths.db_path.display());
            }
        },
        Commands::Status { json } => {
            let (status, sched, storage) = (db.status_summary()?, current_scheduler_state(&db, false)?, db.storage_stats()?);
            if json { print_json(&serde_json::json!({ "status": status, "scheduler": sched, "storage": storage }))?; }
            else {
                println!("DB 路径: {}\nBots 总数: {} | 运行记录: {} | DB 体积: {:.2} MB", status.db_path, status.bots_total, status.runs_total, storage.db_bytes as f64 / (1024.0 * 1024.0));
                println!(
                    "内置定时: {} {:02}:{:02} ({}) | 上次执行日期: {} | 下次触发: {}",
                    if sched.enabled { "已启用" } else { "已暂停" }, sched.hour, sched.minute,
                    faro_core::config::local_tz_label(), sched.last_run_date.as_deref().unwrap_or("无"), sched.next_run_at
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
            "faro", "--data-dir", "/tmp/faro-test", "bots", "create", "--id", "hello", "--name", "Hello",
            "--bot-type", "cli_task", "--params", r#"{"script_command":"/usr/bin/printf","script_args":["hi"]}"#,
        ]).unwrap();
        assert_eq!(parsed.data_dir.as_deref(), Some(std::path::Path::new("/tmp/faro-test")));
        assert!(matches!(parsed.command, Commands::Bots { action: BotsAction::Create { .. } }));
        assert!(matches!(Cli::try_parse_from(["faro", "runs", "list", "--bot", "hello", "--status", "failed"]).unwrap().command, Commands::Runs { action: RunsAction::List { .. } }));
        assert!(matches!(Cli::try_parse_from(["faro", "runs", "show", "42", "--json"]).unwrap().command, Commands::Runs { action: RunsAction::Show { id: 42, json: true, .. } }));
        assert!(matches!(Cli::try_parse_from(["faro", "bots", "export", "hello", "--with-chain", "-o", "bundle.json"]).unwrap().command, Commands::Bots { action: BotsAction::Export { with_chain: true, .. } }));
        assert!(matches!(Cli::try_parse_from(["faro", "status", "--json"]).unwrap().command, Commands::Status { json: true }));
        assert!(Cli::try_parse_from(["faro", "tools", "list"]).is_err());
        assert!(Cli::try_parse_from(["faro", "nonexistent"]).is_err());
    }

    #[test]
    fn check_bot_run_status_rejects_failed_runs() {
        let mut run = faro_core::BotRunRecord {
            id: 1, bot_id: "demo".into(), schedule_id: None, trigger_type: "cli".into(),
            started_at: String::new(), finished_at: String::new(), status: "ok".into(),
            digest_date: String::new(), window_start: String::new(), window_end: String::new(),
            focus_count: 0, secondary_count: 0, all_sources_failed: false,
            output: faro_core::BotRunOutput { kind: "observation".into(), title: String::new(), summary: String::new(), item_count: 0, markdown: String::new(), payload: serde_json::json!({}) },
            deliveries: Vec::new(), error: None, parent_run_id: None, parent_bot_id: None, root_run_id: None, chain_depth: 0,
        };
        assert!(check_bot_run_status(&run).is_ok());
        run.status = "failed".into();
        run.error = Some("exit code 1".into());
        assert!(check_bot_run_status(&run).unwrap_err().to_string().contains("exit code 1"));
    }
}
