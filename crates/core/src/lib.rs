pub mod adapters;
pub mod agent_cli;
pub mod bot_builder;
pub mod bots;
pub mod chain;
mod child_process;
pub mod config;
pub mod db;
pub mod execution;
pub mod http;
pub mod memory;
pub mod models;
pub mod notifiers;
pub mod pipeline;
pub mod portability;
pub mod power;
pub mod privacy;
pub mod recurrence;
pub mod runtime;
pub mod scheduler;
pub mod tools;
pub mod updater;

pub use chain::{
    approve_and_run_chain_handoff, evaluate_metric_expr, reject_chain_approval,
    should_trigger_downstream, should_trigger_downstream_for, trigger_downstream_chains,
    validate_chain_trigger, validate_metric_expr, ChainCallback, ChainEvent, MAX_CHAIN_DEPTH,
};
pub use config::{AppSettings, RuntimePaths};
pub use db::{
    prune_companion_dirs, run_storage_maintenance, BotUsageRow, CliUsageRow, Database,
    MaintenanceReport, MetricSeries, MetricSeriesSample, StorageStats, UsageStats,
};
pub use memory::{
    build_agent_instruction, build_agent_memory_instruction, parse_agent_memory_output,
    ChainTriggerContext, ParsedAgentMemory,
};
pub use models::*;
pub use pipeline::{
    ensure_initialized, run_bot, BotRunOptions, ProgressCallback, RunProgressEvent,
};
pub use portability::{
    export_bots, export_bots_local, import_bots, import_bots_scoped, preview_import_bots,
    BotExportBundle, ExportOutcome, ExportedBot, ExportedSchedule, ImportOutcome, ImportPreview,
    PreviewBotItem, PreviewScheduleItem, EXPORT_SCHEMA_V1,
};
pub use power::{is_on_ac_power, PowerManager};
pub use scheduler::{
    current_scheduler_state, is_schedule_due, is_schedule_record_due,
    is_schedule_record_due_with_catchup, list_schedules_with_next, next_schedule_run_for,
    next_scheduled_run, run_schedule_now, run_schedule_now_with_callbacks, run_scheduler_loop,
    run_scheduler_loop_with_callbacks, CancelToken, ScheduleTickEvent, SchedulerController,
};
