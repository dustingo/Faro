pub mod adapters;
pub mod agent_cli;
pub mod bots;
pub mod chain;
pub mod collectors;
pub mod config;
pub mod db;
pub mod digest;
pub mod escalation;
pub mod http;
pub mod memory;
pub mod models;
pub mod normalize;
pub mod notifiers;
pub mod pipeline;
pub mod power;
mod child_process;
pub mod runtime;
pub mod scheduler;
pub mod summarizer;
pub mod tools;

pub use chain::{
    should_trigger_downstream, trigger_downstream_chains, validate_chain_trigger, ChainCallback,
    ChainEvent, MAX_CHAIN_DEPTH,
};
pub use config::{AppSettings, RuntimePaths};
pub use db::Database;
pub use memory::{
    build_agent_memory_instruction, parse_agent_memory_output, ChainTriggerContext,
    ParsedAgentMemory,
};
pub use models::*;
pub use pipeline::{
    build_digest_only, ensure_initialized, ingest_external_file, preview_bot_digest, run_bot,
    run_pipeline, BotRunOptions, PipelineRunResult, ProgressCallback, RunOptions, RunProgressEvent,
};
pub use power::{is_on_ac_power, PowerManager};
pub use scheduler::{
    check_and_run_due, current_scheduler_state, is_schedule_due, is_schedule_record_due,
    is_schedule_record_due_with_catchup, list_schedules_with_next, next_schedule_run_for,
    next_scheduled_run, run_schedule_now, run_schedule_now_with_callbacks, run_scheduler_loop,
    run_scheduler_loop_with_callbacks, CancelToken, ScheduleTickEvent, SchedulerController,
};
