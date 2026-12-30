use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{format_local_sec, local_now, local_today_str, validate_date_str, validate_safe_path_segment, AppSettings, RuntimePaths};
use crate::models::{
    BotConfig, BotMemoryRecord, BotRecord, BotRunOutput, BotRunRecord, BotSpec, DeliveryResult,
    DeliveryRow, Finding, Observation, Provenance, RawObservation, ScheduleRecord, Severity,
    StatusSummary,
};
use crate::privacy::{decode, encode};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS deliveries (id INTEGER PRIMARY KEY AUTOINCREMENT, digest_date TEXT NOT NULL, channel_id TEXT NOT NULL, status TEXT NOT NULL, content_hash TEXT NOT NULL, payload_preview TEXT NOT NULL DEFAULT '', error TEXT, sent_at TEXT NOT NULL, UNIQUE (digest_date, channel_id));
CREATE TABLE IF NOT EXISTS bots (id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', bot_type TEXT NOT NULL DEFAULT 'agent_task', enabled INTEGER NOT NULL DEFAULT 1, config_json TEXT NOT NULL DEFAULT '{}', spec_json TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_run_at TEXT, last_status TEXT, last_focus_count INTEGER NOT NULL DEFAULT 0, last_secondary_count INTEGER NOT NULL DEFAULT 0, last_error TEXT);
CREATE TABLE IF NOT EXISTS observations (id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id TEXT NOT NULL, source_id TEXT NOT NULL, adapter TEXT NOT NULL DEFAULT '', subject TEXT NOT NULL, kind TEXT NOT NULL DEFAULT '', observed_at TEXT NOT NULL, fingerprint TEXT NOT NULL DEFAULT '', payload_json TEXT NOT NULL DEFAULT '{}');
CREATE INDEX IF NOT EXISTS obs_bot_time ON observations(bot_id, observed_at DESC);
CREATE INDEX IF NOT EXISTS obs_subject ON observations(bot_id, subject, observed_at DESC);
CREATE INDEX IF NOT EXISTS obs_expiry ON observations(observed_at);
CREATE TABLE IF NOT EXISTS findings (id TEXT PRIMARY KEY, bot_id TEXT NOT NULL, kind TEXT NOT NULL DEFAULT '', subject TEXT NOT NULL, severity TEXT NOT NULL, title TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '', url TEXT, attributes_json TEXT NOT NULL DEFAULT '{}', confidence REAL NOT NULL DEFAULT 1.0, provenance TEXT NOT NULL DEFAULT 'rule', state TEXT NOT NULL DEFAULT 'new', fingerprint TEXT NOT NULL DEFAULT '', first_seen_at TEXT NOT NULL, last_seen_at TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS findings_bot_time ON findings(bot_id, last_seen_at DESC);
CREATE INDEX IF NOT EXISTS findings_sev ON findings(state, severity);
CREATE INDEX IF NOT EXISTS findings_fp ON findings(fingerprint);
CREATE TABLE IF NOT EXISTS source_health (bot_id TEXT NOT NULL, source_id TEXT NOT NULL, consecutive_fails INTEGER NOT NULL DEFAULT 0, next_attempt_at TEXT, last_error TEXT, updated_at TEXT NOT NULL, PRIMARY KEY (bot_id, source_id));
CREATE TABLE IF NOT EXISTS finding_deliveries (finding_id TEXT NOT NULL, channel TEXT NOT NULL, fingerprint TEXT NOT NULL, sent_at TEXT NOT NULL, PRIMARY KEY (finding_id, channel, fingerprint));
CREATE TABLE IF NOT EXISTS bot_runs (id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, schedule_id TEXT, trigger_type TEXT NOT NULL, started_at TEXT NOT NULL, finished_at TEXT NOT NULL, status TEXT NOT NULL, digest_date TEXT NOT NULL, window_start TEXT NOT NULL, window_end TEXT NOT NULL, focus_count INTEGER NOT NULL DEFAULT 0, secondary_count INTEGER NOT NULL DEFAULT 0, all_sources_failed INTEGER NOT NULL DEFAULT 0, digest_json TEXT NOT NULL, slim_json TEXT NOT NULL DEFAULT '', digest_search TEXT NOT NULL DEFAULT '', deliveries_json TEXT NOT NULL DEFAULT '[]', error TEXT);
CREATE INDEX IF NOT EXISTS bot_runs_bot_idx ON bot_runs(bot_id, id DESC);
CREATE TABLE IF NOT EXISTS schedules (id TEXT PRIMARY KEY, name TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, hour INTEGER NOT NULL DEFAULT 9, minute INTEGER NOT NULL DEFAULT 0, weekdays_json TEXT NOT NULL DEFAULT '[1,2,3,4,5,6,7]', bot_ids_json TEXT NOT NULL DEFAULT '[]', last_run_date TEXT, last_run_at TEXT, last_status TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS scheduled_bot_attempts (schedule_id TEXT NOT NULL REFERENCES schedules(id) ON DELETE CASCADE, run_date TEXT NOT NULL, bot_id TEXT NOT NULL, status TEXT NOT NULL, PRIMARY KEY (schedule_id, run_date, bot_id));
CREATE TABLE IF NOT EXISTS bot_memory (bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE, summary_md TEXT NOT NULL DEFAULT '', incidents_json TEXT NOT NULL DEFAULT '{}', last_delta TEXT NOT NULL DEFAULT '', last_run_id INTEGER, updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bot_run_daily_stats (bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, day TEXT NOT NULL, ok_count INTEGER NOT NULL DEFAULT 0, partial_count INTEGER NOT NULL DEFAULT 0, failed_count INTEGER NOT NULL DEFAULT 0, other_count INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (bot_id, day));
CREATE INDEX IF NOT EXISTS bot_run_daily_stats_day_idx ON bot_run_daily_stats(day);
CREATE TABLE IF NOT EXISTS bot_runs_cjk_idx (token TEXT NOT NULL, run_id INTEGER NOT NULL REFERENCES bot_runs(id) ON DELETE CASCADE, PRIMARY KEY (token, run_id)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS pending_chain_approvals (id INTEGER PRIMARY KEY AUTOINCREMENT, root_run_id INTEGER NOT NULL, parent_run_id INTEGER NOT NULL, parent_bot_id TEXT NOT NULL, parent_bot_name TEXT NOT NULL, child_bot_id TEXT NOT NULL, child_bot_name TEXT NOT NULL, depth INTEGER NOT NULL DEFAULT 1, reason TEXT NOT NULL DEFAULT '', context_json TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'pending', created_at TEXT NOT NULL, decided_at TEXT);
CREATE INDEX IF NOT EXISTS pending_chain_approvals_status_idx ON pending_chain_approvals(status, id DESC);
"#;

const COLUMN_MIGRATIONS: &[(&str, &str, &str)] = &[
    ("bots", "spec_json", "TEXT"),
    ("bot_runs", "is_read", "INTEGER NOT NULL DEFAULT 0"),
    ("schedules", "recurrence", "TEXT NOT NULL DEFAULT ''"),
    ("bot_runs", "starred", "INTEGER NOT NULL DEFAULT 0"),
    ("bot_runs", "excerpt", "TEXT NOT NULL DEFAULT ''"),
    ("bot_runs", "parent_run_id", "INTEGER"),
    ("bot_runs", "parent_bot_id", "TEXT"),
    ("bot_runs", "root_run_id", "INTEGER"),
    ("bot_runs", "chain_depth", "INTEGER NOT NULL DEFAULT 0"),
    ("bot_runs", "slim_json", "TEXT NOT NULL DEFAULT ''"),
    ("bot_runs", "digest_search", "TEXT NOT NULL DEFAULT ''"),
    ("bot_runs", "pi_session_path", "TEXT"),
    ("schedules", "active_start", "TEXT"),
    ("schedules", "active_end", "TEXT"),
    ("schedules", "missed_policy", "TEXT NOT NULL DEFAULT ''"),
    ("schedules", "ends_at", "TEXT"),
    ("schedules", "consecutive_failures", "INTEGER NOT NULL DEFAULT 0"),
    ("schedules", "failure_kind", "TEXT NOT NULL DEFAULT ''"),
    ("schedules", "backoff_until", "TEXT"),
    ("schedules", "auto_paused_reason", "TEXT"),
    ("schedules", "failure_streak_since", "TEXT"),
];

const POST_MIGRATION_INDEXES_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS bot_runs_index_cov ON bot_runs(id DESC, bot_id, status, trigger_type, finished_at, is_read, starred, focus_count, excerpt);
CREATE INDEX IF NOT EXISTS bot_runs_bot_pulse_cov ON bot_runs(bot_id, id DESC, status, finished_at, focus_count);
CREATE INDEX IF NOT EXISTS bot_runs_unread_idx ON bot_runs(bot_id, id DESC) WHERE is_read = 0;
CREATE INDEX IF NOT EXISTS bot_runs_pi_session_idx ON bot_runs(pi_session_path) WHERE pi_session_path IS NOT NULL;
CREATE INDEX IF NOT EXISTS bot_runs_starred_finished_idx ON bot_runs(starred, finished_at);
CREATE INDEX IF NOT EXISTS finding_deliveries_lookup_idx ON finding_deliveries(finding_id, channel, sent_at DESC);
CREATE INDEX IF NOT EXISTS deliveries_sent_idx ON deliveries(sent_at);
CREATE INDEX IF NOT EXISTS findings_last_seen_idx ON findings(last_seen_at);
"#;

const FTS_TRIGGERS_SQL: &str = r#"
CREATE TRIGGER IF NOT EXISTS bot_runs_ai AFTER INSERT ON bot_runs BEGIN
  INSERT INTO bot_runs_fts(rowid, excerpt, error, finished_at, digest_search) VALUES (new.id, new.excerpt, new.error, new.finished_at, new.digest_search);
END;
CREATE TRIGGER IF NOT EXISTS bot_runs_ad AFTER DELETE ON bot_runs BEGIN
  INSERT INTO bot_runs_fts(bot_runs_fts, rowid, excerpt, error, finished_at, digest_search) VALUES ('delete', old.id, old.excerpt, old.error, old.finished_at, old.digest_search);
END;
CREATE TRIGGER IF NOT EXISTS bot_runs_au AFTER UPDATE OF excerpt, error, finished_at, digest_search ON bot_runs BEGIN
  INSERT INTO bot_runs_fts(bot_runs_fts, rowid, excerpt, error, finished_at, digest_search) VALUES ('delete', old.id, old.excerpt, old.error, old.finished_at, old.digest_search);
  INSERT INTO bot_runs_fts(rowid, excerpt, error, finished_at, digest_search) VALUES (new.id, new.excerpt, new.error, new.finished_at, new.digest_search);
END;
"#;

const STATS_TRIGGER_SQL: &str = r#"
CREATE TRIGGER IF NOT EXISTS bot_runs_stats_ai AFTER INSERT ON bot_runs
WHEN EXISTS (SELECT 1 FROM bots WHERE id = new.bot_id)
  AND length(CASE WHEN length(new.finished_at) >= 10 THEN substr(new.finished_at, 1, 10) ELSE new.digest_date END) = 10
BEGIN
  INSERT INTO bot_run_daily_stats (bot_id, day, ok_count, partial_count, failed_count, other_count)
  VALUES (
    new.bot_id,
    CASE WHEN length(new.finished_at) >= 10 THEN substr(new.finished_at, 1, 10) ELSE new.digest_date END,
    CASE WHEN new.status = 'ok' THEN 1 ELSE 0 END,
    CASE WHEN new.status = 'partial' THEN 1 ELSE 0 END,
    CASE WHEN new.status = 'failed' THEN 1 ELSE 0 END,
    CASE WHEN new.status NOT IN ('ok', 'partial', 'failed') THEN 1 ELSE 0 END
  )
  ON CONFLICT(bot_id, day) DO UPDATE SET
    ok_count = ok_count + excluded.ok_count, partial_count = partial_count + excluded.partial_count,
    failed_count = failed_count + excluded.failed_count, other_count = other_count + excluded.other_count;
END;
"#;

pub const RUN_INDEX_LIMIT: i64 = 1000;
pub const OVERVIEW_TREND_DAYS: usize = 14;
pub const OVERVIEW_BOT_PULSE_RUNS: usize = 12;
pub const MAX_DIGEST_SEARCH_BYTES: usize = 64 * 1024;
const FALLBACK_OBSERVATION_RETENTION_DAYS: u32 = 30;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DbFileIdentity { path: PathBuf, #[cfg(unix)] dev: u64, #[cfg(unix)] ino: u64 }

static CONNECTION_CACHE: OnceLock<Mutex<HashMap<DbFileIdentity, Arc<Mutex<Connection>>>>> = OnceLock::new();
static DB_OPEN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn db_file_identity(path: &Path) -> Option<DbFileIdentity> {
    let canonical = std::fs::canonicalize(path).ok()?;
    #[cfg(unix)]
    { use std::os::unix::fs::MetadataExt; let m = std::fs::metadata(&canonical).ok()?; Some(DbFileIdentity { path: canonical, dev: m.dev(), ino: m.ino() }) }
    #[cfg(not(unix))]
    { Some(DbFileIdentity { path: canonical }) } // INV-DB-05: stable path identity on Windows
}

fn extract_cjk_short_tokens(excerpt: &str, error: Option<&str>) -> Vec<String> {
    let mut set = HashSet::new();
    for src in [Some(excerpt), error].into_iter().flatten() {
        let chars: Vec<char> = src.chars().take(512).collect();
        for i in 0..chars.len() {
            let c1 = chars[i];
            if !c1.is_ascii() && !c1.is_whitespace() {
                set.insert(c1.to_lowercase().to_string());
                if let Some(&c2) = chars.get(i + 1).filter(|c| !c.is_ascii() && !c.is_whitespace()) {
                    let mut bi = String::with_capacity(8);
                    bi.extend(c1.to_lowercase()); bi.extend(c2.to_lowercase());
                    set.insert(bi);
                }
            }
        }
    }
    set.into_iter().collect()
}

fn sidecar_path(base: &Path, suffix: &str) -> PathBuf {
    let mut s = base.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageStats { pub db_bytes: u64, pub freelist_bytes: u64, pub runs_total: usize, pub observations_total: usize, pub findings_total: usize }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MaintenanceReport {
    pub pruned_runs: usize, pub pruned_observations: usize, pub pruned_findings: usize,
    pub pruned_deliveries: usize, pub pruned_files: usize, pub before: StorageStats, pub after: StorageStats,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StatusCounts { pub ok: usize, pub partial: usize, pub failed: usize, pub other: usize }

impl StatusCounts {
    pub fn total(&self) -> usize { self.ok + self.partial + self.failed + self.other }
    pub fn add_status(&mut self, status: &str, count: usize) {
        match status { "ok" => self.ok += count, "partial" => self.partial += count, "failed" => self.failed += count, _ => self.other += count }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotOverviewStats {
    pub total_runs: usize, pub ok_runs: usize, #[serde(default)] pub partial_runs: usize,
    #[serde(default)] pub failed_runs: usize, pub recent_statuses: Vec<String>,
    pub latest_id: Option<i64>, pub latest_finished_at: Option<String>,
    pub latest_status: Option<String>, pub latest_focus_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct OverviewStats {
    pub today: String, pub totals: StatusCounts, pub unread: usize,
    pub daily: Vec<(String, StatusCounts)>, pub by_bot: HashMap<String, BotOverviewStats>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotUsageRow {
    pub bot_id: String, pub bot_name: String, pub runtime_label: String,
    pub run_count: usize, pub ok_count: usize, pub fail_count: usize,
    pub total_duration_ms: u64, pub avg_duration_ms: u64, pub max_duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CliUsageRow {
    pub runtime_label: String, pub bot_count: usize,
    pub run_count: usize, pub ok_count: usize, pub fail_count: usize,
    pub total_duration_ms: u64, pub avg_duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsageStats {
    pub window_days: usize, pub total_runs: usize, pub total_duration_ms: u64,
    pub by_bot: Vec<BotUsageRow>, pub by_cli: Vec<CliUsageRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricSeriesSample { pub observed_at: String, pub value: f64 }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricSeries {
    pub bot_id: String, pub metric_key: String,
    pub latest: Option<f64>, pub prev: Option<f64>, pub updated_at: Option<String>,
    pub points: Vec<MetricSeriesSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunIndexRecord {
    pub id: i64, pub bot_id: String, pub status: String, pub trigger_type: String,
    pub finished_at: String, #[serde(rename = "read")] pub read: bool,
    pub starred: bool, pub summary: String, pub focus_count: i64,
}

fn query_all<T>(conn: &Connection, sql: &str, p: impl rusqlite::Params, f: impl FnMut(&Row<'_>) -> rusqlite::Result<T>) -> Result<Vec<T>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(p, f)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn query_opt<T>(conn: &Connection, sql: &str, p: impl rusqlite::Params, f: impl FnOnce(&Row<'_>) -> rusqlite::Result<T>) -> Result<Option<T>> {
    Ok(conn.prepare_cached(sql)?.query_row(p, f).optional()?)
}

fn migration_done(tx: &Connection, key: &str) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)", params![key], |r| r.get(0))?)
}

fn mark_migration_done(tx: &Connection, key: &str) -> Result<()> {
    tx.execute("INSERT OR REPLACE INTO settings (key, value_json, updated_at) VALUES (?1, 'true', datetime('now'))", params![key])?;
    Ok(())
}

#[derive(Clone)]
pub struct Database { db_path: PathBuf, conn: Arc<Mutex<Connection>> }

impl Database {
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(ident) = db_file_identity(&path) {
            if let Ok(g) = CONNECTION_CACHE.get_or_init(Default::default).lock() {
                if let Some(c) = g.get(&ident) { return Ok(Self { db_path: path, conn: Arc::clone(c) }); }
            }
        }
        // Serialize cold opens across startup threads (e.g. scheduler + bootstrap) so WAL/DDL never contend on a fresh DB.
        let _open_guard = DB_OPEN_LOCK.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ident) = db_file_identity(&path) {
            if let Ok(g) = CONNECTION_CACHE.get_or_init(Default::default).lock() {
                if let Some(c) = g.get(&ident) { return Ok(Self { db_path: path, conn: Arc::clone(c) }); }
            }
        }
        if let Some(parent) = path.parent() {
            let existed = parent.exists();
            std::fs::create_dir_all(parent).with_context(|| format!("failed to create db dir {}", parent.display()))?;
            if !existed { crate::privacy::enforce_private_file(parent); }
        }
        let conn = Connection::open(&path).with_context(|| format!("failed to open sqlite db {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=OFF; PRAGMA synchronous=NORMAL; PRAGMA mmap_size=0; PRAGMA cache_size=-4000;")?;
        let db = Self { db_path: path, conn: Arc::new(Mutex::new(conn)) };
        db.init_schema()?;
        crate::privacy::enforce_private_file(&db.db_path);
        for suf in ["-wal", "-shm"] {
            let sp = sidecar_path(&db.db_path, suf);
            if sp.exists() { crate::privacy::enforce_private_file(&sp); }
        }
        if let Some(ident) = db_file_identity(&db.db_path) {
            if let Ok(mut g) = CONNECTION_CACHE.get_or_init(Default::default).lock() {
                g.retain(|k, _| k.path != ident.path || k == &ident);
                if g.len() > 8 { g.retain(|k, _| db_file_identity(&k.path).as_ref() == Some(k)); }
                g.insert(ident, Arc::clone(&db.conn));
            }
        }
        Ok(db)
    }

    pub fn path(&self) -> &Path { &self.db_path }
    fn connect(&self) -> Result<MutexGuard<'_, Connection>> { self.conn.lock().map_err(|_| anyhow::anyhow!("sqlite connection lock poisoned")) }

    /// Execute `f` inside an atomic SQLite IMMEDIATE transaction (used by `portability.rs` `INV-PORT-01`).
    pub fn with_transaction<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.connect()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub(crate) fn try_run_lock(&self, kind: &str, id: &str) -> Result<Option<std::fs::File>> {
        let lock_dir = sidecar_path(&self.db_path.canonicalize()?, ".locks");
        std::fs::create_dir_all(&lock_dir)?;
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(lock_dir.join(format!("{kind}-{}", crate::bots::sha256_hex(id))))?;
        match fs2::FileExt::try_lock_exclusive(&file) {
            Ok(()) => Ok(Some(file)),
            Err(e) if e.raw_os_error() == fs2::lock_contended_error().raw_os_error() => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn maintenance_checkpoint(&self) -> Result<()> {
        self.connect()?.execute_batch("PRAGMA incremental_vacuum(200); PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;")?;
        Ok(())
    }

    pub fn storage_stats(&self) -> Result<StorageStats> {
        let mut db_bytes = std::fs::metadata(&self.db_path).map_or(0, |m| m.len());
        for suf in ["-wal", "-shm"] { db_bytes += std::fs::metadata(sidecar_path(&self.db_path, suf)).map_or(0, |m| m.len()); }
        let conn = self.connect()?;
        let q = |sql: &str| -> Result<u64> { Ok(conn.query_row(sql, [], |r| r.get::<_, i64>(0))?.max(0) as u64) };
        let (page_size, freelist_count) = (q("PRAGMA page_size;")?, q("PRAGMA freelist_count;")?);
        Ok(StorageStats {
            db_bytes, freelist_bytes: page_size.saturating_mul(freelist_count),
            runs_total: q("SELECT COUNT(*) FROM bot_runs")? as usize,
            observations_total: q("SELECT COUNT(*) FROM observations")? as usize,
            findings_total: q("SELECT COUNT(*) FROM findings")? as usize,
        })
    }

    pub fn compact_storage(&self) -> Result<StorageStats> {
        self.connect()?.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;")?;
        self.storage_stats()
    }

    fn init_schema(&self) -> Result<()> {
        let mut conn = self.connect()?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA_SQL)?;
        let (mut added_slim, mut added_search, mut added_pi) = (false, false, false);
        for &(table, col, decl) in COLUMN_MIGRATIONS {
            let has: i64 = tx.query_row("SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2", params![table, col], |r| r.get(0))?;
            if has == 0 {
                tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {decl};"))?;
                if col == "excerpt" {
                    tx.execute("UPDATE bot_runs SET excerpt=substr(coalesce(error,json_extract(digest_json,'$.summary'),''),1,180) WHERE json_valid(digest_json)", [])?;
                }
                if table == "bot_runs" { added_slim |= col == "slim_json"; added_search |= col == "digest_search"; added_pi |= col == "pi_session_path"; }
            }
        }
        // INV-DB-07: covering/partial indexes created strictly AFTER additive columns exist.
        tx.execute_batch(POST_MIGRATION_INDEXES_SQL)?;
        if added_slim || added_search {
            for (id, dj) in query_all(&tx, "SELECT id, digest_json FROM bot_runs", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                tx.execute("UPDATE bot_runs SET slim_json = ?1, digest_search = ?2 WHERE id = ?3", params![slim_digest_json(&dj), digest_search_text(&dj), id])?;
            }
        }
        if added_pi {
            for (id, dj) in query_all(&tx, "SELECT id, digest_json FROM bot_runs WHERE instr(digest_json, 'pi-session-') > 0", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let paths = crate::agent_cli::extract_pi_session_paths_from_digest_json(&dj);
                if !paths.is_empty() { tx.execute("UPDATE bot_runs SET pi_session_path = ?1 WHERE id = ?2", params![paths.join("\n"), id])?; }
            }
        }
        let mut rebuild_fts = added_search;
        let fts_sql: Option<String> = query_opt(&tx, "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'bot_runs_fts'", [], |r| r.get(0))?;
        if fts_sql.is_none_or(|sql| !sql.to_ascii_lowercase().contains("content='bot_runs'")) {
            tx.execute_batch("DROP TRIGGER IF EXISTS bot_runs_ai; DROP TRIGGER IF EXISTS bot_runs_ad; DROP TRIGGER IF EXISTS bot_runs_au; DROP TABLE IF EXISTS bot_runs_fts; CREATE VIRTUAL TABLE bot_runs_fts USING fts5(excerpt, error, finished_at, digest_search, content='bot_runs', content_rowid='id', tokenize='trigram');")?;
            rebuild_fts = true;
        }
        if rebuild_fts { tx.execute("INSERT INTO bot_runs_fts(bot_runs_fts) VALUES('rebuild')", [])?; }
        if !migration_done(&tx, "migrate_cjk_idx_v1")? {
            let rows = query_all(&tx, "SELECT id, excerpt, error FROM bot_runs", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
            if !rows.is_empty() {
                let mut ins = tx.prepare_cached("INSERT OR IGNORE INTO bot_runs_cjk_idx (token, run_id) VALUES (?1, ?2)")?;
                for (id, ex, err) in rows { for tok in extract_cjk_short_tokens(&ex, err.as_deref()) { ins.execute(params![tok, id])?; } }
            }
            mark_migration_done(&tx, "migrate_cjk_idx_v1")?;
        }
        tx.execute_batch(FTS_TRIGGERS_SQL)?;
        tx.execute_batch(STATS_TRIGGER_SQL)?;
        crate::privacy::migrate(&tx)?;
        Self::migrate_cleanup_legacy_v3(&tx)?;
        Self::migrate_avatar_ids_v4(&tx)?;
        if !migration_done(&tx, "migrate_bot_run_daily_stats_v1")? {
            tx.execute_batch(
                "DELETE FROM bot_run_daily_stats;
                 INSERT INTO bot_run_daily_stats (bot_id, day, ok_count, partial_count, failed_count, other_count)
                 SELECT br.bot_id, CASE WHEN length(br.finished_at) >= 10 THEN substr(br.finished_at, 1, 10) ELSE br.digest_date END AS day,
                   COALESCE(SUM(CASE WHEN br.status = 'ok' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN br.status = 'partial' THEN 1 ELSE 0 END), 0),
                   COALESCE(SUM(CASE WHEN br.status = 'failed' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN br.status NOT IN ('ok','partial','failed') THEN 1 ELSE 0 END), 0)
                 FROM bot_runs br INNER JOIN bots b ON b.id = br.bot_id
                 WHERE length(CASE WHEN length(br.finished_at) >= 10 THEN substr(br.finished_at, 1, 10) ELSE br.digest_date END) = 10
                 GROUP BY br.bot_id, day;",
            )?;
            mark_migration_done(&tx, "migrate_bot_run_daily_stats_v1")?;
        }
        tx.commit()?;
        if conn.query_row("PRAGMA auto_vacuum;", [], |r| r.get::<_, i64>(0))? != 2 {
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
        }
        Ok(())
    }

    fn normalize_legacy_avatar_id(raw: &str) -> Option<&'static str> {
        Some(match raw.trim() {
            "owl" => "ink-blue", "fox" => "warm-terracotta", "bot" => "silver-lilac", "cat" => "teal-night",
            "shiba" => "rose-noon", "bunny" => "golden-hour", "bear" => "soft-sage", "panda" => "plum-dusk",
            _ => return None,
        })
    }

    fn migrate_avatar_ids_v4(tx: &Connection) -> Result<()> {
        if migration_done(tx, "migrate_avatar_ids_v4")? { return Ok(()); }
        for (id, raw) in query_all(tx, "SELECT id, config_json FROM bots", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let decoded = decode(&format!("bots.config_json:{id}"), raw)?;
            if let Ok(mut cfg) = serde_json::from_str::<BotConfig>(&decoded) {
                if let Some(canon) = Self::normalize_legacy_avatar_id(&cfg.avatar) {
                    cfg.avatar = canon.into();
                    let clean = encode(tx, &format!("bots.config_json:{id}"), serde_json::to_string(&cfg)?)?;
                    tx.execute("UPDATE bots SET config_json = ?1 WHERE id = ?2", params![clean, id])?;
                }
            }
        }
        mark_migration_done(tx, "migrate_avatar_ids_v4")
    }

    fn migrate_cleanup_legacy_v3(tx: &Connection) -> Result<()> {
        if migration_done(tx, "cleanup_legacy_v3")? { return Ok(()); }
        tx.execute_batch("DROP TABLE IF EXISTS tools;")?;
        for (id, raw) in query_all(tx, "SELECT id, config_json FROM bots", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            if let Ok(cfg) = serde_json::from_str::<BotConfig>(&decode(&format!("bots.config_json:{id}"), raw)?) {
                let clean = encode(tx, &format!("bots.config_json:{id}"), serde_json::to_string(&cfg)?)?;
                tx.execute("UPDATE bots SET config_json = ?1 WHERE id = ?2", params![clean, id])?;
            }
        }
        if let Some(raw) = query_opt(tx, "SELECT value_json FROM settings WHERE key = 'app_settings'", [], |r| r.get::<_, String>(0))? {
            if let Ok(s) = serde_json::from_str::<AppSettings>(&decode("settings.value_json:app_settings", raw)?) {
                let clean = encode(tx, "settings.value_json:app_settings", serde_json::to_string(&s)?)?;
                tx.execute("UPDATE settings SET value_json = ?1 WHERE key = 'app_settings'", params![clean])?;
            }
        }
        mark_migration_done(tx, "cleanup_legacy_v3")
    }

    /// Read raw persisted settings without transient process env overrides (INV-CLI-01).
    pub fn get_raw_settings(&self) -> Result<AppSettings> {
        let raw: Option<String> = query_opt(&*self.connect()?, "SELECT value_json FROM settings WHERE key = 'app_settings'", [], |r| r.get(0))?;
        Ok(match raw { Some(s) => serde_json::from_str(&decode("settings.value_json:app_settings", s)?)?, None => AppSettings::default() })
    }

    pub fn get_settings(&self) -> Result<AppSettings> { let mut s = self.get_raw_settings()?; s.apply_env_overrides(); Ok(s) }

    pub fn save_settings(&self, settings: &AppSettings, now_iso: &str) -> Result<()> {
        let conn = self.connect()?;
        let json = encode(&conn, "settings.value_json:app_settings", serde_json::to_string(settings)?)?;
        conn.execute("INSERT INTO settings (key, value_json, updated_at) VALUES ('app_settings', ?1, ?2) ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at", params![json, now_iso])?;
        Ok(())
    }

    pub fn get_last_scheduled_run_date(&self) -> Result<Option<String>> {
        let raw: Option<String> = query_opt(&*self.connect()?, "SELECT value_json FROM settings WHERE key = 'scheduler_last_run_date'", [], |r| r.get(0))?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn set_last_scheduled_run_date(&self, date_str: &str, now_iso: &str) -> Result<()> {
        self.connect()?.execute("INSERT INTO settings (key, value_json, updated_at) VALUES ('scheduler_last_run_date', ?1, ?2) ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at", params![serde_json::to_string(date_str)?, now_iso])?;
        Ok(())
    }

    pub fn has_sent_delivery(&self, digest_date: &str, channel_id: &str) -> Result<bool> {
        Ok(query_opt(&*self.connect()?, "SELECT 1 FROM deliveries WHERE digest_date = ?1 AND channel_id = ?2 AND status = 'sent'", params![digest_date, channel_id], |r| r.get::<_, i32>(0))?.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_delivery(&self, digest_date: &str, channel_id: &str, status: &str, content_hash: &str, payload_preview: &str, error: Option<&str>, sent_at: &str) -> Result<()> {
        let preview: String = payload_preview.chars().take(500).collect();
        // INV-RUN-05: never downgrade an existing same-day 'sent' delivery.
        self.connect()?.execute(
            "INSERT INTO deliveries (digest_date, channel_id, status, content_hash, payload_preview, error, sent_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(digest_date, channel_id) DO UPDATE SET
               status = CASE WHEN deliveries.status = 'sent' THEN 'sent' ELSE excluded.status END,
               content_hash = CASE WHEN deliveries.status = 'sent' AND excluded.status != 'sent' THEN deliveries.content_hash ELSE excluded.content_hash END,
               payload_preview = CASE WHEN deliveries.status = 'sent' AND excluded.status != 'sent' THEN deliveries.payload_preview ELSE excluded.payload_preview END,
               error = CASE WHEN deliveries.status = 'sent' AND excluded.status != 'sent' THEN deliveries.error ELSE excluded.error END,
               sent_at = CASE WHEN deliveries.status = 'sent' AND excluded.status != 'sent' THEN deliveries.sent_at ELSE excluded.sent_at END",
            params![digest_date, channel_id, status, content_hash, preview, error, sent_at],
        )?;
        Ok(())
    }

    pub fn status_summary(&self) -> Result<StatusSummary> {
        let last_scheduled_run_date = self.get_last_scheduled_run_date()?;
        let conn = self.connect()?;
        let bots_total: i64 = conn.query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0))?;
        let runs_total: i64 = conn.query_row("SELECT COUNT(*) FROM bot_runs", [], |r| r.get(0))?;
        let recent_deliveries = query_all(&conn, "SELECT digest_date, channel_id, status, sent_at, error FROM deliveries ORDER BY id DESC LIMIT 10", [], |r| {
            Ok(DeliveryRow { digest_date: r.get(0)?, channel_id: r.get(1)?, status: r.get(2)?, sent_at: r.get(3)?, error: r.get(4)? })
        })?;
        Ok(StatusSummary { db_path: self.db_path.display().to_string(), bots_total, runs_total, last_scheduled_run_date, recent_deliveries })
    }

    pub fn list_bots(&self) -> Result<Vec<BotRecord>> { query_all(&*self.connect()?, "SELECT * FROM bots ORDER BY created_at ASC, id ASC", [], row_to_bot_record) }
    pub fn get_bot(&self, bot_id: &str) -> Result<Option<BotRecord>> { query_opt(&*self.connect()?, "SELECT * FROM bots WHERE id = ?1", params![bot_id], row_to_bot_record) }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_bot(&self, id: &str, name: &str, description: &str, bot_type: &str, enabled: bool, config: &BotConfig, now_iso: &str) -> Result<BotRecord> {
        self.upsert_bot_with_spec(id, name, description, bot_type, enabled, config, None, now_iso)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upsert_bot_with_spec_on(conn: &Connection, id: &str, name: &str, description: &str, bot_type: &str, enabled: bool, config: &BotConfig, spec: Option<&BotSpec>, now_iso: &str) -> Result<()> {
        validate_safe_path_segment("Bot ID", id)?;
        config.execution.validate()?;
        let cfg_json = encode(conn, &format!("bots.config_json:{id}"), serde_json::to_string(config)?)?;
        let spec_json = spec.map(|s| serde_json::to_string(s).map_err(anyhow::Error::from).and_then(|j| encode(conn, &format!("bots.spec_json:{id}"), j))).transpose()?;
        conn.execute(
            "INSERT INTO bots (id, name, description, bot_type, enabled, config_json, spec_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, bot_type = excluded.bot_type,
               enabled = excluded.enabled, config_json = excluded.config_json, spec_json = COALESCE(excluded.spec_json, bots.spec_json), updated_at = excluded.updated_at",
            params![id, name, description, bot_type, i32::from(enabled), cfg_json, spec_json, now_iso, now_iso],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_bot_with_spec(&self, id: &str, name: &str, description: &str, bot_type: &str, enabled: bool, config: &BotConfig, spec: Option<&BotSpec>, now_iso: &str) -> Result<BotRecord> {
        { Self::upsert_bot_with_spec_on(&*self.connect()?, id, name, description, bot_type, enabled, config, spec, now_iso)?; }
        self.get_bot(id)?.ok_or_else(|| anyhow::anyhow!("bot '{id}' not found after upsert"))
    }

    pub fn delete_bot(&self, bot_id: &str, now_iso: &str) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let session_paths = collect_pi_paths(&tx, "SELECT pi_session_path FROM bot_runs WHERE bot_id = ?1 AND pi_session_path IS NOT NULL", params![bot_id])?;
        tx.execute("DELETE FROM finding_deliveries WHERE finding_id IN (SELECT id FROM findings WHERE bot_id = ?1)", params![bot_id])?;
        for tbl in ["findings", "observations", "source_health", "scheduled_bot_attempts", "bot_run_daily_stats", "bot_runs"] {
            tx.execute(&format!("DELETE FROM {tbl} WHERE bot_id = ?1"), params![bot_id])?;
        }
        let changed = tx.execute("DELETE FROM bots WHERE id = ?1", params![bot_id])?;
        if changed > 0 {
            for (sid, raw_ids) in query_all(&tx, "SELECT id, bot_ids_json FROM schedules", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let mut list: Vec<String> = serde_json::from_str(&raw_ids).unwrap_or_default();
                let before = list.len();
                list.retain(|b| b != bot_id);
                if list.len() != before {
                    tx.execute("UPDATE schedules SET bot_ids_json = ?1, updated_at = ?2 WHERE id = ?3", params![serde_json::to_string(&list)?, now_iso, sid])?;
                }
            }
            // INV-DB-03: clear dangling downstream chain_trigger references pointing to deleted bot.
            for (oid, raw_cfg) in query_all(&tx, "SELECT id, config_json FROM bots", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                if let Some(mut cfg) = decode(&format!("bots.config_json:{oid}"), raw_cfg).ok().and_then(|d| serde_json::from_str::<BotConfig>(&d).ok()) {
                    if cfg.chain_trigger.as_ref().is_some_and(|t| t.upstream_bot_id.trim() == bot_id) {
                        cfg.chain_trigger = None;
                        tx.execute("UPDATE bots SET config_json = ?1, updated_at = ?2 WHERE id = ?3", params![serde_json::to_string(&cfg)?, now_iso, oid])?;
                    }
                }
            }
        }
        tx.commit()?;
        if changed > 0 { remove_pi_session_files(session_paths); }
        Ok(changed > 0)
    }

    pub fn update_bot_last_run(&self, bot_id: &str, finished_at: &str, status: &str, focus_count: usize, secondary_count: usize, error: Option<&str>) -> Result<()> {
        self.connect()?.execute(
            "UPDATE bots SET last_run_at = ?1, last_status = ?2, last_focus_count = ?3, last_secondary_count = ?4, last_error = ?5, updated_at = ?1 WHERE id = ?6",
            params![finished_at, status, focus_count as i64, secondary_count as i64, error, bot_id],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_bot_run(
        &self, bot_id: &str, schedule_id: Option<&str>, trigger_type: &str, started_at: &str, finished_at: &str,
        status: &str, digest_date: &str, window_start: &str, window_end: &str, focus_count: usize,
        secondary_count: usize, all_sources_failed: bool, output: &BotRunOutput, deliveries: &[DeliveryResult], error: Option<&str>,
    ) -> Result<i64> {
        let output_json = serde_json::to_string(output)?;
        let slim_json = serde_json::to_string(&slim_output(output))?;
        let digest_search = digest_search_for_output(output);
        let preview = output.payload["observations"].as_array().and_then(|a| a.first()).and_then(|obs| {
            let fields = if status == "failed" { ["stderr", "error", "stdout"] } else { ["text", "stdout", "stderr"] };
            fields.into_iter().filter_map(|f| obs["payload"][f].as_str()).map(str::trim).find(|v| !v.is_empty())
        });
        let excerpt: String = preview.or(error).unwrap_or(&output.summary).lines().next().unwrap_or_default().trim_start_matches('#').trim().chars().take(180).collect();
        let pi_paths = output_json.contains("pi-session-").then(|| crate::agent_cli::extract_pi_session_paths_from_digest_json(&output_json))
            .filter(|v| !v.is_empty()).map(|v| v.join("\n"));
        let cjk_tokens = extract_cjk_short_tokens(&excerpt, error);
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO bot_runs (bot_id, schedule_id, trigger_type, started_at, finished_at, status, digest_date, window_start, window_end, focus_count, secondary_count, all_sources_failed, digest_json, slim_json, digest_search, deliveries_json, error, excerpt, pi_session_path)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![bot_id, schedule_id, trigger_type, started_at, finished_at, status, digest_date, window_start, window_end, focus_count as i64, secondary_count as i64, i32::from(all_sources_failed), output_json, slim_json, digest_search, serde_json::to_string(deliveries)?, error, excerpt, pi_paths],
        )?;
        let run_id = tx.last_insert_rowid();
        if !cjk_tokens.is_empty() {
            let mut ins = tx.prepare_cached("INSERT OR IGNORE INTO bot_runs_cjk_idx (token, run_id) VALUES (?1, ?2)")?;
            for tok in cjk_tokens { ins.execute(params![tok, run_id])?; }
        }
        tx.commit()?;
        Ok(run_id)
    }

    pub fn update_bot_run_chain_meta(&self, run_id: i64, parent_run_id: Option<i64>, parent_bot_id: Option<&str>, root_run_id: Option<i64>, chain_depth: u8) -> Result<()> {
        self.connect()?.execute("UPDATE bot_runs SET parent_run_id = ?1, parent_bot_id = ?2, root_run_id = ?3, chain_depth = ?4 WHERE id = ?5", params![parent_run_id, parent_bot_id, root_run_id, chain_depth as i64, run_id])?;
        Ok(())
    }

    pub fn get_bot_memory(&self, bot_id: &str) -> Result<Option<BotMemoryRecord>> {
        query_opt(&*self.connect()?, "SELECT bot_id, summary_md, incidents_json, last_delta, last_run_id, updated_at FROM bot_memory WHERE bot_id = ?1", params![bot_id], |r| {
            Ok(BotMemoryRecord { bot_id: r.get(0)?, summary_md: r.get(1)?, incidents_json: r.get(2)?, last_delta: r.get(3)?, last_run_id: r.get(4)?, updated_at: r.get(5)? })
        })
    }

    pub fn upsert_bot_memory(&self, bot_id: &str, summary_md: &str, incidents_json: &str, last_delta: &str, last_run_id: Option<i64>, updated_at: &str) -> Result<BotMemoryRecord> {
        self.connect()?.execute(
            "INSERT INTO bot_memory (bot_id, summary_md, incidents_json, last_delta, last_run_id, updated_at) VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(bot_id) DO UPDATE SET summary_md=excluded.summary_md, incidents_json=excluded.incidents_json, last_delta=excluded.last_delta, last_run_id=excluded.last_run_id, updated_at=excluded.updated_at",
            params![bot_id, summary_md, incidents_json, last_delta, last_run_id, updated_at],
        )?;
        Ok(BotMemoryRecord { bot_id: bot_id.into(), summary_md: summary_md.into(), incidents_json: incidents_json.into(), last_delta: last_delta.into(), last_run_id, updated_at: updated_at.into() })
    }

    pub fn clear_bot_memory(&self, bot_id: &str) -> Result<bool> { Ok(self.connect()?.execute("DELETE FROM bot_memory WHERE bot_id = ?1", params![bot_id])? > 0) }

    pub fn run_index(&self, query: &str) -> Result<Vec<RunIndexRecord>> {
        let q = query.trim();
        let conn = self.connect()?;
        if q.is_empty() {
            return query_all(&conn, "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at, r.is_read, r.starred, r.excerpt, r.focus_count FROM bot_runs r INDEXED BY bot_runs_index_cov WHERE r.bot_id IN (SELECT id FROM bots) ORDER BY r.id DESC LIMIT ?1", params![RUN_INDEX_LIMIT], row_to_run_index_record);
        }
        let q_lower = q.to_lowercase();
        let matching_bot_ids: Vec<String> = query_all(&conn, "SELECT id, name FROM bots", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .into_iter().filter(|(_, n)| n.to_lowercase().contains(&q_lower)).map(|(id, _)| id).collect();
        let mut hit_ids: Vec<i64> = if q.chars().count() < 3 {
            if !q.is_ascii() {
                query_all(&conn, "SELECT run_id FROM bot_runs_cjk_idx WHERE token = ?1 ORDER BY run_id DESC LIMIT ?2", params![q_lower, RUN_INDEX_LIMIT], |r| r.get(0))?
            } else {
                return query_all(&conn, "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at, r.is_read, r.starred, r.excerpt, r.focus_count FROM bot_runs r INDEXED BY bot_runs_index_cov WHERE r.bot_id IN (SELECT id FROM bots) AND (instr(lower(r.excerpt), ?1) > 0 OR instr(r.finished_at, ?2) > 0 OR r.bot_id IN (SELECT id FROM bots WHERE instr(lower(name), ?1) > 0)) ORDER BY r.id DESC LIMIT ?3", params![q_lower, q, RUN_INDEX_LIMIT], row_to_run_index_record);
            }
        } else {
            query_all(&conn, "SELECT rowid FROM bot_runs_fts WHERE bot_runs_fts MATCH ?1 ORDER BY rowid DESC LIMIT ?2", params![format!("\"{}\"", q.replace('"', "\"\"")), RUN_INDEX_LIMIT], |r| r.get(0))?
        };
        for bid in &matching_bot_ids {
            hit_ids.extend(query_all(&conn, "SELECT id FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2", params![bid, RUN_INDEX_LIMIT], |r| r.get::<_, i64>(0))?);
        }
        if hit_ids.is_empty() { return Ok(Vec::new()); }
        hit_ids.sort_unstable_by(|a, b| b.cmp(a)); hit_ids.dedup(); hit_ids.truncate(RUN_INDEX_LIMIT as usize);
        let mut stmt = conn.prepare_cached("SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at, r.is_read, r.starred, r.excerpt, r.focus_count FROM bot_runs r WHERE r.id = ?1 AND EXISTS (SELECT 1 FROM bots b WHERE b.id = r.bot_id)")?;
        let mut out = Vec::with_capacity(hit_ids.len());
        for id in hit_ids { if let Some(rec) = stmt.query_row(params![id], row_to_run_index_record).optional()? { out.push(rec); } }
        Ok(out)
    }

    pub fn overview_stats(&self, today: chrono::NaiveDate, days: usize) -> Result<OverviewStats> {
        let days = days.max(1);
        let start = today - chrono::Duration::days((days - 1) as i64);
        let (start_str, today_str) = (start.format("%Y-%m-%d").to_string(), today.format("%Y-%m-%d").to_string());
        let conn = self.connect()?;
        let unread = conn.query_row("SELECT COUNT(*) FROM bot_runs br INDEXED BY bot_runs_unread_idx WHERE br.is_read = 0 AND br.bot_id IN (SELECT id FROM bots)", [], |r| r.get::<_, i64>(0))?.max(0) as usize;
        let (mut totals, mut by_bot) = (StatusCounts::default(), HashMap::<String, BotOverviewStats>::new());
        for (bid, ok, partial, failed, other) in query_all(&conn, "SELECT s.bot_id, COALESCE(SUM(s.ok_count),0), COALESCE(SUM(s.partial_count),0), COALESCE(SUM(s.failed_count),0), COALESCE(SUM(s.other_count),0) FROM bot_run_daily_stats s INNER JOIN bots b ON b.id = s.bot_id GROUP BY s.bot_id", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.max(0) as usize, r.get::<_, i64>(2)?.max(0) as usize, r.get::<_, i64>(3)?.max(0) as usize, r.get::<_, i64>(4)?.max(0) as usize))
        })? {
            totals.ok += ok; totals.partial += partial; totals.failed += failed; totals.other += other;
            by_bot.insert(bid, BotOverviewStats { total_runs: ok + partial + failed + other, ok_runs: ok, partial_runs: partial, failed_runs: failed, ..Default::default() });
        }
        let mut daily: Vec<(String, StatusCounts)> = (0..days).map(|i| ((start + chrono::Duration::days(i as i64)).format("%Y-%m-%d").to_string(), StatusCounts::default())).collect();
        let day_idx: HashMap<String, usize> = daily.iter().enumerate().map(|(i, (d, _))| (d.clone(), i)).collect();
        for (day, ok, partial, failed, other) in query_all(&conn, "SELECT s.day, COALESCE(SUM(s.ok_count),0), COALESCE(SUM(s.partial_count),0), COALESCE(SUM(s.failed_count),0), COALESCE(SUM(s.other_count),0) FROM bot_run_daily_stats s INNER JOIN bots b ON b.id = s.bot_id WHERE s.day >= ?1 AND s.day <= ?2 GROUP BY s.day", params![start_str, today_str], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.max(0) as usize, r.get::<_, i64>(2)?.max(0) as usize, r.get::<_, i64>(3)?.max(0) as usize, r.get::<_, i64>(4)?.max(0) as usize))
        })? {
            if let Some(&i) = day_idx.get(&day) { daily[i].1.ok += ok; daily[i].1.partial += partial; daily[i].1.failed += failed; daily[i].1.other += other; }
        }
        // Covering index per-bot LIMIT 12 (never full-history ROW_NUMBER window sort).
        let bot_ids = query_all(&conn, "SELECT id FROM bots", [], |r| r.get::<_, String>(0))?;
        let mut stmt = conn.prepare_cached("SELECT id, finished_at, status, focus_count FROM bot_runs INDEXED BY bot_runs_bot_pulse_cov WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2")?;
        for bot_id in bot_ids {
            let mut rows = stmt.query_map(params![bot_id, OVERVIEW_BOT_PULSE_RUNS as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            if rows.is_empty() { continue; }
            let e = by_bot.entry(bot_id).or_default();
            e.latest_id = Some(rows[0].0); e.latest_finished_at = Some(rows[0].1.clone()); e.latest_status = Some(rows[0].2.clone()); e.latest_focus_count = rows[0].3;
            rows.reverse();
            e.recent_statuses = rows.into_iter().map(|(_, _, s, _)| s).collect();
        }
        Ok(OverviewStats { today: today_str, totals, unread, daily, by_bot })
    }

    pub fn usage_stats(&self, today: chrono::NaiveDate, days: usize) -> Result<UsageStats> {
        let days = days.max(1);
        let start_day = (today - chrono::Duration::days((days - 1) as i64)).format("%Y-%m-%d").to_string();
        let settings = self.get_settings().unwrap_or_default();
        let conn = self.connect()?;
        let bots = query_all(&conn, "SELECT * FROM bots", [], row_to_bot_record)?;
        let fmt_rt = |cli_id: &str, model: &str| {
            let (c, m) = (cli_id.trim(), model.trim());
            if c.is_empty() { return "agent".to_string(); }
            if m.is_empty() || m == "default" { c.to_string() } else { format!("{c} / {m}") }
        };
        let mut bot_meta: HashMap<String, (String, String)> = HashMap::with_capacity(bots.len());
        for b in bots {
            let has_agent = b.bot_type == "agent_task"
                || b.config.agent_runtime.is_some()
                || b.spec.as_ref().is_some_and(|s| s.sources.iter().any(|src| src.adapter == "agent"));
            let rt_label = if has_agent {
                if let Some(rt) = b.config.agent_runtime.as_ref().filter(|r| !r.cli_id.trim().is_empty()) {
                    fmt_rt(&rt.cli_id, &rt.model)
                } else if b.config.inherit_agent_runtime {
                    let target_id = if !b.config.agent_runtime_id.trim().is_empty() {
                        b.config.agent_runtime_id.as_str()
                    } else {
                        settings.default_agent_runtime_id.as_str()
                    };
                    settings.agent_runtimes.iter().find(|r| r.id == target_id)
                        .or_else(|| settings.agent_runtimes.first())
                        .map(|r| fmt_rt(&r.cli_id, &r.model))
                        .unwrap_or_else(|| "agent".to_string())
                } else {
                    "agent".to_string()
                }
            } else {
                b.spec.as_ref()
                    .and_then(|s| s.sources.first().map(|src| src.adapter.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| if b.bot_type.trim().is_empty() { "cli_task".into() } else { b.bot_type.clone() })
            };
            bot_meta.insert(b.id, (b.name, rt_label));
        }

        let runs: Vec<(String, String, String, String)> = query_all(
            &conn,
            "SELECT bot_id, started_at, finished_at, status FROM bot_runs WHERE substr(finished_at, 1, 10) >= ?1",
            params![start_day],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;

        #[derive(Default)]
        struct BotAcc { runs: usize, ok: usize, fail: usize, total_ms: u64, max_ms: u64 }
        #[derive(Default)]
        struct CliAcc { bots: HashSet<String>, runs: usize, ok: usize, fail: usize, total_ms: u64 }
        let mut by_bot_acc: HashMap<String, BotAcc> = HashMap::new();
        let mut by_cli_acc: HashMap<String, CliAcc> = HashMap::new();
        let (mut total_runs, mut total_duration_ms) = (0usize, 0u64);

        for (bot_id, started_at, finished_at, status) in runs {
            let Some((_, rt_label)) = bot_meta.get(&bot_id) else { continue };
            let dur_ms = match (
                chrono::DateTime::parse_from_rfc3339(&started_at),
                chrono::DateTime::parse_from_rfc3339(&finished_at),
            ) {
                (Ok(s), Ok(f)) => {
                    let ms = (f - s).num_milliseconds();
                    if (0..=86_400_000).contains(&ms) { ms as u64 } else { 0 }
                }
                _ => 0,
            };
            let is_ok = status == "ok";
            let is_fail = matches!(status.as_str(), "failed" | "partial");
            total_runs += 1;
            total_duration_ms = total_duration_ms.saturating_add(dur_ms);

            let ba = by_bot_acc.entry(bot_id.clone()).or_default();
            ba.runs += 1;
            if is_ok { ba.ok += 1; } else if is_fail { ba.fail += 1; }
            ba.total_ms = ba.total_ms.saturating_add(dur_ms);
            ba.max_ms = ba.max_ms.max(dur_ms);

            let ca = by_cli_acc.entry(rt_label.clone()).or_default();
            ca.bots.insert(bot_id);
            ca.runs += 1;
            if is_ok { ca.ok += 1; } else if is_fail { ca.fail += 1; }
            ca.total_ms = ca.total_ms.saturating_add(dur_ms);
        }

        let mut by_bot: Vec<BotUsageRow> = by_bot_acc.into_iter().map(|(bot_id, a)| {
            let (bot_name, runtime_label) = bot_meta.get(&bot_id).cloned().unwrap_or_else(|| (bot_id.clone(), "unknown".into()));
            BotUsageRow {
                bot_id, bot_name, runtime_label,
                run_count: a.runs, ok_count: a.ok, fail_count: a.fail,
                total_duration_ms: a.total_ms,
                avg_duration_ms: if a.runs > 0 { a.total_ms / a.runs as u64 } else { 0 },
                max_duration_ms: a.max_ms,
            }
        }).collect();
        by_bot.sort_by(|a, b| b.total_duration_ms.cmp(&a.total_duration_ms).then_with(|| b.run_count.cmp(&a.run_count)).then_with(|| a.bot_name.cmp(&b.bot_name)));

        let mut by_cli: Vec<CliUsageRow> = by_cli_acc.into_iter().map(|(runtime_label, a)| CliUsageRow {
            runtime_label, bot_count: a.bots.len(),
            run_count: a.runs, ok_count: a.ok, fail_count: a.fail,
            total_duration_ms: a.total_ms,
            avg_duration_ms: if a.runs > 0 { a.total_ms / a.runs as u64 } else { 0 },
        }).collect();
        by_cli.sort_by(|a, b| b.run_count.cmp(&a.run_count).then_with(|| b.total_duration_ms.cmp(&a.total_duration_ms)).then_with(|| a.runtime_label.cmp(&b.runtime_label)));

        Ok(UsageStats { window_days: days, total_runs, total_duration_ms, by_bot, by_cli })
    }

    pub fn mark_run(&self, bot_id: &str, id: i64, read: Option<bool>, starred: Option<bool>) -> Result<()> {
        let count = self.connect()?.execute("UPDATE bot_runs SET is_read=coalesce(?1,is_read),starred=coalesce(?2,starred) WHERE bot_id=?3 AND id=?4", params![read, starred, bot_id, id])?;
        anyhow::ensure!(count == 1, "该记录已被删除或清理");
        Ok(())
    }

    pub fn mark_all_runs_read(&self, bot_id: Option<&str>) -> Result<usize> {
        let conn = self.connect()?;
        Ok(match bot_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(bid) => conn.execute("UPDATE bot_runs SET is_read = 1 WHERE is_read = 0 AND bot_id = ?1", params![bid])?,
            None => conn.execute("UPDATE bot_runs SET is_read = 1 WHERE is_read = 0", [])?,
        })
    }

    pub fn get_run_by_id(&self, run_id: i64) -> Result<Option<BotRunRecord>> { query_opt(&*self.connect()?, "SELECT * FROM bot_runs WHERE id = ?1", params![run_id], row_to_bot_run_record) }
    pub fn get_bot_run(&self, bot_id: &str, run_id: i64) -> Result<Option<BotRunRecord>> { query_opt(&*self.connect()?, "SELECT * FROM bot_runs WHERE bot_id = ?1 AND id = ?2", params![bot_id, run_id], row_to_bot_run_record) }
    pub fn list_bot_runs(&self, bot_id: &str, limit: usize) -> Result<Vec<BotRunRecord>> { query_all(&*self.connect()?, "SELECT * FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2", params![bot_id, limit.max(1) as i64], row_to_bot_run_record) }

    pub fn list_runs_filtered(&self, bot_id: Option<&str>, status: Option<&str>, limit: usize) -> Result<Vec<BotRunRecord>> {
        let (bid, st, cap) = (bot_id.map(str::trim).filter(|s| !s.is_empty()), status.map(str::trim).filter(|s| !s.is_empty()), limit.clamp(1, 500) as i64);
        query_all(
            &*self.connect()?,
            "SELECT * FROM bot_runs WHERE (?1 IS NULL OR bot_id = ?1) AND (?2 IS NULL OR status = ?2) ORDER BY id DESC LIMIT ?3",
            params![bid, st, cap],
            row_to_bot_run_record,
        )
    }

    fn sync_bot_last_run_from_history(conn: &Connection, bot_id: &str) -> Result<()> {
        if let Some((fin, st, fc, sc, err)) = query_opt(conn, "SELECT finished_at, status, focus_count, secondary_count, error FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT 1", params![bot_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, Option<String>>(4)?))
        })? {
            conn.execute("UPDATE bots SET last_run_at=?1, last_status=?2, last_focus_count=?3, last_secondary_count=?4, last_error=?5 WHERE id=?6", params![fin, st, fc, sc, err, bot_id])?;
        } else {
            conn.execute("UPDATE bots SET last_run_at=NULL, last_status=NULL, last_focus_count=0, last_secondary_count=0, last_error=NULL WHERE id=?1", params![bot_id])?;
        }
        Ok(())
    }

    pub fn list_active_pi_session_paths(&self) -> Result<HashSet<PathBuf>> {
        Ok(collect_pi_paths(&*self.connect()?, "SELECT pi_session_path FROM bot_runs INDEXED BY bot_runs_pi_session_idx WHERE pi_session_path IS NOT NULL", [])?.into_iter().collect())
    }

    pub fn delete_bot_run(&self, bot_id: &str, run_id: i64) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let meta = query_opt(&tx, "SELECT CASE WHEN length(finished_at)>=10 THEN substr(finished_at,1,10) ELSE digest_date END, status FROM bot_runs WHERE id=?1 AND bot_id=?2", params![run_id, bot_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let sessions = collect_pi_paths(&tx, "SELECT pi_session_path FROM bot_runs WHERE id=?1 AND bot_id=?2 AND pi_session_path IS NOT NULL", params![run_id, bot_id])?;
        let changed = tx.execute("DELETE FROM bot_runs WHERE id = ?1 AND bot_id = ?2", params![run_id, bot_id])?;
        if changed > 0 {
            if let Some((day, st)) = meta.filter(|(d, _)| d.len() == 10) {
                let (o, p, f, x) = match st.as_str() { "ok" => (1i64, 0, 0, 0), "partial" => (0, 1, 0, 0), "failed" => (0, 0, 1, 0), _ => (0, 0, 0, 1) };
                tx.execute("UPDATE bot_run_daily_stats SET ok_count=MAX(0,ok_count-?1), partial_count=MAX(0,partial_count-?2), failed_count=MAX(0,failed_count-?3), other_count=MAX(0,other_count-?4) WHERE bot_id=?5 AND day=?6", params![o, p, f, x, bot_id, day])?;
                tx.execute("DELETE FROM bot_run_daily_stats WHERE bot_id=?1 AND day=?2 AND ok_count+partial_count+failed_count+other_count=0", params![bot_id, day])?;
            }
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        if changed > 0 { remove_pi_session_files(sessions); }
        Ok(changed > 0)
    }

    pub fn clear_bot_runs(&self, bot_id: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let sessions = collect_pi_paths(&tx, "SELECT pi_session_path FROM bot_runs WHERE bot_id=?1 AND pi_session_path IS NOT NULL", params![bot_id])?;
        let changed = tx.execute("DELETE FROM bot_runs WHERE bot_id = ?1", params![bot_id])?;
        tx.execute("DELETE FROM bot_run_daily_stats WHERE bot_id = ?1", params![bot_id])?;
        if changed > 0 { Self::sync_bot_last_run_from_history(&tx, bot_id)?; }
        tx.commit()?;
        if changed > 0 { remove_pi_session_files(sessions); }
        Ok(changed)
    }

    pub fn prune_bot_runs(&self, bot_id: &str, keep_latest: usize) -> Result<usize> {
        if keep_latest == 0 { return Ok(0); }
        let keep = i64::try_from(keep_latest).unwrap_or(i64::MAX);
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let sessions = collect_pi_paths(&tx, "SELECT pi_session_path FROM bot_runs WHERE bot_id=?1 AND starred=0 AND pi_session_path IS NOT NULL AND id NOT IN (SELECT id FROM bot_runs WHERE bot_id=?1 ORDER BY id DESC LIMIT ?2)", params![bot_id, keep])?;
        let changed = tx.execute("DELETE FROM bot_runs WHERE bot_id=?1 AND starred=0 AND id NOT IN (SELECT id FROM bot_runs WHERE bot_id=?1 ORDER BY id DESC LIMIT ?2)", params![bot_id, keep])?;
        if changed > 0 { Self::sync_bot_last_run_from_history(&tx, bot_id)?; }
        tx.commit()?;
        if changed > 0 { remove_pi_session_files(sessions); }
        Ok(changed)
    }

    pub fn get_latest_bot_runs_map(&self) -> Result<HashMap<String, BotRunRecord>> {
        Ok(query_all(&*self.connect()?, "SELECT br.* FROM bot_runs br INNER JOIN (SELECT bot_id, MAX(id) AS max_id FROM bot_runs GROUP BY bot_id) m ON br.id = m.max_id", [], row_to_bot_run_record)?
            .into_iter().map(|r| (r.bot_id.clone(), r)).collect())
    }

    pub fn get_latest_bot_runs_slim_map(&self) -> Result<HashMap<String, BotRunRecord>> {
        let conn = self.connect()?;
        let mut map = HashMap::new();
        let mut fallback = Vec::new();
        for (rec, needs_fb) in query_all(&conn,
            "SELECT br.id, br.bot_id, br.schedule_id, br.trigger_type, br.started_at, br.finished_at, br.status, br.digest_date, br.window_start, br.window_end, br.focus_count, br.secondary_count, br.all_sources_failed, br.slim_json, br.deliveries_json, br.error, br.parent_run_id, br.parent_bot_id, br.root_run_id, br.chain_depth
             FROM bot_runs br INNER JOIN (SELECT bot_id, MAX(id) AS max_id FROM bot_runs GROUP BY bot_id) m ON br.id = m.max_id",
            [], |r| Ok((row_to_bot_run_record_with_col(r, "slim_json")?, r.get::<_, String>("slim_json")?.is_empty())))? {
            if needs_fb { fallback.push((rec.bot_id.clone(), rec.id)); }
            map.insert(rec.bot_id.clone(), rec);
        }
        if !fallback.is_empty() {
            let mut upd = conn.prepare_cached("UPDATE bot_runs SET slim_json = ?1 WHERE id = ?2")?;
            for (bid, id) in fallback {
                let mut full = conn.query_row("SELECT * FROM bot_runs WHERE id = ?1", params![id], row_to_bot_run_record)?;
                full.output = slim_output(&full.output);
                upd.execute(params![serde_json::to_string(&full.output).unwrap_or_default(), id])?;
                map.insert(bid, full);
            }
        }
        Ok(map)
    }

    pub fn list_schedules(&self) -> Result<Vec<ScheduleRecord>> { query_all(&*self.connect()?, "SELECT * FROM schedules ORDER BY hour ASC, minute ASC, id ASC", [], row_to_schedule_record) }
    pub fn get_schedule(&self, schedule_id: &str) -> Result<Option<ScheduleRecord>> { query_opt(&*self.connect()?, "SELECT * FROM schedules WHERE id = ?1", params![schedule_id], row_to_schedule_record) }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_schedule(&self, id: &str, name: &str, enabled: bool, hour: u32, minute: u32, weekdays: &[u8], bot_ids: &[String], now_iso: &str) -> Result<ScheduleRecord> {
        self.upsert_recurring_schedule(id, name, enabled, hour, minute, weekdays, bot_ids, now_iso, "")
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upsert_recurring_schedule_on(conn: &Connection, id: &str, name: &str, enabled: bool, hour: u32, minute: u32, weekdays: &[u8], bot_ids: &[String], now_iso: &str, recurrence: &str) -> Result<()> {
        Self::upsert_recurring_schedule_with_policy_on(conn, id, name, enabled, hour, minute, weekdays, bot_ids, now_iso, recurrence, &crate::models::SchedulePolicy::default())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upsert_recurring_schedule_with_policy_on(
        conn: &Connection, id: &str, name: &str, enabled: bool, hour: u32, minute: u32,
        weekdays: &[u8], bot_ids: &[String], now_iso: &str, recurrence: &str, policy: &crate::models::SchedulePolicy,
    ) -> Result<()> {
        let mut eff_policy = policy.clone();
        if recurrence.starts_with("once:") { eff_policy.ends_at = None; }
        eff_policy.active_start = eff_policy.active_start.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        eff_policy.active_end = eff_policy.active_end.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        eff_policy.ends_at = eff_policy.ends_at.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        eff_policy.missed_policy = eff_policy.missed_policy.trim().to_string();
        crate::recurrence::validate_policy(recurrence, hour, minute, now_iso, &eff_policy)?;

        let (h, m, w_json, b_json) = (hour.min(23) as i64, minute.min(59) as i64, serde_json::to_string(weekdays)?, serde_json::to_string(bot_ids)?);
        let prev = query_opt(
            conn,
            "SELECT hour, minute, weekdays_json, recurrence, active_start, active_end, missed_policy, ends_at FROM schedules WHERE id = ?1",
            params![id],
            |r| Ok((
                r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, String>(6)?, r.get::<_, Option<String>>(7)?,
            )),
        )?;
        let norm = |v: &mut Vec<u8>| { v.sort_unstable(); v.dedup(); };
        let mut new_w = weekdays.to_vec(); norm(&mut new_w);
        // INV-DB-08: compare normalized sorted/deduped weekdays.
        let timing_changed = prev.as_ref().is_some_and(|(ph, pm, pw, pr, pas, pae, pmp, pea)| {
            let mut old_w: Vec<u8> = serde_json::from_str(pw).unwrap_or_default(); norm(&mut old_w);
            pr != recurrence || *ph != h || *pm != m || old_w != new_w
                || *pas != eff_policy.active_start || *pae != eff_policy.active_end
                || *pmp != eff_policy.missed_policy || *pea != eff_policy.ends_at
        });
        if timing_changed {
            conn.execute("DELETE FROM scheduled_bot_attempts WHERE schedule_id = ?1", [id])?;
            conn.execute("UPDATE schedules SET name=?1, enabled=?2, hour=?3, minute=?4, weekdays_json=?5, bot_ids_json=?6, last_run_date=NULL, updated_at=?7 WHERE id=?8", params![name, i32::from(enabled), h, m, w_json, b_json, now_iso, id])?;
        } else {
            conn.execute("INSERT INTO schedules (id, name, enabled, hour, minute, weekdays_json, bot_ids_json, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8) ON CONFLICT(id) DO UPDATE SET name=excluded.name, enabled=excluded.enabled, hour=excluded.hour, minute=excluded.minute, weekdays_json=excluded.weekdays_json, bot_ids_json=excluded.bot_ids_json, updated_at=excluded.updated_at", params![id, name, i32::from(enabled), h, m, w_json, b_json, now_iso])?;
        }
        conn.execute(
            "UPDATE schedules SET recurrence=?1, active_start=?2, active_end=?3, missed_policy=?4, ends_at=?5, consecutive_failures=0, failure_kind='', backoff_until=NULL, auto_paused_reason=NULL, failure_streak_since=NULL WHERE id=?6",
            params![recurrence, eff_policy.active_start, eff_policy.active_end, eff_policy.missed_policy, eff_policy.ends_at, id],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_recurring_schedule(&self, id: &str, name: &str, enabled: bool, hour: u32, minute: u32, weekdays: &[u8], bot_ids: &[String], now_iso: &str, recurrence: &str) -> Result<ScheduleRecord> {
        self.with_transaction(|tx| Self::upsert_recurring_schedule_on(tx, id, name, enabled, hour, minute, weekdays, bot_ids, now_iso, recurrence))?;
        self.get_schedule(id)?.ok_or_else(|| anyhow::anyhow!("schedule '{id}' not found after upsert"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_recurring_schedule_with_policy(
        &self, id: &str, name: &str, enabled: bool, hour: u32, minute: u32,
        weekdays: &[u8], bot_ids: &[String], now_iso: &str, recurrence: &str, policy: &crate::models::SchedulePolicy,
    ) -> Result<ScheduleRecord> {
        self.with_transaction(|tx| Self::upsert_recurring_schedule_with_policy_on(tx, id, name, enabled, hour, minute, weekdays, bot_ids, now_iso, recurrence, policy))?;
        self.get_schedule(id)?.ok_or_else(|| anyhow::anyhow!("schedule '{id}' not found after upsert"))
    }

    pub fn set_schedule_enabled(&self, schedule_id: &str, enabled: bool, now_iso: &str) -> Result<bool> {
        if enabled {
            let clear_past_end = self.get_schedule(schedule_id)?
                .and_then(|s| s.ends_at)
                .is_some_and(|ea| {
                    chrono::DateTime::parse_from_rfc3339(now_iso).ok().is_some_and(|now| {
                        crate::recurrence::parse_ends_at(&ea, *now.offset()).is_some_and(|end| end <= now)
                    })
                });
            let changed = if clear_past_end {
                self.connect()?.execute(
                    "UPDATE schedules SET enabled=1, ends_at=NULL, consecutive_failures=0, failure_kind='', backoff_until=NULL, auto_paused_reason=NULL, failure_streak_since=NULL, updated_at=?1 WHERE id=?2",
                    params![now_iso, schedule_id],
                )?
            } else {
                self.connect()?.execute(
                    "UPDATE schedules SET enabled=1, consecutive_failures=0, failure_kind='', backoff_until=NULL, auto_paused_reason=NULL, failure_streak_since=NULL, updated_at=?1 WHERE id=?2",
                    params![now_iso, schedule_id],
                )?
            };
            Ok(changed > 0)
        } else {
            Ok(self.connect()?.execute("UPDATE schedules SET enabled=0, updated_at=?1 WHERE id=?2", params![now_iso, schedule_id])? > 0)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_schedule_failure(
        &self, schedule_id: &str, failure_kind: &str, now_iso: &str,
        streak_since: &str, consecutive_failures: u32,
        backoff_until: Option<&str>, auto_paused_reason: Option<&str>,
    ) -> Result<()> {
        if let Some(reason) = auto_paused_reason {
            self.connect()?.execute(
                "UPDATE schedules SET enabled=0, failure_kind=?1, consecutive_failures=?2, failure_streak_since=?3, backoff_until=NULL, auto_paused_reason=?4, updated_at=?5 WHERE id=?6",
                params![failure_kind, consecutive_failures as i64, streak_since, reason, now_iso, schedule_id],
            )?;
        } else {
            self.connect()?.execute(
                "UPDATE schedules SET failure_kind=?1, consecutive_failures=?2, failure_streak_since=?3, backoff_until=?4, auto_paused_reason=NULL WHERE id=?5",
                params![failure_kind, consecutive_failures as i64, streak_since, backoff_until, schedule_id],
            )?;
        }
        Ok(())
    }

    pub fn clear_schedule_failure_streak(&self, schedule_id: &str) -> Result<()> {
        self.connect()?.execute(
            "UPDATE schedules SET consecutive_failures=0, failure_kind='', backoff_until=NULL, failure_streak_since=NULL WHERE id=?1 AND (consecutive_failures!=0 OR failure_kind!='' OR backoff_until IS NOT NULL OR failure_streak_since IS NOT NULL)",
            params![schedule_id],
        )?;
        Ok(())
    }

    pub fn auto_pause_schedule(&self, schedule_id: &str, failure_kind: &str, reason: &str, now_iso: &str) -> Result<bool> {
        Ok(self.connect()?.execute(
            "UPDATE schedules SET enabled=0, failure_kind=?1, auto_paused_reason=?2, backoff_until=NULL, updated_at=?3 WHERE id=?4 AND enabled=1",
            params![failure_kind, reason, now_iso, schedule_id],
        )? > 0)
    }

    pub fn auto_resume_auth_paused_schedules_for_bot(&self, bot_id: &str, now_iso: &str) -> Result<Vec<String>> {
        let candidates: Vec<ScheduleRecord> = query_all(
            &*self.connect()?,
            "SELECT * FROM schedules WHERE enabled=0 AND failure_kind='auth_quota' AND auto_paused_reason IS NOT NULL",
            [],
            row_to_schedule_record,
        )?;
        let mut resumed = Vec::new();
        for s in candidates {
            if s.bot_ids.iter().any(|id| id == bot_id) && self.set_schedule_enabled(&s.id, true, now_iso)? {
                resumed.push(s.id);
            }
        }
        Ok(resumed)
    }

    pub fn clear_schedule_failure_streaks_for_bot(&self, bot_id: &str) -> Result<()> {
        let schedules = self.list_schedules()?;
        for s in schedules {
            if s.enabled && s.consecutive_failures > 0 && s.bot_ids.iter().any(|id| id == bot_id) {
                self.clear_schedule_failure_streak(&s.id)?;
            }
        }
        Ok(())
    }

    pub fn list_bot_metric_keys(&self, bot_id: &str) -> Result<Vec<String>> {
        let rows: Vec<(String, String)> = query_all(
            &*self.connect()?,
            "SELECT subject, payload_json FROM observations WHERE bot_id=?1 ORDER BY id DESC LIMIT 30",
            params![bot_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut keys = std::collections::BTreeSet::new();
        for (subject, raw) in rows {
            let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
            let Some(obj) = v.as_object() else { continue };
            let subj = subject.trim();
            if let Some(custom) = obj.get("custom_metrics").and_then(Value::as_array) {
                for k in custom.iter().filter_map(Value::as_str) {
                    if obj.get(k).and_then(Value::as_f64).is_some_and(f64::is_finite) {
                        keys.insert(k.to_string());
                    }
                }
            }
            for (k, val) in obj {
                if matches!(k.as_str(), "tools_available" | "attempts") { continue; }
                if val.as_f64().is_some_and(f64::is_finite) {
                    keys.insert(k.clone());
                    if !subj.is_empty() && subj != "cli" && subj != "agent_report" {
                        keys.insert(format!("{subj} · {k}"));
                    }
                }
            }
        }
        Ok(keys.into_iter().collect())
    }

    pub fn read_metric_series(&self, requests: &[(String, String)], limit_per_key: usize) -> Result<Vec<MetricSeries>> {
        let lim = limit_per_key.max(2);
        let scan = (lim * 4).max(30) as i64;
        let conn = self.connect()?;
        let mut out = Vec::with_capacity(requests.len());
        for (bot_id, metric_key) in requests {
            let rows: Vec<(String, String, String)> = query_all(
                &conn,
                "SELECT subject, observed_at, payload_json FROM observations WHERE bot_id=?1 ORDER BY id DESC LIMIT ?2",
                params![bot_id, scan],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let sep = " · ";
            let (want_subj, field_key) = metric_key.rfind(sep).map_or((None, metric_key.as_str()), |i| (Some(&metric_key[..i]), &metric_key[i + sep.len()..]));
            let mut pts = Vec::new();
            for (subj, ts, raw) in rows {
                if let Some(ws) = want_subj { if subj.trim() != ws.trim() { continue; } }
                let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue };
                if let Some(num) = v.get(field_key).and_then(Value::as_f64).filter(|n| n.is_finite()) {
                    pts.push(MetricSeriesSample { observed_at: ts, value: num });
                    if pts.len() >= lim { break; }
                }
            }
            pts.reverse();
            let latest = pts.last().map(|s| s.value);
            let prev = if pts.len() >= 2 { Some(pts[pts.len() - 2].value) } else { None };
            let updated_at = pts.last().map(|s| s.observed_at.clone());
            out.push(MetricSeries { bot_id: bot_id.clone(), metric_key: metric_key.clone(), latest, prev, updated_at, points: pts });
        }
        Ok(out)
    }

    pub fn bulk_apply_fallback_runtimes(
        &self, source_bot_id: &str, primary_cli: &str, primary_model: &str,
        fallbacks: &[crate::config::ResolvedAgentRuntime], now_iso: &str,
    ) -> Result<usize> {
        fn norm_m(m: &str) -> &str { let t = m.trim(); if t == "default" { "" } else { t } }
        let (p_cli, p_mod) = (primary_cli.trim(), norm_m(primary_model));
        if p_cli.is_empty() { return Ok(0); }
        let mut updated = 0usize;
        self.with_transaction(|tx| {
            let bots = query_all(tx, "SELECT * FROM bots ORDER BY created_at ASC, id ASC", [], row_to_bot_record)?;
            for b in bots {
                if b.id == source_bot_id { continue; }
                let Some(rt) = b.config.agent_runtime.as_ref() else { continue };
                if rt.cli_id.trim() != p_cli || norm_m(&rt.model) != p_mod { continue; }
                let mut cfg = b.config.clone();
                cfg.fallback_runtimes = fallbacks.iter()
                    .filter(|fb| !(fb.cli_id.trim() == p_cli && norm_m(&fb.model) == p_mod))
                    .cloned().collect();
                let cfg_json = encode(tx, &format!("bots.config_json:{}", b.id), serde_json::to_string(&cfg)?)?;
                tx.execute("UPDATE bots SET config_json=?1, updated_at=?2 WHERE id=?3", params![cfg_json, now_iso, b.id])?;
                updated += 1;
            }
            Ok(())
        })?;
        Ok(updated)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_chain_approval(
        &self, root_run_id: i64, parent_run_id: i64,
        parent_bot_id: &str, parent_bot_name: &str,
        child_bot_id: &str, child_bot_name: &str,
        depth: u8, reason: &str, context_json: &str, now_iso: &str,
    ) -> Result<crate::models::PendingChainApproval> {
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO pending_chain_approvals (root_run_id, parent_run_id, parent_bot_id, parent_bot_name, child_bot_id, child_bot_name, depth, reason, context_json, status, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'pending',?10)",
            params![root_run_id, parent_run_id, parent_bot_id, parent_bot_name, child_bot_id, child_bot_name, i64::from(depth), reason, context_json, now_iso],
        )?;
        let id = conn.last_insert_rowid();
        Ok(crate::models::PendingChainApproval {
            id, root_run_id, parent_run_id,
            parent_bot_id: parent_bot_id.into(), parent_bot_name: parent_bot_name.into(),
            child_bot_id: child_bot_id.into(), child_bot_name: child_bot_name.into(),
            depth, reason: reason.into(), context_json: context_json.into(),
            status: "pending".into(), created_at: now_iso.into(), decided_at: None,
        })
    }

    pub fn list_pending_chain_approvals(&self) -> Result<Vec<crate::models::PendingChainApproval>> {
        query_all(
            &*self.connect()?,
            "SELECT id, root_run_id, parent_run_id, parent_bot_id, parent_bot_name, child_bot_id, child_bot_name, depth, reason, context_json, status, created_at, decided_at FROM pending_chain_approvals WHERE status='pending' ORDER BY id DESC LIMIT 50",
            [],
            |r| Ok(crate::models::PendingChainApproval {
                id: r.get(0)?, root_run_id: r.get(1)?, parent_run_id: r.get(2)?,
                parent_bot_id: r.get(3)?, parent_bot_name: r.get(4)?,
                child_bot_id: r.get(5)?, child_bot_name: r.get(6)?,
                depth: r.get::<_, i64>(7)?.clamp(0, 255) as u8,
                reason: r.get(8)?, context_json: r.get(9)?,
                status: r.get(10)?, created_at: r.get(11)?, decided_at: r.get(12)?,
            }),
        )
    }

    pub fn get_chain_approval(&self, id: i64) -> Result<Option<crate::models::PendingChainApproval>> {
        query_opt(
            &*self.connect()?,
            "SELECT id, root_run_id, parent_run_id, parent_bot_id, parent_bot_name, child_bot_id, child_bot_name, depth, reason, context_json, status, created_at, decided_at FROM pending_chain_approvals WHERE id=?1",
            params![id],
            |r| Ok(crate::models::PendingChainApproval {
                id: r.get(0)?, root_run_id: r.get(1)?, parent_run_id: r.get(2)?,
                parent_bot_id: r.get(3)?, parent_bot_name: r.get(4)?,
                child_bot_id: r.get(5)?, child_bot_name: r.get(6)?,
                depth: r.get::<_, i64>(7)?.clamp(0, 255) as u8,
                reason: r.get(8)?, context_json: r.get(9)?,
                status: r.get(10)?, created_at: r.get(11)?, decided_at: r.get(12)?,
            }),
        )
    }

    pub fn decide_chain_approval(&self, id: i64, status: &str, decided_at: &str) -> Result<bool> {
        Ok(self.connect()?.execute(
            "UPDATE pending_chain_approvals SET status=?1, decided_at=?2 WHERE id=?3 AND status='pending'",
            params![status, decided_at, id],
        )? > 0)
    }
    pub fn delete_schedule(&self, schedule_id: &str) -> Result<bool> { Ok(self.connect()?.execute("DELETE FROM schedules WHERE id=?1", params![schedule_id])? > 0) }
    pub(crate) fn schedule_attempt_status(&self, schedule_id: &str, date: &str, bot_id: &str) -> Result<Option<String>> {
        query_opt(&*self.connect()?, "SELECT status FROM scheduled_bot_attempts WHERE schedule_id=?1 AND run_date=?2 AND bot_id=?3", params![schedule_id, date, bot_id], |r| r.get(0))
    }
    pub(crate) fn start_schedule_attempt(&self, schedule: &ScheduleRecord, date: &str, bot_id: &str) -> Result<bool> {
        Ok(self.connect()?.execute("INSERT INTO scheduled_bot_attempts (schedule_id, run_date, bot_id, status) SELECT id, ?1, ?2, 'running' FROM schedules WHERE id=?3 AND enabled=1 AND updated_at=?4 ON CONFLICT DO NOTHING", params![date, bot_id, schedule.id, schedule.updated_at])? != 0)
    }
    pub(crate) fn finish_schedule_attempt(&self, schedule_id: &str, date: &str, bot_id: &str, status: &str) -> Result<()> {
        self.connect()?.execute("UPDATE scheduled_bot_attempts SET status=?1 WHERE schedule_id=?2 AND run_date=?3 AND bot_id=?4", params![status, schedule_id, date, bot_id])?; Ok(())
    }
    pub(crate) fn finish_scheduled_occurrence(&self, schedule: &ScheduleRecord, date: &str, now: &str, status: &str) -> Result<()> {
        self.with_transaction(|tx| {
            if tx.execute("UPDATE schedules SET last_run_date=?1, last_run_at=?2, last_status=?3, enabled=CASE WHEN recurrence LIKE 'once:%' THEN 0 ELSE enabled END WHERE id=?4 AND updated_at=?5 AND enabled=1", params![date, now, status, schedule.id, schedule.updated_at])? != 0 {
                tx.execute("DELETE FROM scheduled_bot_attempts WHERE schedule_id=?1 AND run_date<?2", params![schedule.id, date])?;
            }
            Ok(())
        })
    }
    pub fn mark_schedule_run(&self, schedule_id: &str, digest_date: &str, run_at_iso: &str, status: &str) -> Result<()> {
        self.connect()?.execute("UPDATE schedules SET last_run_date=?1, last_run_at=?2, last_status=?3, updated_at=?2 WHERE id=?4", params![digest_date, run_at_iso, status, schedule_id])?; Ok(())
    }
    pub fn mark_schedule_manual_run(&self, schedule_id: &str, run_at_iso: &str, status: &str) -> Result<()> {
        self.connect()?.execute("UPDATE schedules SET last_run_at=?1, last_status=?2 WHERE id=?3", params![run_at_iso, status, schedule_id])?; Ok(())
    }

    pub fn save_observations(&self, bot_id: &str, source_id: &str, adapter: &str, raws: &[RawObservation], observed_at: &str) -> Result<Vec<Observation>> {
        if raws.is_empty() { return Ok(Vec::new()); }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let mut out = Vec::with_capacity(raws.len());
        for raw in raws {
            let fp = raw.fingerprint();
            tx.execute("INSERT INTO observations (bot_id, source_id, adapter, subject, kind, observed_at, fingerprint, payload_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", params![bot_id, source_id, adapter, raw.subject, raw.kind, observed_at, fp, serde_json::to_string(&raw.payload)?])?;
            out.push(Observation { id: tx.last_insert_rowid(), bot_id: bot_id.into(), source_id: source_id.into(), adapter: adapter.into(), subject: raw.subject.clone(), kind: raw.kind.clone(), observed_at: observed_at.into(), fingerprint: fp, payload: raw.payload.clone() });
        }
        tx.commit()?;
        Ok(out)
    }

    pub fn list_observations(&self, bot_id: &str, since: &str) -> Result<Vec<Observation>> { query_all(&*self.connect()?, "SELECT * FROM observations WHERE bot_id=?1 AND observed_at>=?2 ORDER BY observed_at ASC, id ASC", params![bot_id, since], row_to_observation) }
    pub(crate) fn observations_before(&self, first: &Observation, limit: usize) -> Result<Vec<Observation>> {
        let mut h = query_all(&*self.connect()?, "SELECT * FROM observations WHERE bot_id=?1 AND source_id=?2 AND subject=?3 AND (?4=0 OR id<?4) ORDER BY id DESC LIMIT ?5", params![first.bot_id, first.source_id, first.subject, first.id, limit as i64], row_to_observation)?;
        h.reverse();
        Ok(h)
    }
    pub fn previous_observation(&self, bot_id: &str, subject: &str, before_iso: &str) -> Result<Option<Observation>> {
        query_opt(&*self.connect()?, "SELECT * FROM observations WHERE bot_id=?1 AND subject=?2 AND observed_at<?3 ORDER BY observed_at DESC, id DESC LIMIT 1", params![bot_id, subject, before_iso], row_to_observation)
    }

    pub fn upsert_findings(&self, findings: &[Finding]) -> Result<()> {
        if findings.is_empty() { return Ok(()); }
        self.with_transaction(|tx| {
            for f in findings {
                tx.execute(
                    "INSERT INTO findings (id, bot_id, kind, subject, severity, title, summary, url, attributes_json, confidence, provenance, state, fingerprint, first_seen_at, last_seen_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
                     ON CONFLICT(id) DO UPDATE SET severity=excluded.severity, title=excluded.title, summary=excluded.summary, url=excluded.url, attributes_json=excluded.attributes_json, confidence=excluded.confidence, provenance=excluded.provenance, fingerprint=excluded.fingerprint, last_seen_at=excluded.last_seen_at",
                    params![f.id, f.bot_id, f.kind, f.subject, f.severity.as_str(), f.title, f.summary, f.url, serde_json::to_string(&f.attributes)?, f.confidence as f64, f.provenance.as_str(), f.state, f.fingerprint, f.first_seen_at, f.last_seen_at],
                )?;
            }
            Ok(())
        })
    }

    pub fn list_findings(&self, bot_id: &str, limit: usize) -> Result<Vec<Finding>> { query_all(&*self.connect()?, "SELECT * FROM findings WHERE bot_id=?1 ORDER BY last_seen_at DESC LIMIT ?2", params![bot_id, limit as i64], row_to_finding) }
    pub fn set_finding_state(&self, finding_id: &str, state: &str) -> Result<bool> { Ok(self.connect()?.execute("UPDATE findings SET state=?1 WHERE id=?2", params![state, finding_id])? > 0) }
    pub fn finding_delivery_seen(&self, finding_id: &str, channel: &str, fingerprint: &str) -> Result<bool> {
        Ok(query_opt(&*self.connect()?, "SELECT 1 FROM finding_deliveries WHERE finding_id=?1 AND channel=?2 AND fingerprint=?3", params![finding_id, channel, fingerprint], |r| r.get::<_, i64>(0))?.is_some())
    }
    pub fn latest_finding_delivery_at(&self, finding_id: &str, channel: &str) -> Result<Option<chrono::DateTime<chrono::FixedOffset>>> {
        let rows = query_all(&*self.connect()?, "SELECT sent_at FROM finding_deliveries WHERE finding_id=?1 AND channel=?2 ORDER BY sent_at DESC LIMIT 20", params![finding_id, channel], |r| r.get::<_, String>(0))?;
        Ok(rows.into_iter().filter_map(|raw| chrono::DateTime::parse_from_rfc3339(raw.trim()).ok()).max_by_key(|dt| dt.timestamp()))
    }
    pub fn record_finding_delivery(&self, finding_id: &str, channel: &str, fingerprint: &str, sent_at: &str) -> Result<()> {
        self.connect()?.execute("INSERT OR REPLACE INTO finding_deliveries (finding_id, channel, fingerprint, sent_at) VALUES (?1,?2,?3,?4)", params![finding_id, channel, fingerprint, sent_at])?; Ok(())
    }

    pub fn source_next_attempt(&self, bot_id: &str, source_id: &str) -> Result<Option<String>> {
        Ok(query_opt(&*self.connect()?, "SELECT next_attempt_at FROM source_health WHERE bot_id=?1 AND source_id=?2", params![bot_id, source_id], |r| r.get::<_, Option<String>>(0))?.flatten())
    }
    pub fn mark_source_ok(&self, bot_id: &str, source_id: &str, now_iso: &str) -> Result<()> {
        self.connect()?.execute("INSERT INTO source_health (bot_id, source_id, consecutive_fails, next_attempt_at, last_error, updated_at) VALUES (?1,?2,0,NULL,NULL,?3) ON CONFLICT(bot_id, source_id) DO UPDATE SET consecutive_fails=0, next_attempt_at=NULL, last_error=NULL, updated_at=excluded.updated_at", params![bot_id, source_id, now_iso])?; Ok(())
    }
    pub fn mark_source_failed(&self, bot_id: &str, source_id: &str, error: &str, now_iso: &str, now: chrono::DateTime<chrono::FixedOffset>, every_seconds: u64) -> Result<u64> {
        let conn = self.connect()?;
        let prev = query_opt(&conn, "SELECT consecutive_fails FROM source_health WHERE bot_id=?1 AND source_id=?2", params![bot_id, source_id], |r| r.get::<_, i64>(0))?.unwrap_or(0);
        // INV-DB-06: Kani-verified safe backoff shift.
        let fails = prev.max(0).saturating_add(1);
        let delay = (every_seconds.clamp(60, 86_400) as i64).saturating_mul(1i64 << (fails.min(6) as u32)).min(3600);
        let next = format_local_sec(now + chrono::Duration::seconds(delay));
        conn.execute("INSERT INTO source_health (bot_id, source_id, consecutive_fails, next_attempt_at, last_error, updated_at) VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(bot_id, source_id) DO UPDATE SET consecutive_fails=excluded.consecutive_fails, next_attempt_at=excluded.next_attempt_at, last_error=excluded.last_error, updated_at=excluded.updated_at", params![bot_id, source_id, fails, next, error, now_iso])?;
        Ok(delay as u64)
    }

    pub fn prune_observations(&self, older_than_iso: &str) -> Result<usize> { Ok(self.connect()?.execute("DELETE FROM observations WHERE observed_at < ?1", params![older_than_iso])?) }

    pub fn prune_bot_runs_older_than(&self, older_than_iso: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let affected = query_all(&tx, "SELECT DISTINCT bot_id FROM bot_runs WHERE starred=0 AND finished_at<?1 AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)", params![older_than_iso], |r| r.get::<_, String>(0))?;
        if affected.is_empty() { return Ok(0); }
        let sessions = collect_pi_paths(&tx, "SELECT pi_session_path FROM bot_runs WHERE starred=0 AND finished_at<?1 AND pi_session_path IS NOT NULL AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)", params![older_than_iso])?;
        let changed = tx.execute("DELETE FROM bot_runs WHERE starred=0 AND finished_at<?1 AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)", params![older_than_iso])?;
        if changed > 0 { for bid in &affected { Self::sync_bot_last_run_from_history(&tx, bid)?; } }
        tx.commit()?;
        if changed > 0 { remove_pi_session_files(sessions); }
        Ok(changed)
    }

    pub fn prune_findings_older_than(&self, older_than_iso: &str) -> Result<usize> {
        self.with_transaction(|tx| {
            tx.execute("DELETE FROM finding_deliveries WHERE finding_id IN (SELECT id FROM findings WHERE last_seen_at < ?1)", params![older_than_iso])?;
            Ok(tx.execute("DELETE FROM findings WHERE last_seen_at < ?1", params![older_than_iso])?)
        })
    }

    /// INV-DB-04: preserve active finding's current fingerprint delivery row.
    pub fn prune_deliveries_older_than(&self, older_than_iso: &str) -> Result<usize> {
        self.with_transaction(|tx| {
            let a = tx.execute("DELETE FROM finding_deliveries WHERE sent_at < ?1 AND NOT EXISTS (SELECT 1 FROM findings f WHERE f.id = finding_deliveries.finding_id AND f.fingerprint = finding_deliveries.fingerprint AND f.last_seen_at >= ?1)", params![older_than_iso])?;
            let b = tx.execute("DELETE FROM deliveries WHERE sent_at < ?1", params![older_than_iso])?;
            Ok(a + b)
        })
    }

    pub fn prune_runs_to_db_budget(&self, max_db_bytes: u64) -> Result<usize> {
        if max_db_bytes == 0 { return Ok(0); }
        self.connect()?.execute_batch("PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(TRUNCATE);")?;
        let mut stats = self.storage_stats()?;
        if stats.db_bytes <= max_db_bytes { return Ok(0); }
        let mut total_deleted = 0usize;
        for _ in 0..3 {
            let target = (stats.db_bytes.saturating_sub(max_db_bytes) / 2).max(1);
            let (deleted, sessions) = {
                let mut conn = self.connect()?;
                let tx = conn.transaction()?;
                let cands = query_all(&tx, "SELECT id, bot_id, pi_session_path, length(digest_json)+length(slim_json)+length(digest_search) FROM bot_runs WHERE starred=0 AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id) ORDER BY id ASC", [], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, i64>(3)?.max(0) as u64))
                })?;
                if cands.is_empty() { break; }
                let (mut ids, mut bots, mut sessions, mut acc) = (Vec::new(), HashSet::new(), Vec::new(), 0u64);
                for (id, bid, pi_col, bytes) in cands {
                    ids.push(id); bots.insert(bid);
                    if let Some(raw) = pi_col { sessions.extend(raw.lines().filter(|s| !s.is_empty()).map(PathBuf::from)); }
                    acc = acc.saturating_add(bytes.max(512));
                    if acc >= target && ids.len() >= 64 { break; }
                }
                let mut changed = 0usize;
                { let mut del = tx.prepare_cached("DELETE FROM bot_runs WHERE id = ?1")?; for id in &ids { changed += del.execute(params![id])?; } }
                if changed > 0 { for bid in &bots { Self::sync_bot_last_run_from_history(&tx, bid)?; } }
                tx.commit()?;
                (changed, sessions)
            };
            if deleted == 0 { break; }
            remove_pi_session_files(sessions);
            total_deleted += deleted;
            self.connect()?.execute_batch("PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(TRUNCATE);")?;
            stats = self.storage_stats()?;
            if stats.db_bytes <= max_db_bytes { break; }
        }
        Ok(total_deleted)
    }
}

pub fn is_runnable_bot_type(raw: &str) -> bool { matches!(raw.trim(), "cli_task" | "agent_task") }

fn json_err(e: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
}

fn row_to_bot_record(r: &Row<'_>) -> rusqlite::Result<BotRecord> {
    let id: String = r.get("id")?;
    let config = serde_json::from_str(&decode(&format!("bots.config_json:{id}"), r.get("config_json")?)?).map_err(json_err)?;
    let spec = r.get::<_, Option<String>>("spec_json")?
        .map(|raw| decode(&format!("bots.spec_json:{id}"), raw)).transpose()?
        .map(|s| serde_json::from_str(&s).map_err(json_err)).transpose()?;
    Ok(BotRecord {
        bot_type: r.get::<_, String>("bot_type")?.trim().to_string(), id, name: r.get("name")?,
        description: r.get("description")?, enabled: r.get::<_, i32>("enabled")? != 0, config, spec,
        created_at: r.get("created_at")?, updated_at: r.get("updated_at")?, last_run_at: r.get("last_run_at")?,
        last_status: r.get("last_status")?, last_focus_count: r.get("last_focus_count")?,
        last_secondary_count: r.get("last_secondary_count")?, last_error: r.get("last_error")?,
    })
}

fn row_to_observation(r: &Row<'_>) -> rusqlite::Result<Observation> {
    Ok(Observation {
        id: r.get("id")?, bot_id: r.get("bot_id")?, source_id: r.get("source_id")?, adapter: r.get("adapter")?,
        subject: r.get("subject")?, kind: r.get("kind")?, observed_at: r.get("observed_at")?, fingerprint: r.get("fingerprint")?,
        payload: serde_json::from_str(&r.get::<_, String>("payload_json")?).unwrap_or(Value::Null),
    })
}

fn row_to_finding(r: &Row<'_>) -> rusqlite::Result<Finding> {
    Ok(Finding {
        id: r.get("id")?, bot_id: r.get("bot_id")?, kind: r.get("kind")?, subject: r.get("subject")?,
        severity: Severity::parse(&r.get::<_, String>("severity")?), title: r.get("title")?, summary: r.get("summary")?,
        url: r.get("url")?, attributes: serde_json::from_str(&r.get::<_, String>("attributes_json")?).unwrap_or(Value::Null),
        confidence: r.get::<_, f64>("confidence")? as f32, provenance: Provenance::parse(&r.get::<_, String>("provenance")?),
        state: r.get("state")?, fingerprint: r.get("fingerprint")?, first_seen_at: r.get("first_seen_at")?, last_seen_at: r.get("last_seen_at")?,
    })
}

fn parse_run_output(raw_json: &str, focus_count: usize) -> BotRunOutput {
    serde_json::from_str(raw_json).unwrap_or_else(|_| BotRunOutput {
        kind: "unknown".into(), title: "运行结果".into(), summary: String::new(),
        item_count: focus_count, markdown: String::new(), payload: Value::Null,
    })
}

fn row_to_bot_run_record(r: &Row<'_>) -> rusqlite::Result<BotRunRecord> { row_to_bot_run_record_with_col(r, "digest_json") }

fn row_to_bot_run_record_with_col(r: &Row<'_>, col: &str) -> rusqlite::Result<BotRunRecord> {
    let focus_count = r.get::<_, i64>("focus_count")? as usize;
    Ok(BotRunRecord {
        id: r.get("id")?, bot_id: r.get("bot_id")?, schedule_id: r.get("schedule_id")?, trigger_type: r.get("trigger_type")?,
        started_at: r.get("started_at")?, finished_at: r.get("finished_at")?, status: r.get("status")?,
        digest_date: r.get("digest_date")?, window_start: r.get("window_start")?, window_end: r.get("window_end")?,
        focus_count, secondary_count: r.get::<_, i64>("secondary_count")? as usize,
        all_sources_failed: r.get::<_, i32>("all_sources_failed")? != 0,
        output: parse_run_output(&r.get::<_, String>(col)?, focus_count),
        deliveries: serde_json::from_str(&r.get::<_, String>("deliveries_json")?).unwrap_or_default(),
        error: r.get("error")?, parent_run_id: r.get("parent_run_id").ok().flatten(),
        parent_bot_id: r.get("parent_bot_id").ok().flatten(), root_run_id: r.get("root_run_id").ok().flatten(),
        chain_depth: r.get::<_, Option<i64>>("chain_depth").ok().flatten().unwrap_or(0).max(0) as u8,
    })
}

fn row_to_run_index_record(r: &Row<'_>) -> rusqlite::Result<RunIndexRecord> {
    Ok(RunIndexRecord {
        id: r.get(0)?, bot_id: r.get(1)?, status: r.get(2)?, trigger_type: r.get(3)?, finished_at: r.get(4)?,
        read: r.get(5)?, starred: r.get(6)?, summary: r.get(7)?, focus_count: r.get(8)?,
    })
}

fn row_to_schedule_record(r: &Row<'_>) -> rusqlite::Result<ScheduleRecord> {
    Ok(ScheduleRecord {
        recurrence: r.get("recurrence")?, id: r.get("id")?, name: r.get("name")?,
        enabled: r.get::<_, i32>("enabled")? != 0,
        hour: r.get::<_, i64>("hour")?.clamp(0, 23) as u32,
        minute: r.get::<_, i64>("minute")?.clamp(0, 59) as u32,
        weekdays: serde_json::from_str(&r.get::<_, String>("weekdays_json")?).unwrap_or_else(|_| vec![1, 2, 3, 4, 5, 6, 7]),
        bot_ids: serde_json::from_str(&r.get::<_, String>("bot_ids_json")?).unwrap_or_default(),
        last_run_date: r.get("last_run_date")?, last_run_at: r.get("last_run_at")?, last_status: r.get("last_status")?,
        next_run_at: String::new(), created_at: r.get("created_at")?, updated_at: r.get("updated_at")?,
        active_start: r.get("active_start")?, active_end: r.get("active_end")?,
        missed_policy: r.get::<_, String>("missed_policy")?,
        ends_at: r.get("ends_at")?,
        consecutive_failures: r.get::<_, i64>("consecutive_failures")?.max(0) as u32,
        failure_kind: r.get::<_, String>("failure_kind")?,
        backoff_until: r.get("backoff_until")?,
        auto_paused_reason: r.get("auto_paused_reason")?,
        failure_streak_since: r.get("failure_streak_since")?,
    })
}

fn slim_output(output: &BotRunOutput) -> BotRunOutput {
    let mut out = output.clone();
    out.markdown.clear();
    if !out.payload.is_object() { out.payload = serde_json::json!({}); }
    if let Some(root) = out.payload.as_object_mut() {
        if let Some(obs) = root.get_mut("observations").and_then(Value::as_array_mut) {
            for o in obs {
                if let Some(p) = o.get_mut("payload").and_then(Value::as_object_mut) {
                    for k in ["stdout", "stderr", "text", "raw"] { p.remove(k); }
                }
            }
        }
        root.insert("_slim".into(), Value::Bool(true));
    }
    out
}

fn slim_digest_json(raw_json: &str) -> String { serde_json::to_string(&slim_output(&parse_run_output(raw_json, 0))).unwrap_or_default() }

fn collect_json_text(value: &Value, out: &mut String) {
    if out.len() >= MAX_DIGEST_SEARCH_BYTES { return; }
    match value {
        Value::String(s) => {
            let rem = MAX_DIGEST_SEARCH_BYTES.saturating_sub(out.len());
            if s.len() <= rem { out.push_str(s); if out.len() < MAX_DIGEST_SEARCH_BYTES { out.push('\n'); } }
            else { let mut end = rem; while end > 0 && !s.is_char_boundary(end) { end -= 1; } out.push_str(&s[..end]); }
        }
        Value::Array(items) => for i in items { if out.len() >= MAX_DIGEST_SEARCH_BYTES { break; } collect_json_text(i, out); },
        Value::Object(map) => for (k, v) in map {
            if out.len() >= MAX_DIGEST_SEARCH_BYTES { break; }
            if !matches!(k.as_str(), "fingerprint" | "session" | "tool_events" | "next_memory" | "_slim") { collect_json_text(v, out); }
        },
        _ => {}
    }
}

fn digest_search_text(raw_json: &str) -> String {
    serde_json::from_str::<Value>(raw_json).ok().map(|v| { let mut out = String::new(); collect_json_text(&v, &mut out); out }).unwrap_or_default()
}

fn digest_search_for_output(output: &BotRunOutput) -> String {
    let mut out = String::new();
    for s in [&output.title, &output.summary] { if !s.is_empty() { collect_json_text(&Value::String(s.clone()), &mut out); } }
    collect_json_text(&output.payload, &mut out);
    if !output.markdown.is_empty() { collect_json_text(&Value::String(output.markdown.clone()), &mut out); }
    out
}

fn collect_pi_paths(conn: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<PathBuf>> {
    Ok(query_all(conn, sql, p, |r| r.get::<_, String>(0))?
        .into_iter().flat_map(|raw| raw.lines().filter(|s| !s.is_empty()).map(PathBuf::from).collect::<Vec<_>>()).collect())
}

fn remove_pi_session_files(paths: Vec<PathBuf>) { for p in paths { crate::agent_cli::remove_pi_session_file(&p); } }

pub fn prune_companion_dirs(paths: &RuntimePaths, older_than_date: &str) -> usize { prune_companion_dirs_preserving(None, paths, older_than_date) }

/// INV-DB-01: preserve date-named companion artifacts referenced by surviving DB runs.
pub fn prune_companion_dirs_preserving(db: Option<&Database>, paths: &RuntimePaths, older_than_date: &str) -> usize {
    let preserved: HashSet<(String, String)> = db.and_then(|d| {
        query_all(&*d.connect().ok()?, "SELECT DISTINCT bot_id, digest_date FROM bot_runs WHERE digest_date < ?1", params![older_than_date], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).ok()
    }).map(|v| v.into_iter().collect()).unwrap_or_default();
    let mut removed = 0usize;
    let mut sweep = |root: &Path, is_dir: bool| {
        for bot in std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let Some(bid) = bot.file_name().and_then(|n| n.to_str()) else { continue };
            for entry in std::fs::read_dir(&bot).into_iter().flatten().flatten().map(|e| e.path()) {
                let valid = if is_dir { entry.is_dir() } else { entry.is_file() && entry.extension().and_then(|e| e.to_str()) == Some("md") };
                if !valid { continue; }
                let key = if is_dir { entry.file_name() } else { entry.file_stem() }.and_then(|s| s.to_str());
                if key.is_some_and(|d| validate_date_str(d).is_ok() && d < older_than_date && !preserved.contains(&(bid.into(), d.into()))) {
                    let ok = if is_dir { std::fs::remove_dir_all(&entry) } else { std::fs::remove_file(&entry) };
                    if ok.is_ok() { removed += 1; }
                }
            }
        }
    };
    sweep(&paths.data_dir.join("runs"), true);
    sweep(&paths.reports_dir, false);
    removed
}

pub fn run_storage_maintenance(db: &Database, paths: &RuntimePaths, settings: &AppSettings, full_vacuum: bool) -> Result<MaintenanceReport> {
    let (before, now) = (db.storage_stats()?, local_now());
    let mut pruned_runs = 0usize;
    if settings.max_runs_per_bot > 0 { for bot in db.list_bots()? { pruned_runs += db.prune_bot_runs(&bot.id, settings.max_runs_per_bot)?; } }
    let obs_days = if settings.retention_days > 0 { settings.retention_days } else { FALLBACK_OBSERVATION_RETENTION_DAYS };
    let pruned_observations = db.prune_observations(&format_local_sec(now - chrono::Duration::days(i64::from(obs_days))))?;
    let (mut pruned_findings, mut pruned_deliveries, mut pruned_files) = (0, 0, 0);
    if settings.retention_days > 0 {
        let cutoff_dt = now - chrono::Duration::days(i64::from(settings.retention_days));
        let (cutoff_iso, cutoff_date) = (format_local_sec(cutoff_dt), local_today_str(cutoff_dt));
        pruned_runs += db.prune_bot_runs_older_than(&cutoff_iso)?;
        pruned_findings = db.prune_findings_older_than(&cutoff_iso)?;
        pruned_deliveries = db.prune_deliveries_older_than(&cutoff_iso)?;
        pruned_files = prune_companion_dirs_preserving(Some(db), paths, &cutoff_date);
    }
    if settings.max_db_size_mb > 0 { pruned_runs += db.prune_runs_to_db_budget(u64::from(settings.max_db_size_mb) * 1024 * 1024)?; }
    let after = if full_vacuum { db.compact_storage()? } else { db.maintenance_checkpoint()?; db.storage_stats()? };
    Ok(MaintenanceReport { pruned_runs, pruned_observations, pruned_findings, pruned_deliveries, pruned_files, before, after })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn open_caches_initialized_identity_and_reinitializes_after_recreate() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("cache.db");
        let db1 = Database::open(&path)?;
        db1.maintenance_checkpoint()?;

        // Second open on the same file reuses the cached shared connection.
        let db2 = Database::open(&path)?;
        assert!(Arc::ptr_eq(&db1.conn, &db2.conn));
        assert!(db2.list_bots()?.is_empty());

        // Deleting and recreating the DB at the same path opens a fresh connection and re-initializes schema.
        std::fs::remove_file(&path)?;
        let db3 = Database::open(&path)?;
        assert!(!Arc::ptr_eq(&db1.conn, &db3.conn));
        assert!(db3.list_bots()?.is_empty());
        Ok(())
    }

    #[test]
    fn slim_latest_runs_strips_bulky_text_and_keeps_findings() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("slim.db"))?;
        db.upsert_bot(
            "b1",
            "Bot 1",
            "",
            "cli_task",
            true,
            &BotConfig::default(),
            "2026-12-17T10:00:00+08:00",
        )?;
        let bulky = "line\n".repeat(500);
        let output = BotRunOutput {
            kind: "observation".into(),
            title: "t".into(),
            summary: "ok".into(),
            item_count: 1,
            markdown: bulky.clone(),
            payload: json!({
                "findings": [{"id": "f1", "title": "High alert", "severity": "high"}],
                "observations": [{
                    "subject": "cli",
                    "kind": "cli",
                    "payload": {
                        "exit_code": 0,
                        "stdout": bulky,
                        "stderr": "diag",
                        "delta": "changed"
                    }
                }]
            }),
        };
        db.save_bot_run(
            "b1",
            None,
            "manual",
            "2026-12-17T10:00:00+08:00",
            "2026-12-17T10:00:01+08:00",
            "ok",
            "2026-12-17",
            "",
            "",
            1,
            0,
            false,
            &output,
            &[],
            None,
        )?;
        let slim = db.get_latest_bot_runs_slim_map()?;
        let rec = &slim["b1"];
        assert!(rec.output.markdown.is_empty());
        assert_eq!(rec.output.payload["_slim"], json!(true));
        assert_eq!(rec.output.payload["findings"][0]["id"], "f1");
        let obs_p = &rec.output.payload["observations"][0]["payload"];
        assert!(obs_p.get("stdout").is_none());
        assert!(obs_p.get("stderr").is_none());
        assert_eq!(obs_p["delta"], "changed");
        Ok(())
    }

    #[test]
    fn pi_session_files_are_cleaned_on_delete_prune_clear_bot_delete_and_orphan_sweep() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let data_dir = tmp.path().join("data");
        std::fs::create_dir_all(&data_dir)?;
        let db = Database::open(data_dir.join("faro.db"))?;
        let sess_dir = crate::agent_cli::pi_sessions_dir(&data_dir);
        let legacy_dir = data_dir.join("runs/b1/2026-12-18");
        std::fs::create_dir_all(&sess_dir)?;
        std::fs::create_dir_all(&legacy_dir)?;

        for bot_id in ["b1", "b2"] {
            db.upsert_bot(
                bot_id,
                bot_id,
                "",
                "agent_task",
                true,
                &BotConfig::default(),
                "2026-12-18T10:00:00+08:00",
            )?;
        }

        let make_run = |bot_id: &str, path: &Path| -> Result<i64> {
            std::fs::write(path, "{}\n")?;
            let output = BotRunOutput {
                kind: "observation".into(),
                title: "t".into(),
                summary: "ok".into(),
                item_count: 1,
                markdown: "ok".into(),
                payload: json!({
                    "observations": [{
                        "subject": "agent_report",
                        "kind": "agent_text",
                        "payload": {
                            "text": "ok",
                            "session": {
                                "cli_id": "pi",
                                "session_id": path.to_string_lossy(),
                                "cwd": data_dir.to_string_lossy(),
                                "model": "p/m"
                            }
                        }
                    }]
                }),
            };
            db.save_bot_run(
                bot_id,
                None,
                "manual",
                "2026-12-18T10:00:00+08:00",
                "2026-12-18T10:00:01+08:00",
                "ok",
                "2026-12-18",
                "",
                "",
                0,
                0,
                false,
                &output,
                &[],
                None,
            )
        };

        let f_del = sess_dir.join("pi-session-00000001.jsonl");
        let f_prune_old = sess_dir.join("pi-session-00000002.jsonl");
        let f_prune_star = sess_dir.join("pi-session-00000003.jsonl");
        let f_keep_latest = sess_dir.join("pi-session-00000004.jsonl");
        let f_bot2 = sess_dir.join("pi-session-00000005.jsonl");

        let r_del = make_run("b1", &f_del)?;
        let _r_old = make_run("b1", &f_prune_old)?;
        let r_star = make_run("b1", &f_prune_star)?;
        db.mark_run("b1", r_star, None, Some(true))?;
        let _r_latest = make_run("b1", &f_keep_latest)?;
        let _r_b2 = make_run("b2", &f_bot2)?;

        assert!(db.delete_bot_run("b1", r_del)?);
        assert!(!f_del.exists());

        assert_eq!(db.prune_bot_runs("b1", 1)?, 1);
        assert!(!f_prune_old.exists());
        assert!(f_prune_star.exists());
        assert!(f_keep_latest.exists());

        assert_eq!(db.clear_bot_runs("b1")?, 2);
        assert!(!f_prune_star.exists());
        assert!(!f_keep_latest.exists());
        assert!(f_bot2.exists());

        let orphan_new = sess_dir.join("pi-session-deadbeef.jsonl");
        let orphan_legacy = legacy_dir.join("pi-session-cafebabe.jsonl");
        let unrelated = sess_dir.join("notes.jsonl");
        std::fs::write(&orphan_new, "{}\n")?;
        std::fs::write(&orphan_legacy, "{}\n")?;
        std::fs::write(&unrelated, "keep\n")?;

        let swept = crate::agent_cli::cleanup_orphaned_pi_sessions(
            &db,
            &data_dir,
            std::time::Duration::ZERO,
        )?;
        assert_eq!(swept, 2);
        assert!(!orphan_new.exists());
        assert!(!orphan_legacy.exists());
        assert!(unrelated.exists());
        assert!(f_bot2.exists());

        assert!(db.delete_bot("b2", "2026-12-18T10:05:00+08:00")?);
        assert!(!f_bot2.exists());
        Ok(())
    }

    #[test]
    fn legacy_bot_runs_migrate_slim_projection_and_fts_index() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("legacy.db");
        {
            let conn = Connection::open(&path)?;
            conn.execute_batch(
                "CREATE TABLE bots (
                   id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
                   bot_type TEXT NOT NULL DEFAULT 'agent_task', enabled INTEGER NOT NULL DEFAULT 1,
                   config_json TEXT NOT NULL DEFAULT '{}', created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                   last_run_at TEXT, last_status TEXT, last_focus_count INTEGER NOT NULL DEFAULT 0,
                   last_secondary_count INTEGER NOT NULL DEFAULT 0, last_error TEXT
                 );
                 CREATE TABLE bot_runs (
                   id INTEGER PRIMARY KEY AUTOINCREMENT,
                   bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                   schedule_id TEXT, trigger_type TEXT NOT NULL, started_at TEXT NOT NULL,
                   finished_at TEXT NOT NULL, status TEXT NOT NULL, digest_date TEXT NOT NULL,
                   window_start TEXT NOT NULL, window_end TEXT NOT NULL,
                   focus_count INTEGER NOT NULL DEFAULT 0, secondary_count INTEGER NOT NULL DEFAULT 0,
                   all_sources_failed INTEGER NOT NULL DEFAULT 0, digest_json TEXT NOT NULL,
                   deliveries_json TEXT NOT NULL DEFAULT '[]', error TEXT
                 );",
            )?;
            conn.execute(
                "INSERT INTO bots(id,name,created_at,updated_at) VALUES('b1','Legacy Bot','a','b')",
                [],
            )?;
            let digest = json!({
                "kind": "observation",
                "title": "t",
                "summary": "legacy summary",
                "item_count": 0,
                "markdown": "# long report body",
                "payload": {
                    "observations": [{
                        "payload": { "stdout": "bulky output", "delta": "keep me" }
                    }]
                }
            })
            .to_string();
            conn.execute(
                "INSERT INTO bot_runs(bot_id,trigger_type,started_at,finished_at,status,digest_date,window_start,window_end,digest_json)
                 VALUES('b1','manual','s','f','ok','d','s','f',?)",
                params![digest],
            )?;
        }
        let db = Database::open(&path)?;
        let slim = db.get_latest_bot_runs_slim_map()?;
        let record = &slim["b1"];
        assert!(record.output.markdown.is_empty());
        assert_eq!(
            record.output.payload["observations"][0]["payload"]["delta"],
            json!("keep me")
        );
        assert!(record.output.payload["observations"][0]["payload"]
            .get("stdout")
            .is_none());
        let hits = db.run_index("legacy summary")?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].bot_id, "b1");
        Ok(())
    }

    #[test]
    fn fts_uses_external_content_migrates_old_table_and_cleans_on_delete_bot() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("fts_migrate.db");
        {
            // Simulate a DB created by commit 314e15e with standalone (non-external-content) bot_runs_fts.
            let conn = Connection::open(&path)?;
            conn.execute_batch(
                "CREATE TABLE bots (
                   id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
                   bot_type TEXT NOT NULL DEFAULT 'agent_task', enabled INTEGER NOT NULL DEFAULT 1,
                   config_json TEXT NOT NULL DEFAULT '{}', spec_json TEXT,
                   created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                   last_run_at TEXT, last_status TEXT, last_focus_count INTEGER NOT NULL DEFAULT 0,
                   last_secondary_count INTEGER NOT NULL DEFAULT 0, last_error TEXT
                 );
                 CREATE TABLE bot_runs (
                   id INTEGER PRIMARY KEY AUTOINCREMENT,
                   bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
                   schedule_id TEXT, trigger_type TEXT NOT NULL, started_at TEXT NOT NULL,
                   finished_at TEXT NOT NULL, status TEXT NOT NULL, digest_date TEXT NOT NULL,
                   window_start TEXT NOT NULL, window_end TEXT NOT NULL,
                   focus_count INTEGER NOT NULL DEFAULT 0, secondary_count INTEGER NOT NULL DEFAULT 0,
                   all_sources_failed INTEGER NOT NULL DEFAULT 0, digest_json TEXT NOT NULL,
                   slim_json TEXT NOT NULL DEFAULT '', digest_search TEXT NOT NULL DEFAULT '',
                   deliveries_json TEXT NOT NULL DEFAULT '[]', error TEXT,
                   is_read INTEGER NOT NULL DEFAULT 0, starred INTEGER NOT NULL DEFAULT 0,
                   excerpt TEXT NOT NULL DEFAULT '',
                   parent_run_id INTEGER, parent_bot_id TEXT, root_run_id INTEGER,
                   chain_depth INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE VIRTUAL TABLE bot_runs_fts USING fts5(
                   excerpt, error, finished_at, digest_search, tokenize='trigram'
                 );
                 INSERT INTO bots(id,name,created_at,updated_at) VALUES('b1','Bot One','a','b');
                 INSERT INTO bot_runs(bot_id,trigger_type,started_at,finished_at,status,digest_date,window_start,window_end,digest_json,digest_search,excerpt)
                   VALUES('b1','manual','s','f','ok','d','s','f','{}','unique_migrated_token','unique_migrated_token');
                 INSERT INTO bot_runs_fts(rowid, excerpt, error, finished_at, digest_search)
                   VALUES(1,'unique_migrated_token','','f','unique_migrated_token');",
            )?;
        }
        let db = Database::open(&path)?;
        let fts_sql: String = db.connect()?.query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'bot_runs_fts'",
            [],
            |r| r.get(0),
        )?;
        assert!(fts_sql.to_ascii_lowercase().contains("content='bot_runs'"));
        assert_eq!(db.run_index("unique_migrated_token")?.len(), 1);

        // Save one run with error=None and one with error=Some(...), then delete bot.
        let out_ok = BotRunOutput {
            kind: "observation".into(),
            title: "ok".into(),
            summary: "alpha_ok_token".into(),
            item_count: 0,
            markdown: "alpha_ok_token".into(),
            payload: Value::Null,
        };
        let out_err = BotRunOutput {
            kind: "observation".into(),
            title: "err".into(),
            summary: "beta_err_token".into(),
            item_count: 0,
            markdown: "beta_err_token".into(),
            payload: Value::Null,
        };
        db.save_bot_run(
            "b1",
            None,
            "manual",
            "s",
            "f",
            "ok",
            "d",
            "",
            "",
            0,
            0,
            false,
            &out_ok,
            &[],
            None,
        )?;
        db.save_bot_run(
            "b1",
            None,
            "manual",
            "s",
            "f",
            "failed",
            "d",
            "",
            "",
            0,
            0,
            false,
            &out_err,
            &[],
            Some("gamma_failure_msg"),
        )?;
        assert_eq!(db.run_index("alpha_ok_token")?.len(), 1);
        assert_eq!(db.run_index("gamma_failure_msg")?.len(), 1);
        db.connect()?.execute(
            "INSERT INTO bot_runs_fts(bot_runs_fts) VALUES('integrity-check')",
            [],
        )?;

        assert!(db.delete_bot("b1", "2026-12-19T00:00:00+08:00")?);
        let fts_remaining: i64 = db
            .connect()?
            .query_row("SELECT COUNT(*) FROM bot_runs_fts", [], |r| r.get(0))?;
        assert_eq!(fts_remaining, 0);
        assert!(db.run_index("unique_migrated_token")?.is_empty());
        assert!(db.run_index("alpha_ok_token")?.is_empty());
        assert!(db.run_index("gamma_failure_msg")?.is_empty());
        db.connect()?.execute(
            "INSERT INTO bot_runs_fts(bot_runs_fts) VALUES('integrity-check')",
            [],
        )?;
        Ok(())
    }

    #[test]
    fn overview_stats_aggregates_all_runs_beyond_run_index_limit() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("overview.db"))?;
        let now = "2026-12-20T00:00:00+08:00";
        for bot_id in ["quiet_bot", "noisy_bot"] {
            db.upsert_bot(
                bot_id,
                bot_id,
                "",
                "cli_task",
                true,
                &BotConfig::default(),
                now,
            )?;
        }

        let insert_runs = |bot_id: &str, count: usize, finished_at: &str, status: &str, is_read: i32| -> Result<()> {
            let mut conn = db.connect()?;
            let tx = conn.transaction()?;
            let mut stmt = tx.prepare(
                "INSERT INTO bot_runs(
                   bot_id, trigger_type, started_at, finished_at, status,
                   digest_date, window_start, window_end, focus_count, digest_json, is_read
                 ) VALUES (?, 'schedule', ?, ?, ?, '2026-12-20', ?, ?, 2, '{}', ?)",
            )?;
            for _ in 0..count {
                stmt.execute(params![bot_id, finished_at, finished_at, status, finished_at, finished_at, is_read])?;
            }
            drop(stmt);
            tx.commit()?;
            Ok(())
        };

        // Older run for quiet_bot gets pushed outside the global top-1000 run_index slice.
        insert_runs("quiet_bot", 1, "2026-12-10T09:00:00+08:00", "partial", 0)?;
        // 1050 runs for noisy_bot exceed RUN_INDEX_LIMIT = 1000.
        insert_runs("noisy_bot", 1050, "2026-12-20T10:00:00+08:00", "ok", 1)?;

        let index = db.run_index("")?;
        assert_eq!(index.len(), RUN_INDEX_LIMIT as usize);
        assert!(index.iter().all(|r| r.bot_id == "noisy_bot"));

        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let stats = db.overview_stats(today, OVERVIEW_TREND_DAYS)?;
        assert_eq!(stats.totals.total(), 1051);
        assert_eq!(stats.totals.ok, 1050);
        assert_eq!(stats.totals.partial, 1);
        assert_eq!(stats.unread, 1);

        let d10 = stats.daily.iter().find(|(d, _)| d == "2026-12-10").unwrap();
        assert_eq!(d10.1.partial, 1);
        let d20 = stats.daily.last().unwrap();
        assert_eq!(d20.0, "2026-12-20");
        assert_eq!(d20.1.ok, 1050);

        let quiet = &stats.by_bot["quiet_bot"];
        assert_eq!(quiet.total_runs, 1);
        assert_eq!(quiet.ok_runs, 0);
        assert_eq!(quiet.recent_statuses, vec!["partial"]);
        assert_eq!(quiet.latest_focus_count, 2);

        let noisy = &stats.by_bot["noisy_bot"];
        assert_eq!(noisy.total_runs, 1050);
        assert_eq!(noisy.ok_runs, 1050);
        assert_eq!(noisy.recent_statuses.len(), OVERVIEW_BOT_PULSE_RUNS);
        assert!(noisy.latest_id.is_some());
        Ok(())
    }

    #[test]
    fn overview_stats_persists_through_prune_and_updates_on_delete_and_clear() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("cumulative.db"))?;
        let now = "2026-12-24T10:00:00+08:00";
        for bot_id in ["b1", "b2"] {
            db.upsert_bot(bot_id, bot_id, "", "cli_task", true, &BotConfig::default(), now)?;
        }
        let empty_out = BotRunOutput {
            kind: "cli_task".into(),
            title: "t".into(),
            summary: "s".into(),
            item_count: 0,
            markdown: String::new(),
            payload: serde_json::json!({}),
        };
        for (i, status) in ["ok", "ok", "failed", "partial", "skipped"].iter().enumerate() {
            db.save_bot_run(
                "b1",
                None,
                "manual",
                now,
                &format!("2026-12-24T10:0{i}:00+08:00"),
                status,
                "2026-12-24",
                now,
                now,
                0,
                0,
                false,
                &empty_out,
                &[],
                None,
            )?;
        }
        let b2_run = db.save_bot_run(
            "b2",
            None,
            "manual",
            now,
            "2026-12-23T09:00:00+08:00",
            "ok",
            "2026-12-23",
            now,
            now,
            0,
            0,
            false,
            &empty_out,
            &[],
            None,
        )?;
        let b2_run2 = db.save_bot_run(
            "b2",
            None,
            "manual",
            now,
            "2026-12-24T11:00:00+08:00",
            "failed",
            "2026-12-24",
            now,
            now,
            0,
            0,
            false,
            &empty_out,
            &[],
            None,
        )?;

        // Automatic pruning must NOT shrink cumulative totals.
        assert_eq!(db.prune_bot_runs("b1", 2)?, 3);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let after_prune = db.overview_stats(today, OVERVIEW_TREND_DAYS)?;
        assert_eq!(after_prune.totals.total(), 7);
        assert_eq!(after_prune.by_bot["b1"].total_runs, 5);
        assert_eq!(after_prune.by_bot["b1"].ok_runs, 2);
        assert_eq!(after_prune.by_bot["b1"].partial_runs, 1);
        assert_eq!(after_prune.by_bot["b1"].failed_runs, 1);
        assert_eq!(after_prune.totals.other, 1);

        // Explicit single-run delete decrements cumulative counters.
        assert!(db.delete_bot_run("b2", b2_run)?);
        let after_del = db.overview_stats(today, OVERVIEW_TREND_DAYS)?;
        assert_eq!(after_del.totals.total(), 6);
        assert_eq!(after_del.by_bot["b2"].total_runs, 1);
        assert_eq!(after_del.by_bot["b2"].failed_runs, 1);
        let _ = b2_run2;

        // Clear removes that Bot's cumulative counters.
        assert_eq!(db.clear_bot_runs("b1")?, 2);
        let after_clear = db.overview_stats(today, OVERVIEW_TREND_DAYS)?;
        assert_eq!(after_clear.totals.total(), 1);
        assert!(!after_clear.by_bot.contains_key("b1"));

        // Deleting a Bot removes its stats from global totals and daily series.
        assert!(db.delete_bot("b2", now)?);
        let after_bot_del = db.overview_stats(today, OVERVIEW_TREND_DAYS)?;
        assert_eq!(after_bot_del.totals.total(), 0);
        assert!(after_bot_del.daily.iter().all(|(_, c)| c.total() == 0));
        Ok(())
    }

    #[test]
    fn overview_stats_migration_backfills_existing_runs_and_skips_orphans() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db_path = tmp.path().join("legacy.db");
        {
            let conn = Connection::open(&db_path)?;
            conn.execute_batch(
                "CREATE TABLE settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE bots (id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '', bot_type TEXT NOT NULL DEFAULT 'cli_task', enabled INTEGER NOT NULL DEFAULT 1, config_json TEXT NOT NULL DEFAULT '{}', spec_json TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_run_at TEXT, last_status TEXT, last_focus_count INTEGER NOT NULL DEFAULT 0, last_secondary_count INTEGER NOT NULL DEFAULT 0, last_error TEXT);
                 CREATE TABLE bot_runs (id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id TEXT NOT NULL, schedule_id TEXT, trigger_type TEXT NOT NULL, started_at TEXT NOT NULL, finished_at TEXT NOT NULL, status TEXT NOT NULL, digest_date TEXT NOT NULL, window_start TEXT NOT NULL, window_end TEXT NOT NULL, focus_count INTEGER NOT NULL DEFAULT 0, secondary_count INTEGER NOT NULL DEFAULT 0, all_sources_failed INTEGER NOT NULL DEFAULT 0, digest_json TEXT NOT NULL, slim_json TEXT NOT NULL DEFAULT '', digest_search TEXT NOT NULL DEFAULT '', deliveries_json TEXT NOT NULL DEFAULT '[]', error TEXT);
                 INSERT INTO bots(id, name, created_at, updated_at) VALUES ('alive', 'Alive', '2026-12-01', '2026-12-01');
                 INSERT INTO bot_runs(bot_id, trigger_type, started_at, finished_at, status, digest_date, window_start, window_end, digest_json)
                   VALUES ('alive', 'manual', '2026-12-20T09:00:00', '2026-12-20T09:00:00', 'ok', '2026-12-20', '2026-12-20', '2026-12-20', '{}'),
                          ('orphan', 'manual', '2026-12-20T09:00:00', '2026-12-20T09:00:00', 'failed', '2026-12-20', '2026-12-20', '2026-12-20', '{}');",
            )?;
        }
        let db = Database::open(&db_path)?;
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let stats = db.overview_stats(today, OVERVIEW_TREND_DAYS)?;
        assert_eq!(stats.totals.total(), 1);
        assert_eq!(stats.totals.ok, 1);
        assert_eq!(stats.totals.failed, 0);
        assert_eq!(stats.by_bot.len(), 1);
        assert_eq!(stats.by_bot["alive"].total_runs, 1);
        Ok(())
    }

    #[test]
    fn auto_vacuum_migrates_existing_db_to_incremental() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db_path = tmp.path().join("legacy_no_av.db");
        {
            let conn = Connection::open(&db_path)?;
            conn.execute_batch(
                "CREATE TABLE dummy (id INTEGER PRIMARY KEY, val TEXT);",
            )?;
            let mode: i64 = conn.query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))?;
            assert_eq!(mode, 0);
        }
        let db = Database::open(&db_path)?;
        let conn = db.connect()?;
        let mode: i64 = conn.query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))?;
        assert_eq!(mode, 2, "expected INCREMENTAL auto_vacuum (2)");
        Ok(())
    }

    #[test]
    fn prune_bot_runs_older_than_preserves_starred_and_latest_per_bot() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("ttl.db"))?;
        let out = BotRunOutput {
            kind: "observation".into(),
            title: "t".into(),
            summary: "s".into(),
            item_count: 0,
            markdown: "ok".into(),
            payload: serde_json::json!({}),
        };
        db.upsert_bot("b1", "B1", "", "cli_task", true, &BotConfig::default(), "2026-11-01T00:00:00+08:00")?;
        db.upsert_bot("b2", "B2", "", "cli_task", true, &BotConfig::default(), "2026-11-01T00:00:00+08:00")?;

        // b1: 2 old (1 starred, 1 plain) + 1 fresh
        let _b1_old_plain = db.save_bot_run("b1", None, "manual", "2026-11-01T09:00:00+08:00", "2026-11-01T09:00:00+08:00", "ok", "2026-11-01", "2026-11-01", "2026-11-01", 0, 0, false, &out, &[], None)?;
        let b1_old_star = db.save_bot_run("b1", None, "manual", "2026-11-02T09:00:00+08:00", "2026-11-02T09:00:00+08:00", "ok", "2026-11-02", "2026-11-02", "2026-11-02", 0, 0, false, &out, &[], None)?;
        db.mark_run("b1", b1_old_star, None, Some(true))?;
        let _b1_fresh = db.save_bot_run("b1", None, "manual", "2026-12-20T09:00:00+08:00", "2026-12-20T09:00:00+08:00", "ok", "2026-12-20", "2026-12-20", "2026-12-20", 0, 0, false, &out, &[], None)?;

        // b2: only 1 very old non-starred run -> must remain as latest for b2
        let b2_only = db.save_bot_run("b2", None, "manual", "2026-10-01T09:00:00+08:00", "2026-10-01T09:00:00+08:00", "ok", "2026-10-01", "2026-10-01", "2026-10-01", 0, 0, false, &out, &[], None)?;

        let pruned = db.prune_bot_runs_older_than("2026-11-25T00:00:00+08:00")?;
        assert_eq!(pruned, 1);
        assert_eq!(db.list_bot_runs("b1", 10)?.len(), 2);
        assert!(db.get_bot_run("b1", b1_old_star)?.is_some());
        assert_eq!(db.list_bot_runs("b2", 10)?.len(), 1);
        assert!(db.get_bot_run("b2", b2_only)?.is_some());
        Ok(())
    }

    #[test]
    fn prune_findings_and_deliveries_older_than_respects_cutoff() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = Database::open(tmp.path().join("fd.db"))?;
        let f_old = Finding {
            id: "f_old".into(),
            bot_id: "b1".into(),
            kind: "k".into(),
            subject: "s1".into(),
            severity: Severity::High,
            title: "old".into(),
            summary: "".into(),
            url: None,
            attributes: serde_json::json!({}),
            confidence: 1.0,
            provenance: Provenance::Rule,
            state: "new".into(),
            fingerprint: "fp1".into(),
            first_seen_at: "2026-10-01T00:00:00+08:00".into(),
            last_seen_at: "2026-10-01T00:00:00+08:00".into(),
        };
        let f_new = Finding {
            id: "f_new".into(),
            last_seen_at: "2026-12-20T00:00:00+08:00".into(),
            fingerprint: "fp2".into(),
            ..f_old.clone()
        };
        db.upsert_findings(&[f_old, f_new])?;
        db.record_finding_delivery("f_old", "slack", "fp1", "2026-10-01T00:00:00+08:00")?;
        db.record_finding_delivery("f_new", "slack", "fp_stale", "2026-10-02T00:00:00+08:00")?;
        db.record_finding_delivery("f_new", "slack", "fp2", "2026-12-20T00:00:00+08:00")?;
        db.record_delivery("2026-10-01", "file", "sent", "h1", "p1", None, "2026-10-01T00:00:00+08:00")?;
        db.record_delivery("2026-12-20", "file", "sent", "h2", "p2", None, "2026-12-20T00:00:00+08:00")?;

        let pruned_f = db.prune_findings_older_than("2026-11-25T00:00:00+08:00")?;
        assert_eq!(pruned_f, 1);
        assert_eq!(db.list_findings("b1", 10)?.len(), 1);
        assert_eq!(db.list_findings("b1", 10)?[0].id, "f_new");

        let pruned_d = db.prune_deliveries_older_than("2026-11-25T00:00:00+08:00")?;
        assert_eq!(pruned_d, 2); // fp_stale + old deliveries row
        assert!(db.finding_delivery_seen("f_new", "slack", "fp2")?);
        assert!(db.has_sent_delivery("2026-12-20", "file")?);
        assert!(!db.has_sent_delivery("2026-10-01", "file")?);
        Ok(())
    }

    #[test]
    fn digest_search_skips_noise_keys_and_enforces_size_cap() {
        let big = "中文测试内容".repeat(20_000);
        let output = BotRunOutput {
            kind: "observation".into(),
            title: "title_marker".into(),
            summary: "summary_marker".into(),
            item_count: 1,
            markdown: big,
            payload: serde_json::json!({
                "fingerprint": "SHOULD_NOT_INDEX_FP",
                "session": { "id": "SHOULD_NOT_INDEX_SESS" },
                "tool_events": [{ "cmd": "SHOULD_NOT_INDEX_TOOL" }],
                "next_memory": "SHOULD_NOT_INDEX_MEM",
                "observations": [{ "payload": { "text": "visible_text_marker" } }],
            }),
        };
        let indexed = digest_search_for_output(&output);
        assert!(indexed.len() <= MAX_DIGEST_SEARCH_BYTES);
        assert!(indexed.contains("title_marker"));
        assert!(!indexed.contains("SHOULD_NOT_INDEX_FP"));
        assert!(!indexed.contains("SHOULD_NOT_INDEX_SESS"));
        assert!(!indexed.contains("SHOULD_NOT_INDEX_TOOL"));
        assert!(!indexed.contains("SHOULD_NOT_INDEX_MEM"));
    }

    #[test]
    fn prune_companion_dirs_only_removes_expired_date_entries() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let paths = crate::config::RuntimePaths::from_data_dir(tmp.path());
        let bot_runs_dir = paths.data_dir.join("runs").join("b1");
        std::fs::create_dir_all(bot_runs_dir.join("2026-10-01"))?;
        std::fs::create_dir_all(bot_runs_dir.join("2026-12-20"))?;
        std::fs::create_dir_all(bot_runs_dir.join("custom_dir"))?;
        std::fs::write(bot_runs_dir.join("memory.md"), "keep")?;

        let bot_reports_dir = paths.reports_dir.join("b1");
        std::fs::create_dir_all(&bot_reports_dir)?;
        std::fs::write(bot_reports_dir.join("2026-10-01.md"), "old")?;
        std::fs::write(bot_reports_dir.join("2026-12-20.md"), "new")?;
        std::fs::write(bot_reports_dir.join("notes.md"), "keep")?;

        let removed = prune_companion_dirs(&paths, "2026-11-25");
        assert_eq!(removed, 2);
        assert!(!bot_runs_dir.join("2026-10-01").exists());
        assert!(bot_runs_dir.join("2026-12-20").exists());
        assert!(bot_runs_dir.join("custom_dir").exists());
        assert!(bot_runs_dir.join("memory.md").exists());
        assert!(!bot_reports_dir.join("2026-10-01.md").exists());
        assert!(bot_reports_dir.join("2026-12-20.md").exists());
        assert!(bot_reports_dir.join("notes.md").exists());
        Ok(())
    }

    #[test]
    fn run_storage_maintenance_enforces_db_budget_and_reclaims_space() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let paths = crate::config::RuntimePaths::from_data_dir(tmp.path());
        let db = Database::open(&paths.db_path)?;
        db.upsert_bot("heavy", "Heavy", "", "cli_task", true, &BotConfig::default(), "2026-12-01T00:00:00+08:00")?;
        let now = crate::config::local_now();
        let ts = crate::config::format_local_sec(now);
        let day = crate::config::local_today_str(now);
        for i in 0..8 {
            let text = format!("payload-{i}-{}", "x".repeat(40_000));
            let out = BotRunOutput {
                kind: "observation".into(),
                title: format!("r{i}"),
                summary: "big".into(),
                item_count: 0,
                markdown: text,
                payload: serde_json::json!({}),
            };
            db.save_bot_run("heavy", None, "manual", &ts, &ts, "ok", &day, &ts, &ts, 0, 0, false, &out, &[], None)?;
        }
        let settings = AppSettings {
            max_runs_per_bot: 0,
            retention_days: 30,
            max_db_size_mb: 1,
            ..AppSettings::default()
        };
        let report = run_storage_maintenance(&db, &paths, &settings, true)?;
        assert!(report.after.db_bytes > 0);
        // Either maintenance already pruned down below 1 MB, or a 1-byte budget finishes the rest.
        let pruned_budget = db.prune_runs_to_db_budget(1)?;
        assert_eq!(report.pruned_runs + pruned_budget, 7);
        assert_eq!(db.list_bot_runs("heavy", 20)?.len(), 1);
        let compacted = db.compact_storage()?;
        assert_eq!(compacted.freelist_bytes, 0);
        Ok(())
    }

    #[test]
    fn concurrent_cold_open_on_fresh_db_never_locks() -> Result<()> {
        for round in 0..5 {
            let tmp = tempfile::tempdir()?;
            let db_path = tmp.path().join(format!("fresh-{round}.db"));
            let barrier = Arc::new(std::sync::Barrier::new(8));
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    let p = db_path.clone();
                    let b = Arc::clone(&barrier);
                    std::thread::spawn(move || {
                        b.wait();
                        Database::open(&p)
                    })
                })
                .collect();
            let mut first_ptr = None;
            for h in handles {
                let db = h.join().expect("thread panicked")?;
                let ptr = Arc::as_ptr(&db.conn);
                if let Some(expected) = first_ptr {
                    assert_eq!(ptr, expected, "all cold openers must share one pooled connection");
                } else {
                    first_ptr = Some(ptr);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn metric_series_bulk_fallback_and_chain_approvals_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path().join("p1.db"))?;
        let now = "2026-12-01T10:00:00+08:00";

        let mk_cfg = |cli: &str, model: &str| BotConfig {
            agent_runtime: Some(crate::config::ResolvedAgentRuntime { cli_id: cli.into(), command: String::new(), model: model.into(), env: Default::default() }),
            ..Default::default()
        };
        db.upsert_bot_with_spec("b1", "B1", "", "agent_task", true, &mk_cfg("claude", "sonnet"), None, now)?;
        db.upsert_bot_with_spec("b2", "B2", "", "agent_task", true, &mk_cfg("claude", "sonnet"), None, now)?;
        db.upsert_bot_with_spec("b3", "B3", "", "agent_task", true, &mk_cfg("codex", "gpt-5"), None, now)?;

        // Metric keys & series
        db.save_observations("b1", "probe", "http-probe", &[RawObservation::new("api", "http_probe", serde_json::json!({ "latency_ms": 120.0, "status_code": 200 }))], "2026-12-01T09:00:00+08:00")?;
        db.save_observations("b1", "probe", "http-probe", &[RawObservation::new("api", "http_probe", serde_json::json!({ "latency_ms": 180.0, "status_code": 200 }))], "2026-12-01T10:00:00+08:00")?;
        let keys = db.list_bot_metric_keys("b1")?;
        assert!(keys.contains(&"latency_ms".to_string()));
        assert!(keys.contains(&"api · latency_ms".to_string()));
        let series = db.read_metric_series(&[("b1".into(), "api · latency_ms".into()), ("b1".into(), "missing_key".into())], 10)?;
        assert_eq!(series[0].latest, Some(180.0));
        assert_eq!(series[0].prev, Some(120.0));
        assert_eq!(series[0].points.len(), 2);
        assert_eq!(series[1].latest, None);

        // Bulk apply fallbacks only to matching primary (skipping self & different primary)
        let fbs = vec![crate::config::ResolvedAgentRuntime { cli_id: "gemini".into(), command: String::new(), model: "pro".into(), env: Default::default() }];
        let count = db.bulk_apply_fallback_runtimes("b1", "claude", "sonnet", &fbs, now)?;
        assert_eq!(count, 1);
        assert_eq!(db.get_bot("b2")?.unwrap().config.fallback_runtimes[0].cli_id, "gemini");
        assert!(db.get_bot("b3")?.unwrap().config.fallback_runtimes.is_empty());

        // Chain approval atomic single-win
        let app = db.create_chain_approval(1, 1, "b1", "B1", "b2", "B2", 1, "disk > 85", "{}", now)?;
        assert_eq!(db.list_pending_chain_approvals()?.len(), 1);
        assert!(db.decide_chain_approval(app.id, "approved", now)?);
        assert!(!db.decide_chain_approval(app.id, "rejected", now)?);
        assert!(db.list_pending_chain_approvals()?.is_empty());
        Ok(())
    }

    #[test]
    fn usage_stats_aggregates_per_bot_and_cli_durations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path().join("usage.db"))?;
        let now = "2026-12-16T12:00:00+08:00";
        let c1 = BotConfig {
            agent_runtime: Some(crate::config::ResolvedAgentRuntime { cli_id: "claude".into(), command: String::new(), model: "sonnet".into(), env: Default::default() }),
            ..Default::default()
        };
        db.upsert_bot_with_spec("b1", "Alpha", "", "agent_task", true, &c1, None, now)?;
        let c2 = BotConfig::default();
        let s2 = BotSpec { sources: vec![crate::models::SourceSpec { id: "s".into(), adapter: "http-probe".into(), ..Default::default() }], ..Default::default() };
        db.upsert_bot_with_spec("b2", "Beta", "", "custom", true, &c2, Some(&s2), now)?;
        let out = BotRunOutput { kind: "agent".into(), title: "t".into(), summary: "s".into(), item_count: 0, markdown: "m".into(), payload: serde_json::json!({}) };
        // b1: 2s ok + 6s failed (avg 4s, max 6s)
        db.save_bot_run("b1", None, "manual", "2026-12-16T10:00:00+08:00", "2026-12-16T10:00:02+08:00", "ok", "2026-12-16", "2026-12-16T10:00:00+08:00", "2026-12-16T10:00:02+08:00", 0, 0, false, &out, &[], None)?;
        db.save_bot_run("b1", None, "manual", "2026-12-16T11:00:00+08:00", "2026-12-16T11:00:06+08:00", "failed", "2026-12-16", "2026-12-16T11:00:00+08:00", "2026-12-16T11:00:06+08:00", 0, 0, false, &out, &[], None)?;
        // b2: 1s ok + 1 out-of-window run
        db.save_bot_run("b2", None, "manual", "2026-12-15T10:00:00+08:00", "2026-12-15T10:00:01+08:00", "ok", "2026-12-15", "2026-12-15T10:00:00+08:00", "2026-12-15T10:00:01+08:00", 0, 0, false, &out, &[], None)?;
        db.save_bot_run("b2", None, "manual", "2026-10-01T10:00:00+08:00", "2026-10-01T10:00:10+08:00", "ok", "2026-10-01", "2026-10-01T10:00:00+08:00", "2026-10-01T10:00:10+08:00", 0, 0, false, &out, &[], None)?;

        let stats = db.usage_stats(chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(), 30)?;
        assert_eq!(stats.total_runs, 3);
        assert_eq!(stats.total_duration_ms, 9_000);
        assert_eq!(stats.by_bot[0].bot_id, "b1");
        assert_eq!((stats.by_bot[0].run_count, stats.by_bot[0].ok_count, stats.by_bot[0].fail_count, stats.by_bot[0].avg_duration_ms, stats.by_bot[0].max_duration_ms), (2, 1, 1, 4_000, 6_000));
        assert_eq!(stats.by_cli[0].runtime_label, "claude / sonnet");
        assert_eq!(stats.by_cli[1].runtime_label, "http-probe");
        Ok(())
    }
}
