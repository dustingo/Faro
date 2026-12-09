pub mod adapters;
pub mod bots;
pub mod collectors;
pub mod config;
pub mod db;
pub mod digest;
pub mod escalation;
pub mod http;
pub mod models;
pub mod normalize;
pub mod notifiers;
pub mod pipeline;
pub mod runtime;
pub mod scheduler;
pub mod summarizer;
pub mod tools;

pub use config::{AppSettings, RuntimePaths};
pub use db::Database;
pub use models::*;
pub use pipeline::{
    build_digest_only, ensure_initialized, ingest_external_file, preview_bot_digest, run_bot,
    run_pipeline, BotRunOptions, PipelineRunResult, RunOptions,
};
pub use scheduler::{
    check_and_run_due, current_scheduler_state, is_schedule_due, is_schedule_record_due,
    list_schedules_with_next, next_schedule_run_for, next_scheduled_run, run_schedule_now,
    run_scheduler_loop, ScheduleTickEvent, SchedulerController,
};
