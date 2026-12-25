use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::AppSettings;
use crate::models::{
    BotConfig, BotMemoryRecord, BotRecord, BotRunOutput, BotRunRecord, BotSpec, DeliveryResult,
    DeliveryRow, Finding, Observation, Provenance, RawObservation, ScheduleRecord, Severity,
    StatusSummary,
};
use crate::privacy::{decode, encode};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
  key        TEXT PRIMARY KEY,
  value_json TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS deliveries (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  digest_date     TEXT NOT NULL,
  channel_id      TEXT NOT NULL,
  status          TEXT NOT NULL,
  content_hash    TEXT NOT NULL,
  payload_preview TEXT NOT NULL DEFAULT '',
  error           TEXT,
  sent_at         TEXT NOT NULL,
  UNIQUE (digest_date, channel_id)
);

CREATE TABLE IF NOT EXISTS bots (
  id                   TEXT PRIMARY KEY,
  name                 TEXT NOT NULL,
  description          TEXT NOT NULL DEFAULT '',
  bot_type             TEXT NOT NULL DEFAULT 'agent_task',
  enabled              INTEGER NOT NULL DEFAULT 1,
  config_json          TEXT NOT NULL DEFAULT '{}',
  spec_json            TEXT,
  created_at           TEXT NOT NULL,
  updated_at           TEXT NOT NULL,
  last_run_at          TEXT,
  last_status          TEXT,
  last_focus_count     INTEGER NOT NULL DEFAULT 0,
  last_secondary_count INTEGER NOT NULL DEFAULT 0,
  last_error           TEXT
);

-- Raw snapshots, written BEFORE any judgment.
-- Judgment is a pure function over this table, which is what makes replay
-- ("would this rule have fired last week?") possible without re-fetching.
CREATE TABLE IF NOT EXISTS observations (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id      TEXT NOT NULL,
  source_id   TEXT NOT NULL,
  adapter     TEXT NOT NULL DEFAULT '',
  subject     TEXT NOT NULL,
  kind        TEXT NOT NULL DEFAULT '',
  observed_at TEXT NOT NULL,
  fingerprint TEXT NOT NULL DEFAULT '',
  payload_json TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS obs_bot_time    ON observations(bot_id, observed_at DESC);
CREATE INDEX IF NOT EXISTS obs_subject     ON observations(bot_id, subject, observed_at DESC);
CREATE INDEX IF NOT EXISTS obs_expiry      ON observations(observed_at);

-- Judged results — the unit the user actually reads.
CREATE TABLE IF NOT EXISTS findings (
  id            TEXT PRIMARY KEY,
  bot_id        TEXT NOT NULL,
  kind          TEXT NOT NULL DEFAULT '',
  subject       TEXT NOT NULL,
  severity      TEXT NOT NULL,
  title         TEXT NOT NULL DEFAULT '',
  summary       TEXT NOT NULL DEFAULT '',
  url           TEXT,
  attributes_json TEXT NOT NULL DEFAULT '{}',
  confidence    REAL NOT NULL DEFAULT 1.0,
  provenance    TEXT NOT NULL DEFAULT 'rule',
  state         TEXT NOT NULL DEFAULT 'new',
  fingerprint   TEXT NOT NULL DEFAULT '',
  first_seen_at TEXT NOT NULL,
  last_seen_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS findings_bot_time ON findings(bot_id, last_seen_at DESC);
CREATE INDEX IF NOT EXISTS findings_sev      ON findings(state, severity);
CREATE INDEX IF NOT EXISTS findings_fp       ON findings(fingerprint);

-- Per-source backoff state, so one dead upstream does not get hammered.
CREATE TABLE IF NOT EXISTS source_health (
  bot_id            TEXT NOT NULL,
  source_id         TEXT NOT NULL,
  consecutive_fails INTEGER NOT NULL DEFAULT 0,
  next_attempt_at   TEXT,
  last_error        TEXT,
  updated_at        TEXT NOT NULL,
  PRIMARY KEY (bot_id, source_id)
);

-- De-duplication ledger: one row per (rule-visible event) that has been sent.
CREATE TABLE IF NOT EXISTS finding_deliveries (
  finding_id  TEXT NOT NULL,
  channel     TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  sent_at     TEXT NOT NULL,
  PRIMARY KEY (finding_id, channel, fingerprint)
);

CREATE TABLE IF NOT EXISTS bot_runs (
  id                 INTEGER PRIMARY KEY AUTOINCREMENT,
  bot_id             TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  schedule_id        TEXT,
  trigger_type       TEXT NOT NULL,
  started_at         TEXT NOT NULL,
  finished_at        TEXT NOT NULL,
  status             TEXT NOT NULL,
  digest_date        TEXT NOT NULL,
  window_start       TEXT NOT NULL,
  window_end         TEXT NOT NULL,
  focus_count        INTEGER NOT NULL DEFAULT 0,
  secondary_count    INTEGER NOT NULL DEFAULT 0,
  all_sources_failed INTEGER NOT NULL DEFAULT 0,
  digest_json        TEXT NOT NULL,
  slim_json          TEXT NOT NULL DEFAULT '',
  digest_search      TEXT NOT NULL DEFAULT '',
  deliveries_json    TEXT NOT NULL DEFAULT '[]',
  error              TEXT
);

CREATE INDEX IF NOT EXISTS bot_runs_bot_idx ON bot_runs(bot_id, id DESC);

CREATE TABLE IF NOT EXISTS schedules (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1,
  hour          INTEGER NOT NULL DEFAULT 9,
  minute        INTEGER NOT NULL DEFAULT 0,
  weekdays_json TEXT NOT NULL DEFAULT '[1,2,3,4,5,6,7]',
  bot_ids_json  TEXT NOT NULL DEFAULT '[]',
  last_run_date TEXT,
  last_run_at   TEXT,
  last_status   TEXT,
  created_at    TEXT NOT NULL,
  updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scheduled_bot_attempts (
  schedule_id     TEXT NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
  run_date        TEXT NOT NULL,
  bot_id          TEXT NOT NULL,
  status          TEXT NOT NULL,
  PRIMARY KEY (schedule_id, run_date, bot_id)
);

CREATE TABLE IF NOT EXISTS bot_memory (
  bot_id         TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  summary_md     TEXT NOT NULL DEFAULT '',
  incidents_json TEXT NOT NULL DEFAULT '{}',
  last_delta     TEXT NOT NULL DEFAULT '',
  last_run_id    INTEGER,
  updated_at     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS bot_run_daily_stats (
  bot_id        TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  day           TEXT NOT NULL,
  ok_count      INTEGER NOT NULL DEFAULT 0,
  partial_count INTEGER NOT NULL DEFAULT 0,
  failed_count  INTEGER NOT NULL DEFAULT 0,
  other_count   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (bot_id, day)
);
CREATE INDEX IF NOT EXISTS bot_run_daily_stats_day_idx ON bot_run_daily_stats(day);

CREATE TABLE IF NOT EXISTS bot_runs_cjk_idx (
  token  TEXT NOT NULL,
  run_id INTEGER NOT NULL REFERENCES bot_runs(id) ON DELETE CASCADE,
  PRIMARY KEY (token, run_id)
) WITHOUT ROWID;
"#;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DbFileIdentity {
    path: PathBuf,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

static CONNECTION_CACHE: OnceLock<Mutex<HashMap<DbFileIdentity, Arc<Mutex<Connection>>>>> =
    OnceLock::new();

fn db_file_identity(path: &Path) -> Option<DbFileIdentity> {
    let canonical = std::fs::canonicalize(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(&canonical).ok()?;
        Some(DbFileIdentity {
            path: canonical,
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        // INV-DB-05: Stable path identity on Windows (never key on mutable file length).
        Some(DbFileIdentity { path: canonical })
    }
}

/// Extract deduplicated 1- and 2-char non-ASCII (CJK) tokens from short run text
/// so 1-2 char CJK searches hit `bot_runs_cjk_idx` in O(log N) instead of scanning blobs.
fn extract_cjk_short_tokens(excerpt: &str, error: Option<&str>) -> Vec<String> {
    let mut set: HashSet<String> = HashSet::new();
    for src in [Some(excerpt), error].into_iter().flatten() {
        let chars: Vec<char> = src.chars().take(512).collect();
        for i in 0..chars.len() {
            let c1 = chars[i];
            if !c1.is_ascii() && !c1.is_whitespace() {
                set.insert(c1.to_lowercase().to_string());
                if i + 1 < chars.len() {
                    let c2 = chars[i + 1];
                    if !c2.is_ascii() && !c2.is_whitespace() {
                        let mut bi = String::with_capacity(8);
                        for ch in c1.to_lowercase() {
                            bi.push(ch);
                        }
                        for ch in c2.to_lowercase() {
                            bi.push(ch);
                        }
                        set.insert(bi);
                    }
                }
            }
        }
    }
    set.into_iter().collect()
}

const FTS_TRIGGERS_SQL: &str = r#"
CREATE TRIGGER IF NOT EXISTS bot_runs_ai AFTER INSERT ON bot_runs BEGIN
  INSERT INTO bot_runs_fts(rowid, excerpt, error, finished_at, digest_search)
  VALUES (new.id, new.excerpt, new.error, new.finished_at, new.digest_search);
END;

CREATE TRIGGER IF NOT EXISTS bot_runs_ad AFTER DELETE ON bot_runs BEGIN
  INSERT INTO bot_runs_fts(bot_runs_fts, rowid, excerpt, error, finished_at, digest_search)
  VALUES ('delete', old.id, old.excerpt, old.error, old.finished_at, old.digest_search);
END;

CREATE TRIGGER IF NOT EXISTS bot_runs_au AFTER UPDATE OF excerpt, error, finished_at, digest_search ON bot_runs BEGIN
  INSERT INTO bot_runs_fts(bot_runs_fts, rowid, excerpt, error, finished_at, digest_search)
  VALUES ('delete', old.id, old.excerpt, old.error, old.finished_at, old.digest_search);
  INSERT INTO bot_runs_fts(rowid, excerpt, error, finished_at, digest_search)
  VALUES (new.id, new.excerpt, new.error, new.finished_at, new.digest_search);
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
    ok_count = ok_count + excluded.ok_count,
    partial_count = partial_count + excluded.partial_count,
    failed_count = failed_count + excluded.failed_count,
    other_count = other_count + excluded.other_count;
END;
"#;

pub const RUN_INDEX_LIMIT: i64 = 1000;
pub const OVERVIEW_TREND_DAYS: usize = 14;
pub const OVERVIEW_BOT_PULSE_RUNS: usize = 12;
pub const MAX_DIGEST_SEARCH_BYTES: usize = 64 * 1024;
const FALLBACK_OBSERVATION_RETENTION_DAYS: u32 = 30;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageStats {
    pub db_bytes: u64,
    pub freelist_bytes: u64,
    pub runs_total: usize,
    pub observations_total: usize,
    pub findings_total: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MaintenanceReport {
    pub pruned_runs: usize,
    pub pruned_observations: usize,
    pub pruned_findings: usize,
    pub pruned_deliveries: usize,
    pub pruned_files: usize,
    pub before: StorageStats,
    pub after: StorageStats,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct StatusCounts {
    pub ok: usize,
    pub partial: usize,
    pub failed: usize,
    pub other: usize,
}

impl StatusCounts {
    pub fn total(&self) -> usize {
        self.ok + self.partial + self.failed + self.other
    }

    pub fn add_status(&mut self, status: &str, count: usize) {
        match status {
            "ok" => self.ok += count,
            "partial" => self.partial += count,
            "failed" => self.failed += count,
            _ => self.other += count,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotOverviewStats {
    pub total_runs: usize,
    pub ok_runs: usize,
    #[serde(default)]
    pub partial_runs: usize,
    #[serde(default)]
    pub failed_runs: usize,
    pub recent_statuses: Vec<String>,
    pub latest_id: Option<i64>,
    pub latest_finished_at: Option<String>,
    pub latest_status: Option<String>,
    pub latest_focus_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct OverviewStats {
    pub today: String,
    pub totals: StatusCounts,
    pub unread: usize,
    pub daily: Vec<(String, StatusCounts)>,
    pub by_bot: HashMap<String, BotOverviewStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunIndexRecord {
    pub id: i64,
    pub bot_id: String,
    pub status: String,
    pub trigger_type: String,
    pub finished_at: String,
    #[serde(rename = "read")]
    pub read: bool,
    pub starred: bool,
    pub summary: String,
    pub focus_count: i64,
}

#[derive(Clone)]
pub struct Database {
    db_path: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    fn open_connection(db_path: &Path) -> Result<Connection> {
        let conn = Connection::open(db_path)
            .with_context(|| format!("failed to open sqlite db {}", db_path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA secure_delete=OFF; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA mmap_size=268435456; PRAGMA cache_size=-16000;",
        )?;
        Ok(conn)
    }

    fn with_conn(db_path: PathBuf) -> Result<Self> {
        let conn = Self::open_connection(&db_path)?;
        Ok(Self {
            db_path,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(ident) = db_file_identity(&path) {
            if let Ok(guard) = CONNECTION_CACHE.get_or_init(Default::default).lock() {
                if let Some(conn) = guard.get(&ident) {
                    return Ok(Self {
                        db_path: path,
                        conn: Arc::clone(conn),
                    });
                }
            }
        }
        if let Some(parent) = path.parent() {
            let existed = parent.exists();
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create db dir {}", parent.display()))?;
            if !existed {
                crate::privacy::enforce_private_file(parent);
            }
        }
        let db = Self::with_conn(path)?;
        db.init_schema()?;
        crate::privacy::enforce_private_file(&db.db_path);
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = db.db_path.as_os_str().to_os_string();
            sidecar.push(suffix);
            let sidecar_path = PathBuf::from(sidecar);
            if sidecar_path.exists() {
                crate::privacy::enforce_private_file(&sidecar_path);
            }
        }
        if let Some(ident) = db_file_identity(&db.db_path) {
            if let Ok(mut guard) = CONNECTION_CACHE.get_or_init(Default::default).lock() {
                guard.retain(|k, _| k.path != ident.path || k == &ident);
                if guard.len() > 8 {
                    guard.retain(|k, _| db_file_identity(&k.path).as_ref() == Some(k));
                }
                guard.insert(ident, Arc::clone(&db.conn));
            }
        }
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.db_path
    }

    pub(crate) fn try_run_lock(&self, kind: &str, id: &str) -> Result<Option<std::fs::File>> {
        let db_path = self.db_path.canonicalize()?;
        let mut lock_dir = db_path.into_os_string();
        lock_dir.push(".locks");
        let lock_dir = PathBuf::from(lock_dir);
        std::fs::create_dir_all(&lock_dir)?;
        let id_hash = crate::bots::sha256_hex(id);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_dir.join(format!("{kind}-{id_hash}")))?;
        match fs2::FileExt::try_lock_exclusive(&file) {
            Ok(()) => Ok(Some(file)),
            Err(err) if err.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                Ok(None)
            }
            Err(err) => Err(err.into()),
        }
    }

    fn connect(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow::anyhow!("sqlite connection lock poisoned"))
    }

    pub fn maintenance_checkpoint(&self) -> Result<()> {
        let conn = self.connect()?;
        conn.execute_batch(
            "PRAGMA incremental_vacuum(200); PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;",
        )?;
        Ok(())
    }

    pub fn storage_stats(&self) -> Result<StorageStats> {
        let mut db_bytes = std::fs::metadata(&self.db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = self.db_path.as_os_str().to_os_string();
            sidecar.push(suffix);
            db_bytes += std::fs::metadata(PathBuf::from(sidecar))
                .map(|m| m.len())
                .unwrap_or(0);
        }
        let conn = self.connect()?;
        let page_size: u64 = conn
            .query_row("PRAGMA page_size;", [], |r| r.get::<_, i64>(0))?
            .max(0) as u64;
        let freelist_count: u64 = conn
            .query_row("PRAGMA freelist_count;", [], |r| r.get::<_, i64>(0))?
            .max(0) as u64;
        let runs_total: usize = conn
            .query_row("SELECT COUNT(*) FROM bot_runs", [], |r| r.get::<_, i64>(0))?
            .max(0) as usize;
        let observations_total: usize = conn
            .query_row("SELECT COUNT(*) FROM observations", [], |r| {
                r.get::<_, i64>(0)
            })?
            .max(0) as usize;
        let findings_total: usize = conn
            .query_row("SELECT COUNT(*) FROM findings", [], |r| r.get::<_, i64>(0))?
            .max(0) as usize;
        Ok(StorageStats {
            db_bytes,
            freelist_bytes: page_size.saturating_mul(freelist_count),
            runs_total,
            observations_total,
            findings_total,
        })
    }

    /// Reclaim all unused SQLite pages and truncate the WAL file.
    pub fn compact_storage(&self) -> Result<StorageStats> {
        {
            let conn = self.connect()?;
            conn.execute_batch(
                "PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;",
            )?;
        }
        self.storage_stats()
    }

    fn init_schema(&self) -> Result<()> {
        let mut conn = self.connect()?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA_SQL)?;
        // Additive migrations for databases created before a column existed.
        // `CREATE TABLE IF NOT EXISTS` will not add columns to an existing table.
        let mut added_slim = false;
        let mut added_search = false;
        let mut added_pi_session = false;
        for (table, column, decl) in [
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
        ] {
            let has: i64 = tx.query_row(
                "SELECT COUNT(*) FROM pragma_table_info(?) WHERE name = ?",
                params![table, column],
                |r| r.get(0),
            )?;
            if has == 0 {
                tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))?;
                if column == "excerpt" {
                    tx.execute("UPDATE bot_runs SET excerpt=substr(coalesce(error,json_extract(digest_json,'$.summary'),''),1,180) WHERE json_valid(digest_json)", [])?;
                }
                if table == "bot_runs" && column == "slim_json" {
                    added_slim = true;
                }
                if table == "bot_runs" && column == "digest_search" {
                    added_search = true;
                }
                if table == "bot_runs" && column == "pi_session_path" {
                    added_pi_session = true;
                }
            }
        }
        // Covering & partial indexes created AFTER additive columns exist (fixes INV-DB-07).
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS bot_runs_index_cov ON bot_runs(id DESC, bot_id, status, trigger_type, finished_at, is_read, starred, focus_count, excerpt);
             CREATE INDEX IF NOT EXISTS bot_runs_bot_pulse_cov ON bot_runs(bot_id, id DESC, status, finished_at, focus_count);
             CREATE INDEX IF NOT EXISTS bot_runs_unread_idx ON bot_runs(bot_id, id DESC) WHERE is_read = 0;
             CREATE INDEX IF NOT EXISTS bot_runs_pi_session_idx ON bot_runs(pi_session_path) WHERE pi_session_path IS NOT NULL;
             CREATE INDEX IF NOT EXISTS bot_runs_starred_finished_idx ON bot_runs(starred, finished_at);
             CREATE INDEX IF NOT EXISTS finding_deliveries_lookup_idx ON finding_deliveries(finding_id, channel, sent_at DESC);
             CREATE INDEX IF NOT EXISTS deliveries_sent_idx ON deliveries(sent_at);
             CREATE INDEX IF NOT EXISTS findings_last_seen_idx ON findings(last_seen_at);",
        )?;
        if added_slim || added_search {
            let rows: Vec<(i64, String)> = {
                let mut stmt = tx.prepare_cached("SELECT id, digest_json FROM bot_runs")?;
                let mapped = stmt.query_map([], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (id, digest_json) in rows {
                let slim = slim_digest_json(&digest_json);
                let search = digest_search_text(&digest_json);
                tx.execute(
                    "UPDATE bot_runs SET slim_json = ?, digest_search = ? WHERE id = ?",
                    params![slim, search, id],
                )?;
            }
        }
        if added_pi_session {
            let rows: Vec<(i64, String)> = {
                let mut stmt = tx.prepare_cached(
                    "SELECT id, digest_json FROM bot_runs WHERE instr(digest_json, 'pi-session-') > 0",
                )?;
                let mapped = stmt.query_map([], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (id, digest_json) in rows {
                let paths = crate::agent_cli::extract_pi_session_paths_from_digest_json(&digest_json);
                if !paths.is_empty() {
                    tx.execute(
                        "UPDATE bot_runs SET pi_session_path = ?1 WHERE id = ?2",
                        params![paths.join("\n"), id],
                    )?;
                }
            }
        }
        let mut rebuild_fts = added_search;
        let fts_sql: Option<String> = tx
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'bot_runs_fts'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let needs_fts_create = fts_sql.is_none()
            || fts_sql
                .as_deref()
                .is_some_and(|sql| !sql.to_ascii_lowercase().contains("content='bot_runs'"));
        if needs_fts_create {
            tx.execute_batch(
                "DROP TRIGGER IF EXISTS bot_runs_ai;
                 DROP TRIGGER IF EXISTS bot_runs_ad;
                 DROP TRIGGER IF EXISTS bot_runs_au;
                 DROP TABLE IF EXISTS bot_runs_fts;
                 CREATE VIRTUAL TABLE bot_runs_fts USING fts5(
                   excerpt,
                   error,
                   finished_at,
                   digest_search,
                   content='bot_runs',
                   content_rowid='id',
                   tokenize='trigram'
                 );",
            )?;
            rebuild_fts = true;
        }
        if rebuild_fts {
            tx.execute("INSERT INTO bot_runs_fts(bot_runs_fts) VALUES('rebuild')", [])?;
        }
        // One-time backfill for CJK short-token inverted index on existing databases.
        let cjk_ready: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM settings WHERE key = 'migrate_cjk_idx_v1')",
            [],
            |r| r.get(0),
        )?;
        if !cjk_ready {
            let rows: Vec<(i64, String, Option<String>)> = {
                let mut stmt = tx.prepare_cached("SELECT id, excerpt, error FROM bot_runs")?;
                let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                mapped.collect::<rusqlite::Result<Vec<_>>>()?
            };
            if !rows.is_empty() {
                let mut ins = tx.prepare_cached(
                    "INSERT OR IGNORE INTO bot_runs_cjk_idx (token, run_id) VALUES (?1, ?2)",
                )?;
                for (id, excerpt, error) in rows {
                    for tok in extract_cjk_short_tokens(&excerpt, error.as_deref()) {
                        ins.execute(params![tok, id])?;
                    }
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO settings (key, value_json, updated_at) VALUES ('migrate_cjk_idx_v1', 'true', datetime('now'))",
                [],
            )?;
        }
        tx.execute_batch(FTS_TRIGGERS_SQL)?;
        tx.execute_batch(STATS_TRIGGER_SQL)?;
        crate::privacy::migrate(&tx)?;
        Self::migrate_cleanup_legacy_v3(&tx)?;
        Self::migrate_avatar_ids_v4(&tx)?;
        Self::migrate_bot_run_daily_stats_v1(&tx)?;
        tx.commit()?;
        // Switch existing databases to incremental auto_vacuum outside any transaction.
        let mode: i64 = conn.query_row("PRAGMA auto_vacuum;", [], |r| r.get(0))?;
        if mode != 2 {
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
        }
        Ok(())
    }

    /// One-shot backfill migration for persistent per-Bot daily run counters.
    fn migrate_bot_run_daily_stats_v1(tx: &Connection) -> Result<()> {
        let done: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM settings WHERE key = 'migrate_bot_run_daily_stats_v1')",
            [],
            |r| r.get(0),
        )?;
        if done {
            return Ok(());
        }
        tx.execute_batch(
            "DELETE FROM bot_run_daily_stats;
             INSERT INTO bot_run_daily_stats (bot_id, day, ok_count, partial_count, failed_count, other_count)
             SELECT
               br.bot_id,
               CASE WHEN length(br.finished_at) >= 10 THEN substr(br.finished_at, 1, 10) ELSE br.digest_date END AS day,
               COALESCE(SUM(CASE WHEN br.status = 'ok' THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN br.status = 'partial' THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN br.status = 'failed' THEN 1 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN br.status NOT IN ('ok', 'partial', 'failed') THEN 1 ELSE 0 END), 0)
             FROM bot_runs br
             INNER JOIN bots b ON b.id = br.bot_id
             WHERE length(CASE WHEN length(br.finished_at) >= 10 THEN substr(br.finished_at, 1, 10) ELSE br.digest_date END) = 10
             GROUP BY br.bot_id, day;
             INSERT OR REPLACE INTO settings (key, value_json, updated_at)
             VALUES ('migrate_bot_run_daily_stats_v1', 'true', datetime('now'));",
        )?;
        Ok(())
    }

    fn normalize_legacy_avatar_id(raw: &str) -> Option<&'static str> {
        match raw.trim() {
            "owl" => Some("ink-blue"),
            "fox" => Some("warm-terracotta"),
            "bot" => Some("silver-lilac"),
            "cat" => Some("teal-night"),
            "shiba" => Some("rose-noon"),
            "bunny" => Some("golden-hour"),
            "bear" => Some("soft-sage"),
            "panda" => Some("plum-dusk"),
            _ => None,
        }
    }

    /// One-shot migration: rewrite legacy animal avatar IDs (`owl`, `fox`, ...) to canonical crew IDs.
    fn migrate_avatar_ids_v4(tx: &Connection) -> Result<()> {
        let done: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM settings WHERE key = 'migrate_avatar_ids_v4')",
            [],
            |r| r.get(0),
        )?;
        if done {
            return Ok(());
        }
        let bot_rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT id, config_json FROM bots")?;
            let mapped = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (bot_id, raw_cfg) in bot_rows {
            let decoded = decode(&format!("bots.config_json:{bot_id}"), raw_cfg)?;
            if let Ok(mut cfg) = serde_json::from_str::<BotConfig>(&decoded) {
                if let Some(canonical) = Self::normalize_legacy_avatar_id(&cfg.avatar) {
                    cfg.avatar = canonical.to_string();
                    let clean = encode(
                        tx,
                        &format!("bots.config_json:{bot_id}"),
                        serde_json::to_string(&cfg)?,
                    )?;
                    tx.execute(
                        "UPDATE bots SET config_json = ? WHERE id = ?",
                        params![clean, bot_id],
                    )?;
                }
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO settings (key, value_json, updated_at) VALUES ('migrate_avatar_ids_v4', 'true', datetime('now'))",
            [],
        )?;
        Ok(())
    }

    /// One-shot cleanup migration: drops the retired `tools` table and rewrites
    /// `bots.config_json` and `settings.value_json` to strip legacy fields
    /// (`tool_ids`, `llm_*`, `model_connections`, legacy `webhook_*`, etc.).
    fn migrate_cleanup_legacy_v3(tx: &Connection) -> Result<()> {
        let done: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM settings WHERE key = 'cleanup_legacy_v3')",
            [],
            |r| r.get(0),
        )?;
        if done {
            return Ok(());
        }
        tx.execute_batch("DROP TABLE IF EXISTS tools;")?;

        // Rewrite bots.config_json through current BotConfig to drop retired keys.
        let bot_rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT id, config_json FROM bots")?;
            let mapped = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (bot_id, raw_cfg) in bot_rows {
            let decoded = decode(&format!("bots.config_json:{bot_id}"), raw_cfg)?;
            if let Ok(cfg) = serde_json::from_str::<BotConfig>(&decoded) {
                let clean = encode(
                    tx,
                    &format!("bots.config_json:{bot_id}"),
                    serde_json::to_string(&cfg)?,
                )?;
                tx.execute(
                    "UPDATE bots SET config_json = ? WHERE id = ?",
                    params![clean, bot_id],
                )?;
            }
        }

        // Rewrite settings.value_json through current AppSettings to drop retired keys.
        if let Some(raw_settings) = tx
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            let decoded = decode("settings.value_json:app_settings", raw_settings)?;
            if let Ok(settings) = serde_json::from_str::<AppSettings>(&decoded) {
                let clean = encode(
                    tx,
                    "settings.value_json:app_settings",
                    serde_json::to_string(&settings)?,
                )?;
                tx.execute(
                    "UPDATE settings SET value_json = ? WHERE key = 'app_settings'",
                    params![clean],
                )?;
            }
        }

        tx.execute(
            "INSERT OR REPLACE INTO settings (key, value_json, updated_at) VALUES ('cleanup_legacy_v3', 'true', datetime('now'))",
            [],
        )?;
        Ok(())
    }

    /// Read raw persisted settings without applying transient process env overrides (INV-CLI-01).
    pub fn get_raw_settings(&self) -> Result<AppSettings> {
        let conn = self.connect()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => Ok(serde_json::from_str::<AppSettings>(&decode(
                "settings.value_json:app_settings",
                s,
            )?)?),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn get_settings(&self) -> Result<AppSettings> {
        let mut settings = self.get_raw_settings()?;
        settings.apply_env_overrides();
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings, now_iso: &str) -> Result<()> {
        let conn = self.connect()?;
        let json = encode(
            &conn,
            "settings.value_json:app_settings",
            serde_json::to_string(settings)?,
        )?;
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('app_settings', ?, ?)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![json, now_iso],
        )?;
        Ok(())
    }

    pub fn get_last_scheduled_run_date(&self) -> Result<Option<String>> {
        let conn = self.connect()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'scheduler_last_run_date'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str::<String>(&s).ok()))
    }

    pub fn set_last_scheduled_run_date(&self, date_str: &str, now_iso: &str) -> Result<()> {
        let conn = self.connect()?;
        let val = serde_json::to_string(date_str)?;
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('scheduler_last_run_date', ?, ?)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![val, now_iso],
        )?;
        Ok(())
    }

    pub fn has_sent_delivery(&self, digest_date: &str, channel_id: &str) -> Result<bool> {
        let conn = self.connect()?;
        let found: Option<i32> = conn
            .query_row(
                "SELECT 1 FROM deliveries WHERE digest_date = ? AND channel_id = ? AND status = 'sent'",
                params![digest_date, channel_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_delivery(
        &self,
        digest_date: &str,
        channel_id: &str,
        status: &str,
        content_hash: &str,
        payload_preview: &str,
        error: Option<&str>,
        sent_at: &str,
    ) -> Result<()> {
        let conn = self.connect()?;
        let preview: String = payload_preview.chars().take(500).collect();
        conn.execute(
            "INSERT INTO deliveries (digest_date, channel_id, status, content_hash, payload_preview, error, sent_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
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
        let runs_total: i64 =
            conn.query_row("SELECT COUNT(*) FROM bot_runs", [], |r| r.get(0))?;
        let mut stmt = conn.prepare_cached(
            "SELECT digest_date, channel_id, status, sent_at, error FROM deliveries ORDER BY id DESC LIMIT 10",
        )?;
        let d_rows = stmt.query_map([], |r| {
            Ok(DeliveryRow {
                digest_date: r.get("digest_date")?,
                channel_id: r.get("channel_id")?,
                status: r.get("status")?,
                sent_at: r.get("sent_at")?,
                error: r.get("error")?,
            })
        })?;
        let mut recent_deliveries = Vec::new();
        for d in d_rows {
            recent_deliveries.push(d?);
        }
        Ok(StatusSummary {
            db_path: self.db_path.display().to_string(),
            bots_total,
            runs_total,
            last_scheduled_run_date,
            recent_deliveries,
        })
    }

    pub fn list_bots(&self) -> Result<Vec<BotRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare_cached("SELECT * FROM bots ORDER BY created_at ASC, id ASC")?;
        let rows = stmt.query_map([], row_to_bot_record)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_bot(&self, bot_id: &str) -> Result<Option<BotRecord>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT * FROM bots WHERE id = ?",
            params![bot_id],
            row_to_bot_record,
        )
        .optional()
        .map_err(Into::into)
    }

    // ------------------------------------------------------------------
    // Tool registry
    // ------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_bot(
        &self,
        id: &str,
        name: &str,
        description: &str,
        bot_type: &str,
        enabled: bool,
        config: &BotConfig,
        now_iso: &str,
    ) -> Result<BotRecord> {
        self.upsert_bot_with_spec(
            id,
            name,
            description,
            bot_type,
            enabled,
            config,
            None,
            now_iso,
        )
    }

    /// Create or update a Bot together with its unified spec.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_bot_with_spec(
        &self,
        id: &str,
        name: &str,
        description: &str,
        bot_type: &str,
        enabled: bool,
        config: &BotConfig,
        spec: Option<&BotSpec>,
        now_iso: &str,
    ) -> Result<BotRecord> {
        crate::config::validate_safe_path_segment("Bot ID", id)?;
        config.execution.validate()?;
        let conn = self.connect()?;
        let cfg_json = encode(
            &conn,
            &format!("bots.config_json:{id}"),
            serde_json::to_string(config)?,
        )?;
        let spec_json = match spec {
            Some(s) => Some(encode(
                &conn,
                &format!("bots.spec_json:{id}"),
                serde_json::to_string(s)?,
            )?),
            None => None,
        };
        conn.execute(
            "INSERT INTO bots (id, name, description, bot_type, enabled, config_json, spec_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               description = excluded.description,
               bot_type = excluded.bot_type,
               enabled = excluded.enabled,
               config_json = excluded.config_json,
               spec_json = COALESCE(excluded.spec_json, bots.spec_json),
               updated_at = excluded.updated_at",
            params![id, name, description, bot_type, i32::from(enabled), cfg_json, spec_json, now_iso, now_iso],
        )?;
        drop(conn);
        self.get_bot(id)?
            .ok_or_else(|| anyhow::anyhow!("bot '{id}' not found after upsert"))
    }

    pub fn delete_bot(&self, bot_id: &str, now_iso: &str) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let session_paths = collect_pi_paths_from_column(
            &tx,
            "SELECT pi_session_path FROM bot_runs WHERE bot_id = ?1 AND pi_session_path IS NOT NULL",
            params![bot_id],
        )?;
        tx.execute(
            "DELETE FROM finding_deliveries WHERE finding_id IN (SELECT id FROM findings WHERE bot_id = ?)",
            params![bot_id],
        )?;
        tx.execute("DELETE FROM findings WHERE bot_id = ?", params![bot_id])?;
        tx.execute("DELETE FROM observations WHERE bot_id = ?", params![bot_id])?;
        tx.execute("DELETE FROM source_health WHERE bot_id = ?", params![bot_id])?;
        tx.execute("DELETE FROM scheduled_bot_attempts WHERE bot_id = ?", params![bot_id])?;
        tx.execute("DELETE FROM bot_run_daily_stats WHERE bot_id = ?", params![bot_id])?;
        tx.execute("DELETE FROM bot_runs WHERE bot_id = ?", params![bot_id])?;
        let changed = tx.execute("DELETE FROM bots WHERE id = ?", params![bot_id])?;
        if changed > 0 {
            let mut stmt = tx.prepare_cached("SELECT id, bot_ids_json FROM schedules")?;
            let rows: Vec<(String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            drop(stmt);
            for (sid, raw_ids) in rows {
                let mut list: Vec<String> = serde_json::from_str(&raw_ids).unwrap_or_default();
                let before = list.len();
                list.retain(|b| b != bot_id);
                if list.len() != before {
                    let next_json = serde_json::to_string(&list)?;
                    tx.execute(
                        "UPDATE schedules SET bot_ids_json = ?, updated_at = ? WHERE id = ?",
                        params![next_json, now_iso, sid],
                    )?;
                }
            }
            // INV-DB-03: Clear dangling downstream `chain_trigger` references pointing to deleted bot.
            let mut bstmt = tx.prepare_cached("SELECT id, config_json FROM bots")?;
            let bot_rows: Vec<(String, String)> = bstmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            drop(bstmt);
            for (other_id, raw_cfg) in bot_rows {
                if let Ok(decoded) = decode(&format!("bots.config_json:{other_id}"), raw_cfg) {
                    if let Ok(mut cfg) = serde_json::from_str::<BotConfig>(&decoded) {
                        if cfg
                            .chain_trigger
                            .as_ref()
                            .is_some_and(|t| t.upstream_bot_id.trim() == bot_id)
                        {
                            cfg.chain_trigger = None;
                            let next_cfg = serde_json::to_string(&cfg)?;
                            tx.execute(
                                "UPDATE bots SET config_json = ?, updated_at = ? WHERE id = ?",
                                params![next_cfg, now_iso, other_id],
                            )?;
                        }
                    }
                }
            }
        }
        tx.commit()?;
        if changed > 0 {
            remove_pi_session_files(session_paths);
        }
        Ok(changed > 0)
    }

    pub fn update_bot_last_run(
        &self,
        bot_id: &str,
        finished_at: &str,
        status: &str,
        focus_count: usize,
        secondary_count: usize,
        error: Option<&str>,
    ) -> Result<()> {
        let conn = self.connect()?;
        conn.execute(
            "UPDATE bots SET
               last_run_at = ?,
               last_status = ?,
               last_focus_count = ?,
               last_secondary_count = ?,
               last_error = ?,
               updated_at = ?
             WHERE id = ?",
            params![
                finished_at,
                status,
                focus_count as i64,
                secondary_count as i64,
                error,
                finished_at,
                bot_id
            ],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_bot_run(
        &self,
        bot_id: &str,
        schedule_id: Option<&str>,
        trigger_type: &str,
        started_at: &str,
        finished_at: &str,
        status: &str,
        digest_date: &str,
        window_start: &str,
        window_end: &str,
        focus_count: usize,
        secondary_count: usize,
        all_sources_failed: bool,
        output: &BotRunOutput,
        deliveries: &[DeliveryResult],
        error: Option<&str>,
    ) -> Result<i64> {
        let conn = self.connect()?;
        let output_json = serde_json::to_string(output)?;
        let slim_json = serde_json::to_string(&slim_output(output))?;
        let digest_search = digest_search_for_output(output);
        let preview = output.payload["observations"]
            .as_array()
            .and_then(|observations| observations.first())
            .and_then(|obs| {
                let fields = if status == "failed" {
                    ["stderr", "error", "stdout"]
                } else {
                    ["text", "stdout", "stderr"]
                };
                fields
                    .into_iter()
                    .filter_map(|field| obs["payload"][field].as_str())
                    .map(str::trim)
                    .find(|v| !v.is_empty())
            });
        let excerpt: String = preview
            .or(error)
            .unwrap_or(&output.summary)
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches('#')
            .trim()
            .chars()
            .take(180)
            .collect();
        let deliveries_json = serde_json::to_string(deliveries)?;
        let pi_paths = if output_json.contains("pi-session-") {
            let paths = crate::agent_cli::extract_pi_session_paths_from_digest_json(&output_json);
            (!paths.is_empty()).then(|| paths.join("\n"))
        } else {
            None
        };
        let cjk_tokens = extract_cjk_short_tokens(&excerpt, error);
        let mut conn = conn;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO bot_runs (
               bot_id, schedule_id, trigger_type, started_at, finished_at, status,
               digest_date, window_start, window_end, focus_count, secondary_count,
               all_sources_failed, digest_json, slim_json, digest_search, deliveries_json, error, excerpt, pi_session_path
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                bot_id,
                schedule_id,
                trigger_type,
                started_at,
                finished_at,
                status,
                digest_date,
                window_start,
                window_end,
                focus_count as i64,
                secondary_count as i64,
                i32::from(all_sources_failed),
                output_json,
                slim_json,
                digest_search,
                deliveries_json,
                error,
                excerpt,
                pi_paths
            ],
        )?;
        let run_id = tx.last_insert_rowid();
        if !cjk_tokens.is_empty() {
            let mut ins = tx.prepare_cached(
                "INSERT OR IGNORE INTO bot_runs_cjk_idx (token, run_id) VALUES (?1, ?2)",
            )?;
            for tok in cjk_tokens {
                ins.execute(params![tok, run_id])?;
            }
        }
        tx.commit()?;
        Ok(run_id)
    }

    pub fn update_bot_run_chain_meta(
        &self,
        run_id: i64,
        parent_run_id: Option<i64>,
        parent_bot_id: Option<&str>,
        root_run_id: Option<i64>,
        chain_depth: u8,
    ) -> Result<()> {
        let conn = self.connect()?;
        conn.execute(
            "UPDATE bot_runs SET parent_run_id = ?, parent_bot_id = ?, root_run_id = ?, chain_depth = ? WHERE id = ?",
            params![parent_run_id, parent_bot_id, root_run_id, chain_depth as i64, run_id],
        )?;
        Ok(())
    }

    pub fn get_bot_memory(&self, bot_id: &str) -> Result<Option<BotMemoryRecord>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT bot_id, summary_md, incidents_json, last_delta, last_run_id, updated_at
             FROM bot_memory WHERE bot_id = ?",
            params![bot_id],
            |r| {
                Ok(BotMemoryRecord {
                    bot_id: r.get("bot_id")?,
                    summary_md: r.get("summary_md")?,
                    incidents_json: r.get("incidents_json")?,
                    last_delta: r.get("last_delta")?,
                    last_run_id: r.get("last_run_id")?,
                    updated_at: r.get("updated_at")?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_bot_memory(
        &self,
        bot_id: &str,
        summary_md: &str,
        incidents_json: &str,
        last_delta: &str,
        last_run_id: Option<i64>,
        updated_at: &str,
    ) -> Result<BotMemoryRecord> {
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO bot_memory (bot_id, summary_md, incidents_json, last_delta, last_run_id, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(bot_id) DO UPDATE SET
               summary_md = excluded.summary_md,
               incidents_json = excluded.incidents_json,
               last_delta = excluded.last_delta,
               last_run_id = excluded.last_run_id,
               updated_at = excluded.updated_at",
            params![bot_id, summary_md, incidents_json, last_delta, last_run_id, updated_at],
        )?;
        Ok(BotMemoryRecord {
            bot_id: bot_id.to_string(),
            summary_md: summary_md.to_string(),
            incidents_json: incidents_json.to_string(),
            last_delta: last_delta.to_string(),
            last_run_id,
            updated_at: updated_at.to_string(),
        })
    }

    pub fn clear_bot_memory(&self, bot_id: &str) -> Result<bool> {
        let conn = self.connect()?;
        let changed = conn.execute("DELETE FROM bot_memory WHERE bot_id = ?", params![bot_id])?;
        Ok(changed > 0)
    }

    // The index never sends report bodies or full logs to the desktop.
    // Optimized: covering index for empty queries, WITHOUT ROWID CJK index for 1-2 char CJK,
    // and decoupled bot-name + FTS5 UNION for >=3 char queries (eliminating OR full-table scans).
    pub fn run_index(&self, query: &str) -> Result<Vec<RunIndexRecord>> {
        let q = query.trim();
        let conn = self.connect()?;
        let mut out = Vec::new();
        if q.is_empty() {
            let mut stmt = conn.prepare_cached(
                "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at,
                        r.is_read, r.starred, r.excerpt, r.focus_count
                 FROM bot_runs r INDEXED BY bot_runs_index_cov
                 WHERE r.bot_id IN (SELECT id FROM bots)
                 ORDER BY r.id DESC LIMIT ?1",
            )?;
            for row in stmt.query_map(params![RUN_INDEX_LIMIT], row_to_run_index_record)? {
                out.push(row?);
            }
            return Ok(out);
        }

        let q_lower = q.to_lowercase();
        let matching_bot_ids: Vec<String> = {
            let mut stmt = conn.prepare_cached("SELECT id, name FROM bots")?;
            let out: Vec<String> = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .filter_map(|r| r.ok())
                .filter(|(_, name)| name.to_lowercase().contains(&q_lower))
                .map(|(id, _)| id)
                .collect();
            out
        };

        let mut hit_ids: Vec<i64> = Vec::new();
        if q.chars().count() < 3 {
            let has_non_ascii = q.chars().any(|c| !c.is_ascii());
            if has_non_ascii {
                let mut stmt = conn.prepare_cached(
                    "SELECT run_id FROM bot_runs_cjk_idx WHERE token = ?1 ORDER BY run_id DESC LIMIT ?2",
                )?;
                for id in stmt.query_map(params![q_lower, RUN_INDEX_LIMIT], |r| r.get::<_, i64>(0))? {
                    hit_ids.push(id?);
                }
            } else {
                // Lightweight covering-index scan (avoids reading 300MB digest_json / digest_search blobs)
                let mut stmt = conn.prepare_cached(
                    "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at,
                            r.is_read, r.starred, r.excerpt, r.focus_count
                     FROM bot_runs r INDEXED BY bot_runs_index_cov
                     WHERE r.bot_id IN (SELECT id FROM bots)
                       AND (instr(lower(r.excerpt), ?1) > 0
                            OR instr(r.finished_at, ?2) > 0
                            OR r.bot_id IN (SELECT id FROM bots WHERE instr(lower(name), ?1) > 0))
                     ORDER BY r.id DESC LIMIT ?3",
                )?;
                for row in stmt.query_map(params![q_lower, q, RUN_INDEX_LIMIT], row_to_run_index_record)? {
                    out.push(row?);
                }
                return Ok(out);
            }
        } else {
            let phrase = format!("\"{}\"", q.replace('"', "\"\""));
            let mut stmt = conn.prepare_cached(
                "SELECT rowid FROM bot_runs_fts WHERE bot_runs_fts MATCH ?1 ORDER BY rowid DESC LIMIT ?2",
            )?;
            for id in stmt.query_map(params![phrase, RUN_INDEX_LIMIT], |r| r.get::<_, i64>(0))? {
                hit_ids.push(id?);
            }
        }

        for bot_id in &matching_bot_ids {
            let mut stmt = conn.prepare_cached(
                "SELECT id FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            for id in stmt.query_map(params![bot_id, RUN_INDEX_LIMIT], |r| r.get::<_, i64>(0))? {
                hit_ids.push(id?);
            }
        }
        if hit_ids.is_empty() {
            return Ok(out);
        }
        hit_ids.sort_unstable_by(|a, b| b.cmp(a));
        hit_ids.dedup();
        hit_ids.truncate(RUN_INDEX_LIMIT as usize);

        let mut stmt = conn.prepare_cached(
            "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at,
                    r.is_read, r.starred, r.excerpt, r.focus_count
             FROM bot_runs r
             WHERE r.id = ?1 AND EXISTS (SELECT 1 FROM bots b WHERE b.id = r.bot_id)",
        )?;
        for id in hit_ids {
            if let Some(rec) = stmt.query_row(params![id], row_to_run_index_record).optional()? {
                out.push(rec);
            }
        }
        Ok(out)
    }

    /// Computes exact Overview aggregates using persistent `bot_run_daily_stats`
    /// counters so totals and 14-day trends are unaffected by `RUN_INDEX_LIMIT` or
    /// automatic `max_runs_per_bot` retention pruning.
    pub fn overview_stats(&self, today: chrono::NaiveDate, days: usize) -> Result<OverviewStats> {
        let days = days.max(1);
        let start = today - chrono::Duration::days((days - 1) as i64);
        let start_str = start.format("%Y-%m-%d").to_string();
        let today_str = today.format("%Y-%m-%d").to_string();

        let conn = self.connect()?;

        // Uses partial index `bot_runs_unread_idx` without touching blob overflow pages.
        let unread: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM bot_runs br INDEXED BY bot_runs_unread_idx
                 WHERE br.is_read = 0 AND br.bot_id IN (SELECT id FROM bots)",
                [],
                |r| r.get::<_, i64>(0),
            )?
            .max(0) as usize;

        let mut totals = StatusCounts::default();
        let mut by_bot: HashMap<String, BotOverviewStats> = HashMap::new();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT s.bot_id,
                        COALESCE(SUM(s.ok_count), 0),
                        COALESCE(SUM(s.partial_count), 0),
                        COALESCE(SUM(s.failed_count), 0),
                        COALESCE(SUM(s.other_count), 0)
                 FROM bot_run_daily_stats s
                 INNER JOIN bots b ON b.id = s.bot_id
                 GROUP BY s.bot_id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as usize,
                    r.get::<_, i64>(3)?.max(0) as usize,
                    r.get::<_, i64>(4)?.max(0) as usize,
                ))
            })?;
            for row in rows {
                let (bot_id, ok_runs, partial_runs, failed_runs, other_runs) = row?;
                totals.ok += ok_runs;
                totals.partial += partial_runs;
                totals.failed += failed_runs;
                totals.other += other_runs;
                by_bot.insert(
                    bot_id,
                    BotOverviewStats {
                        total_runs: ok_runs + partial_runs + failed_runs + other_runs,
                        ok_runs,
                        partial_runs,
                        failed_runs,
                        ..Default::default()
                    },
                );
            }
        }

        let mut daily: Vec<(String, StatusCounts)> = (0..days)
            .map(|idx| {
                let d = start + chrono::Duration::days(idx as i64);
                (d.format("%Y-%m-%d").to_string(), StatusCounts::default())
            })
            .collect();
        let day_index: HashMap<String, usize> = daily
            .iter()
            .enumerate()
            .map(|(idx, (day, _))| (day.clone(), idx))
            .collect();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT s.day,
                        COALESCE(SUM(s.ok_count), 0),
                        COALESCE(SUM(s.partial_count), 0),
                        COALESCE(SUM(s.failed_count), 0),
                        COALESCE(SUM(s.other_count), 0)
                 FROM bot_run_daily_stats s
                 INNER JOIN bots b ON b.id = s.bot_id
                 WHERE s.day >= ?1 AND s.day <= ?2
                 GROUP BY s.day",
            )?;
            let rows = stmt.query_map(params![start_str, today_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as usize,
                    r.get::<_, i64>(3)?.max(0) as usize,
                    r.get::<_, i64>(4)?.max(0) as usize,
                ))
            })?;
            for row in rows {
                let (day, ok, partial, failed, other) = row?;
                if let Some(&idx) = day_index.get(&day) {
                    daily[idx].1.ok += ok;
                    daily[idx].1.partial += partial;
                    daily[idx].1.failed += failed;
                    daily[idx].1.other += other;
                }
            }
        }

        // Covering index per-bot LIMIT 12 (O(B * 12) instead of O(N log N) full-history window sort).
        {
            let bot_ids: Vec<String> = {
                let mut stmt = conn.prepare_cached("SELECT id FROM bots")?;
                let ids = stmt
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                ids
            };
            let mut stmt = conn.prepare_cached(
                "SELECT id, finished_at, status, focus_count
                 FROM bot_runs INDEXED BY bot_runs_bot_pulse_cov
                 WHERE bot_id = ?1
                 ORDER BY id DESC
                 LIMIT ?2",
            )?;
            for bot_id in bot_ids {
                let mut rows: Vec<(i64, String, String, i64)> = stmt
                    .query_map(params![bot_id, OVERVIEW_BOT_PULSE_RUNS as i64], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                if rows.is_empty() {
                    continue;
                }
                let entry = by_bot.entry(bot_id).or_default();
                let (latest_id, latest_finished_at, latest_status, latest_focus_count) = rows[0].clone();
                entry.latest_id = Some(latest_id);
                entry.latest_finished_at = Some(latest_finished_at);
                entry.latest_status = Some(latest_status);
                entry.latest_focus_count = latest_focus_count;
                rows.reverse(); // chronological order (oldest -> newest)
                entry.recent_statuses = rows.into_iter().map(|(_, _, s, _)| s).collect();
            }
        }

        Ok(OverviewStats {
            today: today_str,
            totals,
            unread,
            daily,
            by_bot,
        })
    }

    pub fn mark_run(
        &self,
        bot_id: &str,
        id: i64,
        read: Option<bool>,
        starred: Option<bool>,
    ) -> Result<()> {
        let count = self.connect()?.execute(
            "UPDATE bot_runs SET is_read=coalesce(?1,is_read),starred=coalesce(?2,starred) WHERE bot_id=?3 AND id=?4",
            params![read, starred, bot_id, id])?;
        anyhow::ensure!(count == 1, "该记录已被删除或清理");
        Ok(())
    }

    /// Mark all unread runs as read, optionally scoped to a single Bot.
    pub fn mark_all_runs_read(&self, bot_id: Option<&str>) -> Result<usize> {
        let conn = self.connect()?;
        let changed = match bot_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(bid) => conn.execute(
                "UPDATE bot_runs SET is_read = 1 WHERE is_read = 0 AND bot_id = ?",
                params![bid],
            )?,
            None => conn.execute("UPDATE bot_runs SET is_read = 1 WHERE is_read = 0", [])?,
        };
        Ok(changed)
    }

    pub fn get_run_by_id(&self, run_id: i64) -> Result<Option<BotRunRecord>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT * FROM bot_runs WHERE id = ?",
                params![run_id],
                row_to_bot_run_record,
            )
            .optional()?)
    }

    pub fn list_runs_filtered(
        &self,
        bot_id: Option<&str>,
        status: Option<&str>,
        limit: usize,
    ) -> Result<Vec<BotRunRecord>> {
        let conn = self.connect()?;
        let bid = bot_id.map(str::trim).filter(|s| !s.is_empty());
        let st = status.map(str::trim).filter(|s| !s.is_empty());
        let cap = limit.clamp(1, 500) as i64;
        let mut out = Vec::new();
        match (bid, st) {
            (Some(b), Some(s)) => {
                let mut stmt = conn.prepare_cached(
                    "SELECT * FROM bot_runs WHERE bot_id = ?1 AND status = ?2 ORDER BY id DESC LIMIT ?3",
                )?;
                for r in stmt.query_map(params![b, s, cap], row_to_bot_run_record)? {
                    out.push(r?);
                }
            }
            (Some(b), None) => {
                let mut stmt = conn.prepare_cached(
                    "SELECT * FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2",
                )?;
                for r in stmt.query_map(params![b, cap], row_to_bot_run_record)? {
                    out.push(r?);
                }
            }
            (None, Some(s)) => {
                let mut stmt = conn.prepare_cached(
                    "SELECT * FROM bot_runs WHERE status = ?1 ORDER BY id DESC LIMIT ?2",
                )?;
                for r in stmt.query_map(params![s, cap], row_to_bot_run_record)? {
                    out.push(r?);
                }
            }
            (None, None) => {
                let mut stmt =
                    conn.prepare_cached("SELECT * FROM bot_runs ORDER BY id DESC LIMIT ?1")?;
                for r in stmt.query_map(params![cap], row_to_bot_run_record)? {
                    out.push(r?);
                }
            }
        }
        Ok(out)
    }

    pub fn get_bot_run(&self, bot_id: &str, run_id: i64) -> Result<Option<BotRunRecord>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT * FROM bot_runs WHERE bot_id = ? AND id = ?",
                params![bot_id, run_id],
                row_to_bot_run_record,
            )
            .optional()?)
    }

    pub fn list_bot_runs(&self, bot_id: &str, limit: usize) -> Result<Vec<BotRunRecord>> {
        let conn = self.connect()?;
        let mut stmt =
            conn.prepare_cached("SELECT * FROM bot_runs WHERE bot_id = ? ORDER BY id DESC LIMIT ?")?;
        let rows = stmt.query_map(params![bot_id, limit.max(1) as i64], row_to_bot_run_record)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn sync_bot_last_run_from_history(conn: &Connection, bot_id: &str) -> Result<()> {
        let latest = conn
            .query_row(
                "SELECT finished_at, status, focus_count, secondary_count, error
                 FROM bot_runs WHERE bot_id = ? ORDER BY id DESC LIMIT 1",
                params![bot_id],
                |r| {
                    Ok((
                        r.get::<_, String>("finished_at")?,
                        r.get::<_, String>("status")?,
                        r.get::<_, i64>("focus_count")?,
                        r.get::<_, i64>("secondary_count")?,
                        r.get::<_, Option<String>>("error")?,
                    ))
                },
            )
            .optional()?;

        if let Some((finished_at, status, focus_count, secondary_count, error)) = latest {
            conn.execute(
                "UPDATE bots SET
                   last_run_at = ?,
                   last_status = ?,
                   last_focus_count = ?,
                   last_secondary_count = ?,
                   last_error = ?
                 WHERE id = ?",
                params![
                    finished_at,
                    status,
                    focus_count,
                    secondary_count,
                    error,
                    bot_id
                ],
            )?;
        } else {
            conn.execute(
                "UPDATE bots SET
                   last_run_at = NULL,
                   last_status = NULL,
                   last_focus_count = 0,
                   last_secondary_count = 0,
                   last_error = NULL
                 WHERE id = ?",
                params![bot_id],
            )?;
        }
        Ok(())
    }

    pub fn list_active_pi_session_paths(&self) -> Result<HashSet<PathBuf>> {
        let conn = self.connect()?;
        let paths = collect_pi_paths_from_column(
            &conn,
            "SELECT pi_session_path FROM bot_runs INDEXED BY bot_runs_pi_session_idx WHERE pi_session_path IS NOT NULL",
            [],
        )?;
        Ok(paths.into_iter().collect())
    }

    pub fn delete_bot_run(&self, bot_id: &str, run_id: i64) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let target_meta: Option<(String, String)> = tx
            .query_row(
                "SELECT
                   CASE WHEN length(finished_at) >= 10 THEN substr(finished_at, 1, 10) ELSE digest_date END,
                   status
                 FROM bot_runs
                 WHERE id = ? AND bot_id = ?",
                params![run_id, bot_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let session_paths = collect_pi_paths_from_column(
            &tx,
            "SELECT pi_session_path FROM bot_runs WHERE id = ?1 AND bot_id = ?2 AND pi_session_path IS NOT NULL",
            params![run_id, bot_id],
        )?;
        let changed = tx.execute(
            "DELETE FROM bot_runs WHERE id = ? AND bot_id = ?",
            params![run_id, bot_id],
        )?;
        if changed > 0 {
            if let Some((day, status)) = target_meta {
                if day.len() == 10 {
                    let (d_ok, d_partial, d_failed, d_other) = match status.as_str() {
                        "ok" => (1i64, 0i64, 0i64, 0i64),
                        "partial" => (0, 1, 0, 0),
                        "failed" => (0, 0, 1, 0),
                        _ => (0, 0, 0, 1),
                    };
                    tx.execute(
                        "UPDATE bot_run_daily_stats
                         SET ok_count = MAX(0, ok_count - ?1),
                             partial_count = MAX(0, partial_count - ?2),
                             failed_count = MAX(0, failed_count - ?3),
                             other_count = MAX(0, other_count - ?4)
                         WHERE bot_id = ?5 AND day = ?6",
                        params![d_ok, d_partial, d_failed, d_other, bot_id, day],
                    )?;
                    tx.execute(
                        "DELETE FROM bot_run_daily_stats
                         WHERE bot_id = ?1 AND day = ?2
                           AND ok_count + partial_count + failed_count + other_count = 0",
                        params![bot_id, day],
                    )?;
                }
            }
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        if changed > 0 {
            remove_pi_session_files(session_paths);
        }
        Ok(changed > 0)
    }

    pub fn clear_bot_runs(&self, bot_id: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let session_paths = collect_pi_paths_from_column(
            &tx,
            "SELECT pi_session_path FROM bot_runs WHERE bot_id = ?1 AND pi_session_path IS NOT NULL",
            params![bot_id],
        )?;
        let changed = tx.execute("DELETE FROM bot_runs WHERE bot_id = ?", params![bot_id])?;
        tx.execute("DELETE FROM bot_run_daily_stats WHERE bot_id = ?", params![bot_id])?;
        if changed > 0 {
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        if changed > 0 {
            remove_pi_session_files(session_paths);
        }
        Ok(changed)
    }

    pub fn prune_bot_runs(&self, bot_id: &str, keep_latest: usize) -> Result<usize> {
        if keep_latest == 0 {
            return Ok(0);
        }
        let keep_i64 = i64::try_from(keep_latest).unwrap_or(i64::MAX);
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let session_paths = collect_pi_paths_from_column(
            &tx,
            "SELECT pi_session_path FROM bot_runs
             WHERE bot_id = ?1 AND starred = 0 AND pi_session_path IS NOT NULL
               AND id NOT IN (SELECT id FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2)",
            params![bot_id, keep_i64],
        )?;
        let changed = tx.execute(
            "DELETE FROM bot_runs
             WHERE bot_id = ?1 AND starred = 0
               AND id NOT IN (SELECT id FROM bot_runs WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2)",
            params![bot_id, keep_i64],
        )?;
        if changed > 0 {
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        if changed > 0 {
            remove_pi_session_files(session_paths);
        }
        Ok(changed)
    }

    pub fn get_latest_bot_runs_map(&self) -> Result<HashMap<String, BotRunRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare_cached(
            "SELECT br.* FROM bot_runs br
             INNER JOIN (SELECT bot_id, MAX(id) AS max_id FROM bot_runs GROUP BY bot_id) m
               ON br.id = m.max_id",
        )?;
        let rows = stmt.query_map([], row_to_bot_run_record)?;
        let mut map = HashMap::new();
        for r in rows {
            let rec = r?;
            map.insert(rec.bot_id.clone(), rec);
        }
        Ok(map)
    }

    /// Lightweight variant for workspace bootstrap: preserves status, findings, delta, and
    /// metadata while stripping bulky markdown/stdout/stderr/text payloads for lazy hydration.
    pub fn get_latest_bot_runs_slim_map(&self) -> Result<HashMap<String, BotRunRecord>> {
        let conn = self.connect()?;
        let mut map = HashMap::new();
        let mut fallback: Vec<(String, i64)> = Vec::new();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT br.id, br.bot_id, br.schedule_id, br.trigger_type, br.started_at,
                        br.finished_at, br.status, br.digest_date, br.window_start, br.window_end,
                        br.focus_count, br.secondary_count, br.all_sources_failed, br.slim_json,
                        br.deliveries_json, br.error, br.parent_run_id, br.parent_bot_id,
                        br.root_run_id, br.chain_depth
                 FROM bot_runs br
                 INNER JOIN (SELECT bot_id, MAX(id) AS max_id FROM bot_runs GROUP BY bot_id) m
                   ON br.id = m.max_id",
            )?;
            let rows = stmt.query_map([], row_to_slim_bot_run_record)?;
            for row in rows {
                let (rec, needs_fallback) = row?;
                if needs_fallback {
                    fallback.push((rec.bot_id.clone(), rec.id));
                }
                map.insert(rec.bot_id.clone(), rec);
            }
        }
        if !fallback.is_empty() {
            let mut update =
                conn.prepare_cached("UPDATE bot_runs SET slim_json = ? WHERE id = ?")?;
            for (bot_id, id) in fallback {
                let full = conn.query_row(
                    "SELECT * FROM bot_runs WHERE id = ?",
                    params![id],
                    row_to_bot_run_record,
                )?;
                let slim_json =
                    serde_json::to_string(&slim_output(&full.output)).unwrap_or_default();
                update.execute(params![slim_json, id])?;
                let mut rec = full;
                slim_bot_run(&mut rec);
                map.insert(bot_id, rec);
            }
        }
        Ok(map)
    }

    pub fn list_schedules(&self) -> Result<Vec<ScheduleRecord>> {
        let conn = self.connect()?;
        let mut stmt =
            conn.prepare_cached("SELECT * FROM schedules ORDER BY hour ASC, minute ASC, id ASC")?;
        let rows = stmt.query_map([], row_to_schedule_record)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_schedule(&self, schedule_id: &str) -> Result<Option<ScheduleRecord>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT * FROM schedules WHERE id = ?",
            params![schedule_id],
            row_to_schedule_record,
        )
        .optional()
        .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_schedule(
        &self,
        id: &str,
        name: &str,
        enabled: bool,
        hour: u32,
        minute: u32,
        weekdays: &[u8],
        bot_ids: &[String],
        now_iso: &str,
    ) -> Result<ScheduleRecord> {
        self.upsert_recurring_schedule(
            id, name, enabled, hour, minute, weekdays, bot_ids, now_iso, "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_recurring_schedule(
        &self,
        id: &str,
        name: &str,
        enabled: bool,
        hour: u32,
        minute: u32,
        weekdays: &[u8],
        bot_ids: &[String],
        now_iso: &str,
        recurrence: &str,
    ) -> Result<ScheduleRecord> {
        crate::recurrence::validate(recurrence, hour, minute, now_iso)?;
        let mut conn = self.connect()?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let clamped_hour = hour.min(23) as i64;
        let clamped_minute = minute.min(59) as i64;
        let weekdays_json = serde_json::to_string(weekdays)?;
        let bot_ids_json = serde_json::to_string(bot_ids)?;

        let prev: Option<(i64, i64, String, String)> = tx
            .query_row(
                "SELECT hour, minute, weekdays_json, recurrence FROM schedules WHERE id = ?",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let mut norm_new_wds: Vec<u8> = weekdays.to_vec();
        norm_new_wds.sort_unstable();
        norm_new_wds.dedup();
        let timing_changed = prev.as_ref().is_some_and(|(h, m, w, rule)| {
            let mut norm_old_wds: Vec<u8> = serde_json::from_str(w).unwrap_or_default();
            norm_old_wds.sort_unstable();
            norm_old_wds.dedup();
            rule != recurrence || *h != clamped_hour || *m != clamped_minute || norm_old_wds != norm_new_wds
        });

        if timing_changed {
            tx.execute(
                "DELETE FROM scheduled_bot_attempts WHERE schedule_id = ?",
                [id],
            )?;
            tx.execute(
                "UPDATE schedules SET
                   name = ?,
                   enabled = ?,
                   hour = ?,
                   minute = ?,
                   weekdays_json = ?,
                   bot_ids_json = ?,
                   last_run_date = NULL,
                   updated_at = ?
                 WHERE id = ?",
                params![
                    name,
                    i32::from(enabled),
                    clamped_hour,
                    clamped_minute,
                    weekdays_json,
                    bot_ids_json,
                    now_iso,
                    id
                ],
            )?;
        } else {
            tx.execute(
                "INSERT INTO schedules (id, name, enabled, hour, minute, weekdays_json, bot_ids_json, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET
                   name = excluded.name,
                   enabled = excluded.enabled,
                   hour = excluded.hour,
                   minute = excluded.minute,
                   weekdays_json = excluded.weekdays_json,
                   bot_ids_json = excluded.bot_ids_json,
                   updated_at = excluded.updated_at",
                params![
                    id,
                    name,
                    i32::from(enabled),
                    clamped_hour,
                    clamped_minute,
                    weekdays_json,
                    bot_ids_json,
                    now_iso,
                    now_iso
                ],
            )?;
        }
        tx.execute(
            "UPDATE schedules SET recurrence=? WHERE id=?",
            params![recurrence, id],
        )?;
        tx.commit()?;
        drop(conn);
        self.get_schedule(id)?
            .ok_or_else(|| anyhow::anyhow!("schedule '{id}' not found after upsert"))
    }

    pub fn set_schedule_enabled(
        &self,
        schedule_id: &str,
        enabled: bool,
        now_iso: &str,
    ) -> Result<bool> {
        let conn = self.connect()?;
        let changed = conn.execute(
            "UPDATE schedules SET enabled = ?, updated_at = ? WHERE id = ?",
            params![i32::from(enabled), now_iso, schedule_id],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_schedule(&self, schedule_id: &str) -> Result<bool> {
        let conn = self.connect()?;
        let changed = conn.execute("DELETE FROM schedules WHERE id = ?", params![schedule_id])?;
        Ok(changed > 0)
    }

    pub(crate) fn schedule_attempt_status(
        &self,
        schedule_id: &str,
        date: &str,
        bot_id: &str,
    ) -> Result<Option<String>> {
        Ok(self.connect()?.query_row(
            "SELECT status FROM scheduled_bot_attempts WHERE schedule_id = ? AND run_date = ? AND bot_id = ?",
            params![schedule_id, date, bot_id],
            |row| row.get(0),
        ).optional()?)
    }

    pub(crate) fn start_schedule_attempt(
        &self,
        schedule: &ScheduleRecord,
        date: &str,
        bot_id: &str,
    ) -> Result<bool> {
        Ok(self.connect()?.execute(
            "INSERT INTO scheduled_bot_attempts (schedule_id, run_date, bot_id, status)
             SELECT id, ?, ?, 'running' FROM schedules
             WHERE id = ? AND enabled = 1 AND updated_at = ?
             ON CONFLICT DO NOTHING",
            params![date, bot_id, schedule.id, schedule.updated_at],
        )? != 0)
    }

    pub(crate) fn finish_schedule_attempt(
        &self,
        schedule_id: &str,
        date: &str,
        bot_id: &str,
        status: &str,
    ) -> Result<()> {
        self.connect()?.execute(
            "UPDATE scheduled_bot_attempts SET status = ?
             WHERE schedule_id = ? AND run_date = ? AND bot_id = ?",
            params![status, schedule_id, date, bot_id],
        )?;
        Ok(())
    }

    pub(crate) fn finish_scheduled_occurrence(
        &self,
        schedule: &ScheduleRecord,
        date: &str,
        now: &str,
        status: &str,
    ) -> Result<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE schedules SET last_run_date = ?, last_run_at = ?, last_status = ?,
             enabled = CASE WHEN recurrence LIKE 'once:%' THEN 0 ELSE enabled END
             WHERE id = ? AND updated_at = ? AND enabled = 1",
            params![date, now, status, schedule.id, schedule.updated_at],
        )?;
        if changed != 0 {
            tx.execute(
                "DELETE FROM scheduled_bot_attempts WHERE schedule_id = ? AND run_date < ?",
                params![schedule.id, date],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn mark_schedule_run(
        &self,
        schedule_id: &str,
        digest_date: &str,
        run_at_iso: &str,
        status: &str,
    ) -> Result<()> {
        let conn = self.connect()?;
        conn.execute(
            "UPDATE schedules SET last_run_date = ?, last_run_at = ?, last_status = ?, updated_at = ? WHERE id = ?",
            params![digest_date, run_at_iso, status, run_at_iso, schedule_id],
        )?;
        Ok(())
    }

    pub fn mark_schedule_manual_run(
        &self,
        schedule_id: &str,
        run_at_iso: &str,
        status: &str,
    ) -> Result<()> {
        let conn = self.connect()?;
        conn.execute(
            "UPDATE schedules SET last_run_at = ?, last_status = ? WHERE id = ?",
            params![run_at_iso, status, schedule_id],
        )?;
        Ok(())
    }
}

// ============================================================================
// Observation / Finding storage
//
// Observations are written first, judgment reads them back. Keeping the two
// separate is what makes "would this rule have fired last week?" answerable.
// ============================================================================

fn row_to_observation(r: &rusqlite::Row<'_>) -> rusqlite::Result<Observation> {
    let payload: String = r.get("payload_json")?;
    Ok(Observation {
        id: r.get("id")?,
        bot_id: r.get("bot_id")?,
        source_id: r.get("source_id")?,
        adapter: r.get("adapter")?,
        subject: r.get("subject")?,
        kind: r.get("kind")?,
        observed_at: r.get("observed_at")?,
        fingerprint: r.get("fingerprint")?,
        payload: serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null),
    })
}

fn row_to_finding(r: &rusqlite::Row<'_>) -> rusqlite::Result<Finding> {
    let attrs: String = r.get("attributes_json")?;
    let sev: String = r.get("severity")?;
    let prov: String = r.get("provenance")?;
    Ok(Finding {
        id: r.get("id")?,
        bot_id: r.get("bot_id")?,
        kind: r.get("kind")?,
        subject: r.get("subject")?,
        severity: Severity::parse(&sev),
        title: r.get("title")?,
        summary: r.get("summary")?,
        url: r.get("url")?,
        attributes: serde_json::from_str(&attrs).unwrap_or(serde_json::Value::Null),
        confidence: r.get::<_, f64>("confidence")? as f32,
        provenance: Provenance::parse(&prov),
        state: r.get("state")?,
        fingerprint: r.get("fingerprint")?,
        first_seen_at: r.get("first_seen_at")?,
        last_seen_at: r.get("last_seen_at")?,
    })
}

impl Database {
    /// Persist a batch of raw observations for one source.
    /// Returns them with their assigned row ids and fingerprints.
    pub fn save_observations(
        &self,
        bot_id: &str,
        source_id: &str,
        adapter: &str,
        raws: &[RawObservation],
        observed_at: &str,
    ) -> Result<Vec<Observation>> {
        if raws.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let mut out = Vec::with_capacity(raws.len());
        for raw in raws {
            let payload_json = serde_json::to_string(&raw.payload)?;
            let fingerprint = raw.fingerprint();
            tx.execute(
                "INSERT INTO observations (bot_id, source_id, adapter, subject, kind, observed_at, fingerprint, payload_json)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                params![bot_id, source_id, adapter, raw.subject, raw.kind, observed_at, fingerprint, payload_json],
            )?;
            out.push(Observation {
                id: tx.last_insert_rowid(),
                bot_id: bot_id.to_string(),
                source_id: source_id.to_string(),
                adapter: adapter.to_string(),
                subject: raw.subject.clone(),
                kind: raw.kind.clone(),
                observed_at: observed_at.to_string(),
                fingerprint,
                payload: raw.payload.clone(),
            });
        }
        tx.commit()?;
        Ok(out)
    }

    pub fn list_observations(&self, bot_id: &str, since: &str) -> Result<Vec<Observation>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM observations WHERE bot_id = ? AND observed_at >= ? ORDER BY observed_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![bot_id, since], row_to_observation)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub(crate) fn observations_before(
        &self,
        first: &Observation,
        limit: usize,
    ) -> Result<Vec<Observation>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM observations
             WHERE bot_id = ? AND source_id = ? AND subject = ? AND (? = 0 OR id < ?)
             ORDER BY id DESC LIMIT ?",
        )?;
        let rows = stmt.query_map(
            params![
                first.bot_id,
                first.source_id,
                first.subject,
                first.id,
                first.id,
                limit as i64
            ],
            row_to_observation,
        )?;
        let mut history = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        history.reverse();
        Ok(history)
    }

    /// The most recent observation of `subject` strictly before `before_iso`.
    /// Drives `is_new` / `changed` predicates.
    pub fn previous_observation(
        &self,
        bot_id: &str,
        subject: &str,
        before_iso: &str,
    ) -> Result<Option<Observation>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT * FROM observations
             WHERE bot_id = ? AND subject = ? AND observed_at < ?
             ORDER BY observed_at DESC, id DESC LIMIT 1",
            params![bot_id, subject, before_iso],
            row_to_observation,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Upsert findings. Existing rows keep their `first_seen_at` and state.
    pub fn upsert_findings(&self, findings: &[Finding]) -> Result<()> {
        if findings.is_empty() {
            return Ok(());
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        for f in findings {
            let attrs = serde_json::to_string(&f.attributes)?;
            tx.execute(
                "INSERT INTO findings (
                   id, bot_id, kind, subject, severity, title, summary, url,
                   attributes_json, confidence, provenance, state, fingerprint,
                   first_seen_at, last_seen_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET
                   severity = excluded.severity,
                   title = excluded.title,
                   summary = excluded.summary,
                   url = excluded.url,
                   attributes_json = excluded.attributes_json,
                   confidence = excluded.confidence,
                   provenance = excluded.provenance,
                   fingerprint = excluded.fingerprint,
                   last_seen_at = excluded.last_seen_at",
                params![
                    f.id,
                    f.bot_id,
                    f.kind,
                    f.subject,
                    f.severity.as_str(),
                    f.title,
                    f.summary,
                    f.url,
                    attrs,
                    f.confidence as f64,
                    f.provenance.as_str(),
                    f.state,
                    f.fingerprint,
                    f.first_seen_at,
                    f.last_seen_at
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_findings(&self, bot_id: &str, limit: usize) -> Result<Vec<Finding>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare_cached(
            "SELECT * FROM findings WHERE bot_id = ? ORDER BY last_seen_at DESC LIMIT ?",
        )?;
        let rows = stmt.query_map(params![bot_id, limit as i64], row_to_finding)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Set the triage state ("new" | "seen" | "acknowledged" | "dismissed").
    pub fn set_finding_state(&self, finding_id: &str, state: &str) -> Result<bool> {
        let conn = self.connect()?;
        let changed = conn.execute(
            "UPDATE findings SET state = ? WHERE id = ?",
            params![state, finding_id],
        )?;
        Ok(changed > 0)
    }

    /// De-duplication keyed on content, not calendar day: a genuinely new
    /// fingerprint must always be delivered, a repeat must never be.
    pub fn finding_delivery_seen(
        &self,
        finding_id: &str,
        channel: &str,
        fingerprint: &str,
    ) -> Result<bool> {
        let conn = self.connect()?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM finding_deliveries WHERE finding_id = ? AND channel = ? AND fingerprint = ?",
                params![finding_id, channel, fingerprint],
                |r| r.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    /// Return the most recent delivery timestamp for `(finding_id, channel)` across all fingerprints,
    /// parsed as RFC 3339 so comparisons stay accurate even across timezone offset changes.
    pub fn latest_finding_delivery_at(
        &self,
        finding_id: &str,
        channel: &str,
    ) -> Result<Option<chrono::DateTime<chrono::FixedOffset>>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT sent_at FROM finding_deliveries
             WHERE finding_id = ? AND channel = ?
             ORDER BY sent_at DESC
             LIMIT 20",
        )?;
        let rows = stmt.query_map(params![finding_id, channel], |r| r.get::<_, String>(0))?;
        let mut latest: Option<chrono::DateTime<chrono::FixedOffset>> = None;
        for row in rows {
            let raw = row?;
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw.trim()) {
                if latest.is_none_or(|prev| dt.timestamp() > prev.timestamp()) {
                    latest = Some(dt);
                }
            }
        }
        Ok(latest)
    }

    pub fn record_finding_delivery(
        &self,
        finding_id: &str,
        channel: &str,
        fingerprint: &str,
        sent_at: &str,
    ) -> Result<()> {
        let conn = self.connect()?;
        conn.execute(
            "INSERT OR REPLACE INTO finding_deliveries (finding_id, channel, fingerprint, sent_at)
             VALUES (?, ?, ?, ?)",
            params![finding_id, channel, fingerprint, sent_at],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Source backoff
    // ------------------------------------------------------------------

    pub fn source_next_attempt(&self, bot_id: &str, source_id: &str) -> Result<Option<String>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT next_attempt_at FROM source_health WHERE bot_id = ? AND source_id = ?",
            params![bot_id, source_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(|o| o.flatten())
        .map_err(Into::into)
    }

    pub fn mark_source_ok(&self, bot_id: &str, source_id: &str, now_iso: &str) -> Result<()> {
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO source_health (bot_id, source_id, consecutive_fails, next_attempt_at, last_error, updated_at)
             VALUES (?, ?, 0, NULL, NULL, ?)
             ON CONFLICT(bot_id, source_id) DO UPDATE SET
               consecutive_fails = 0, next_attempt_at = NULL, last_error = NULL, updated_at = excluded.updated_at",
            params![bot_id, source_id, now_iso],
        )?;
        Ok(())
    }

    /// Record a failure and return the backoff delay in seconds.
    /// Exponential from the source cadence, capped at one hour.
    pub fn mark_source_failed(
        &self,
        bot_id: &str,
        source_id: &str,
        error: &str,
        now_iso: &str,
        now: chrono::DateTime<chrono::FixedOffset>,
        every_seconds: u64,
    ) -> Result<u64> {
        let conn = self.connect()?;
        let prev: i64 = conn
            .query_row(
                "SELECT consecutive_fails FROM source_health WHERE bot_id = ? AND source_id = ?",
                params![bot_id, source_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        // Kani-verified safe backoff shift (INV-DB-06)
        let fails = prev.max(0).saturating_add(1);
        let shift = (fails.min(6)) as u32;
        let base = every_seconds.clamp(60, 86_400) as i64;
        let delay = base.saturating_mul(1i64 << shift).min(3600);
        let next = crate::config::format_local_sec(now + chrono::Duration::seconds(delay));
        conn.execute(
            "INSERT INTO source_health (bot_id, source_id, consecutive_fails, next_attempt_at, last_error, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(bot_id, source_id) DO UPDATE SET
               consecutive_fails = excluded.consecutive_fails,
               next_attempt_at = excluded.next_attempt_at,
               last_error = excluded.last_error,
               updated_at = excluded.updated_at",
            params![bot_id, source_id, fails, next, error, now_iso],
        )?;
        Ok(delay as u64)
    }

    /// Retention: drop observations older than the given timestamp.
    pub fn prune_observations(&self, older_than_iso: &str) -> Result<usize> {
        let conn = self.connect()?;
        let changed = conn.execute(
            "DELETE FROM observations WHERE observed_at < ?",
            params![older_than_iso],
        )?;
        Ok(changed)
    }

    /// Retention: drop non-starred runs older than `older_than_iso`, always preserving
    /// the single most recent run per Bot. Daily summary counters remain intact.
    pub fn prune_bot_runs_older_than(&self, older_than_iso: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let affected_bots: Vec<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT DISTINCT bot_id FROM bot_runs
                 WHERE starred = 0 AND finished_at < ?1
                   AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)",
            )?;
            let rows = stmt.query_map(params![older_than_iso], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if affected_bots.is_empty() {
            return Ok(0);
        }
        let session_paths = collect_pi_paths_from_column(
            &tx,
            "SELECT pi_session_path FROM bot_runs
             WHERE starred = 0 AND finished_at < ?1 AND pi_session_path IS NOT NULL
               AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)",
            params![older_than_iso],
        )?;
        let changed = tx.execute(
            "DELETE FROM bot_runs
             WHERE starred = 0 AND finished_at < ?1
               AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)",
            params![older_than_iso],
        )?;
        if changed > 0 {
            for bot_id in &affected_bots {
                Self::sync_bot_last_run_from_history(&tx, bot_id)?;
            }
        }
        tx.commit()?;
        if changed > 0 {
            remove_pi_session_files(session_paths);
        }
        Ok(changed)
    }

    /// Retention: drop findings not seen since `older_than_iso` (and their delivery ledger rows).
    pub fn prune_findings_older_than(&self, older_than_iso: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM finding_deliveries
             WHERE finding_id IN (SELECT id FROM findings WHERE last_seen_at < ?1)",
            params![older_than_iso],
        )?;
        let changed = tx.execute(
            "DELETE FROM findings WHERE last_seen_at < ?1",
            params![older_than_iso],
        )?;
        tx.commit()?;
        Ok(changed)
    }

    /// Retention: drop delivery ledger records sent before `older_than_iso` while preserving
    /// active fingerprint dedupe rows whose finding is still current (INV-DB-04).
    pub fn prune_deliveries_older_than(&self, older_than_iso: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let a = tx.execute(
            "DELETE FROM finding_deliveries
             WHERE sent_at < ?1
               AND NOT EXISTS (
                 SELECT 1 FROM findings f
                 WHERE f.id = finding_deliveries.finding_id
                   AND f.fingerprint = finding_deliveries.fingerprint
                   AND f.last_seen_at >= ?1
               )",
            params![older_than_iso],
        )?;
        let b = tx.execute(
            "DELETE FROM deliveries WHERE sent_at < ?1",
            params![older_than_iso],
        )?;
        tx.commit()?;
        Ok(a + b)
    }

    /// Enforce a soft database file-size budget by estimating reclaimable bytes in one pass,
    /// batch-deleting oldest non-starred runs (always preserving latest per Bot), and running
    /// incremental space reclamation once per pass.
    pub fn prune_runs_to_db_budget(&self, max_db_bytes: u64) -> Result<usize> {
        if max_db_bytes == 0 {
            return Ok(0);
        }
        {
            let conn = self.connect()?;
            conn.execute_batch("PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(TRUNCATE);")?;
        }
        let mut stats = self.storage_stats()?;
        if stats.db_bytes <= max_db_bytes {
            return Ok(0);
        }
        let mut total_deleted = 0usize;
        for _ in 0..3 {
            let excess = stats.db_bytes.saturating_sub(max_db_bytes);
            if excess == 0 {
                break;
            }
            let target_raw_bytes = (excess / 2).max(1);
            let (deleted, session_paths) = {
                let mut conn = self.connect()?;
                let tx = conn.transaction()?;
                let candidates: Vec<(i64, String, Option<String>, u64)> = {
                    let mut stmt = tx.prepare_cached(
                        "SELECT id, bot_id, pi_session_path,
                                length(digest_json) + length(slim_json) + length(digest_search)
                         FROM bot_runs
                         WHERE starred = 0
                           AND id NOT IN (SELECT MAX(id) FROM bot_runs GROUP BY bot_id)
                         ORDER BY id ASC",
                    )?;
                    let list = stmt
                        .query_map([], |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, Option<String>>(2)?,
                                r.get::<_, i64>(3)?.max(0) as u64,
                            ))
                        })?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    list
                };
                if candidates.is_empty() {
                    break;
                }
                let mut chosen_ids: Vec<i64> = Vec::new();
                let mut affected_bots: HashSet<String> = HashSet::new();
                let mut sessions: Vec<PathBuf> = Vec::new();
                let mut acc_bytes: u64 = 0;
                for (id, bot_id, pi_col, bytes) in candidates {
                    chosen_ids.push(id);
                    affected_bots.insert(bot_id);
                    if let Some(raw) = pi_col {
                        for line in raw.lines().filter(|s| !s.is_empty()) {
                            sessions.push(PathBuf::from(line));
                        }
                    }
                    acc_bytes = acc_bytes.saturating_add(bytes.max(512));
                    if acc_bytes >= target_raw_bytes && chosen_ids.len() >= 64 {
                        break;
                    }
                }
                let mut changed = 0usize;
                {
                    let mut del = tx.prepare_cached("DELETE FROM bot_runs WHERE id = ?1")?;
                    for id in &chosen_ids {
                        changed += del.execute(params![id])?;
                    }
                }
                if changed > 0 {
                    for bot_id in &affected_bots {
                        Self::sync_bot_last_run_from_history(&tx, bot_id)?;
                    }
                }
                tx.commit()?;
                (changed, sessions)
            };
            if deleted == 0 {
                break;
            }
            remove_pi_session_files(session_paths);
            total_deleted += deleted;
            {
                let conn = self.connect()?;
                conn.execute_batch("PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(TRUNCATE);")?;
            }
            stats = self.storage_stats()?;
            if stats.db_bytes <= max_db_bytes {
                break;
            }
        }
        Ok(total_deleted)
    }
}

fn normalize_bot_type(raw: &str) -> String {
    raw.trim().to_string()
}

/// Whether `bot_type` is one this build knows how to execute.
/// `custom` is a valid stored type but is not runnable until a capability is chosen.
pub fn is_runnable_bot_type(raw: &str) -> bool {
    matches!(normalize_bot_type(raw).as_str(), "cli_task" | "agent_task")
}

fn row_to_bot_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotRecord> {
    let cfg_str = decode(
        &format!("bots.config_json:{}", r.get::<_, String>("id")?),
        r.get("config_json")?,
    )?;
    let raw_type: String = r.get("bot_type")?;
    let bot_type = normalize_bot_type(&raw_type);
    let config = serde_json::from_str::<BotConfig>(&cfg_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let spec: Option<BotSpec> = r
        .get::<_, Option<String>>("spec_json")?
        .map(|raw| {
            decode(
                &format!("bots.spec_json:{}", r.get::<_, String>("id")?),
                raw,
            )
        })
        .transpose()?
        .map(|s| {
            serde_json::from_str(&s).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })
        .transpose()?;
    Ok(BotRecord {
        id: r.get("id")?,
        name: r.get("name")?,
        description: r.get("description")?,
        bot_type,
        enabled: r.get::<_, i32>("enabled")? != 0,
        config,
        spec,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        last_run_at: r.get("last_run_at")?,
        last_status: r.get("last_status")?,
        last_focus_count: r.get("last_focus_count")?,
        last_secondary_count: r.get("last_secondary_count")?,
        last_error: r.get("last_error")?,
    })
}

fn parse_run_output(raw_json: &str, focus_count: usize) -> BotRunOutput {
    serde_json::from_str::<BotRunOutput>(raw_json).unwrap_or_else(|_| BotRunOutput {
        kind: "unknown".to_string(),
        title: "运行结果".to_string(),
        summary: String::new(),
        item_count: focus_count,
        markdown: String::new(),
        payload: Value::Null,
    })
}

fn row_to_bot_run_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotRunRecord> {
    let raw_json: String = r.get("digest_json")?;
    let deliv_str: String = r.get("deliveries_json")?;
    let focus_count = r.get::<_, i64>("focus_count")? as usize;
    let secondary_count = r.get::<_, i64>("secondary_count")? as usize;
    let all_sources_failed = r.get::<_, i32>("all_sources_failed")? != 0;

    let output = parse_run_output(&raw_json, focus_count);

    Ok(BotRunRecord {
        id: r.get("id")?,
        bot_id: r.get("bot_id")?,
        schedule_id: r.get("schedule_id")?,
        trigger_type: r.get("trigger_type")?,
        started_at: r.get("started_at")?,
        finished_at: r.get("finished_at")?,
        status: r.get("status")?,
        digest_date: r.get("digest_date")?,
        window_start: r.get("window_start")?,
        window_end: r.get("window_end")?,
        focus_count,
        secondary_count,
        all_sources_failed,
        output,
        deliveries: serde_json::from_str(&deliv_str).unwrap_or_default(),
        error: r.get("error")?,
        parent_run_id: r.get("parent_run_id").ok().flatten(),
        parent_bot_id: r.get("parent_bot_id").ok().flatten(),
        root_run_id: r.get("root_run_id").ok().flatten(),
        chain_depth: r
            .get::<_, Option<i64>>("chain_depth")
            .ok()
            .flatten()
            .unwrap_or(0)
            .max(0) as u8,
    })
}

fn row_to_slim_bot_run_record(
    r: &rusqlite::Row<'_>,
) -> rusqlite::Result<(BotRunRecord, bool)> {
    let raw_json: String = r.get("slim_json")?;
    let needs_fallback = raw_json.is_empty();
    let deliv_str: String = r.get("deliveries_json")?;
    let focus_count = r.get::<_, i64>("focus_count")? as usize;
    let secondary_count = r.get::<_, i64>("secondary_count")? as usize;
    let all_sources_failed = r.get::<_, i32>("all_sources_failed")? != 0;
    let output = parse_run_output(&raw_json, focus_count);
    let record = BotRunRecord {
        id: r.get("id")?,
        bot_id: r.get("bot_id")?,
        schedule_id: r.get("schedule_id")?,
        trigger_type: r.get("trigger_type")?,
        started_at: r.get("started_at")?,
        finished_at: r.get("finished_at")?,
        status: r.get("status")?,
        digest_date: r.get("digest_date")?,
        window_start: r.get("window_start")?,
        window_end: r.get("window_end")?,
        focus_count,
        secondary_count,
        all_sources_failed,
        output,
        deliveries: serde_json::from_str(&deliv_str).unwrap_or_default(),
        error: r.get("error")?,
        parent_run_id: r.get("parent_run_id").ok().flatten(),
        parent_bot_id: r.get("parent_bot_id").ok().flatten(),
        root_run_id: r.get("root_run_id").ok().flatten(),
        chain_depth: r
            .get::<_, Option<i64>>("chain_depth")
            .ok()
            .flatten()
            .unwrap_or(0)
            .max(0) as u8,
    };
    Ok((record, needs_fallback))
}

fn row_to_run_index_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<RunIndexRecord> {
    Ok(RunIndexRecord {
        id: r.get(0)?,
        bot_id: r.get(1)?,
        status: r.get(2)?,
        trigger_type: r.get(3)?,
        finished_at: r.get(4)?,
        read: r.get(5)?,
        starred: r.get(6)?,
        summary: r.get(7)?,
        focus_count: r.get(8)?,
    })
}

fn slim_output(output: &BotRunOutput) -> BotRunOutput {
    let mut out = output.clone();
    out.markdown.clear();
    if !out.payload.is_object() {
        out.payload = serde_json::json!({});
    }
    if let Some(root) = out.payload.as_object_mut() {
        if let Some(obs_list) = root.get_mut("observations").and_then(Value::as_array_mut) {
            for obs in obs_list {
                if let Some(payload) = obs.get_mut("payload").and_then(Value::as_object_mut) {
                    for bulky in ["stdout", "stderr", "text", "raw"] {
                        payload.remove(bulky);
                    }
                }
            }
        }
        root.insert("_slim".to_string(), Value::Bool(true));
    }
    out
}

fn slim_digest_json(raw_json: &str) -> String {
    let output = parse_run_output(raw_json, 0);
    serde_json::to_string(&slim_output(&output)).unwrap_or_default()
}

fn collect_json_text(value: &Value, out: &mut String) {
    if out.len() >= MAX_DIGEST_SEARCH_BYTES {
        return;
    }
    match value {
        Value::String(s) => {
            let remaining = MAX_DIGEST_SEARCH_BYTES.saturating_sub(out.len());
            if remaining == 0 {
                return;
            }
            if s.len() <= remaining {
                out.push_str(s);
                if out.len() < MAX_DIGEST_SEARCH_BYTES {
                    out.push('\n');
                }
            } else {
                let mut end = remaining;
                while end > 0 && !s.is_char_boundary(end) {
                    end -= 1;
                }
                out.push_str(&s[..end]);
            }
        }
        Value::Array(items) => {
            for item in items {
                if out.len() >= MAX_DIGEST_SEARCH_BYTES {
                    break;
                }
                collect_json_text(item, out);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if out.len() >= MAX_DIGEST_SEARCH_BYTES {
                    break;
                }
                if matches!(
                    k.as_str(),
                    "fingerprint" | "session" | "tool_events" | "next_memory" | "_slim"
                ) {
                    continue;
                }
                collect_json_text(v, out);
            }
        }
        _ => {}
    }
}

/// Remove expired date-named subdirectories under `<data_dir>/runs/<bot_id>/<YYYY-MM-DD>`
/// and expired date-named `.md` files under `<reports_dir>/<bot_id>/<YYYY-MM-DD>.md`.
/// Non-date entries such as `memory.md` are never touched.
fn collect_pi_paths_from_column<P: rusqlite::Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> Result<Vec<PathBuf>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt
        .query_map(params, |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for raw in rows {
        for line in raw.lines().filter(|s| !s.is_empty()) {
            out.push(PathBuf::from(line));
        }
    }
    Ok(out)
}

pub fn prune_companion_dirs(paths: &crate::config::RuntimePaths, older_than_date: &str) -> usize {
    prune_companion_dirs_preserving(None, paths, older_than_date)
}

/// INV-DB-01: Remove expired date-named companion artifacts while preserving any
/// `(bot_id, digest_date)` still referenced by a surviving DB run (e.g. starred or latest).
pub fn prune_companion_dirs_preserving(
    db: Option<&Database>,
    paths: &crate::config::RuntimePaths,
    older_than_date: &str,
) -> usize {
    let preserved: HashSet<(String, String)> = db
        .and_then(|d| {
            let conn = d.connect().ok()?;
            let mut stmt = conn
                .prepare_cached("SELECT DISTINCT bot_id, digest_date FROM bot_runs WHERE digest_date < ?1")
                .ok()?;
            let rows = stmt
                .query_map(params![older_than_date], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .ok()?;
            Some(rows.filter_map(|r| r.ok()).collect())
        })
        .unwrap_or_default();

    let mut removed = 0usize;
    let runs_root = paths.data_dir.join("runs");
    if let Ok(bot_dirs) = std::fs::read_dir(&runs_root) {
        for bot_entry in bot_dirs.flatten() {
            let bot_path = bot_entry.path();
            let Some(bot_id) = bot_path.file_name().and_then(|n| n.to_str()) else { continue };
            if !bot_path.is_dir() {
                continue;
            }
            if let Ok(day_entries) = std::fs::read_dir(&bot_path) {
                for entry in day_entries.flatten() {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
                    if crate::config::validate_date_str(name).is_ok()
                        && name < older_than_date
                        && !preserved.contains(&(bot_id.to_string(), name.to_string()))
                        && std::fs::remove_dir_all(&path).is_ok()
                    {
                        removed += 1;
                    }
                }
            }
        }
    }
    if let Ok(bot_dirs) = std::fs::read_dir(&paths.reports_dir) {
        for bot_entry in bot_dirs.flatten() {
            let bot_path = bot_entry.path();
            let Some(bot_id) = bot_path.file_name().and_then(|n| n.to_str()) else { continue };
            if !bot_path.is_dir() {
                continue;
            }
            if let Ok(files) = std::fs::read_dir(&bot_path) {
                for entry in files.flatten() {
                    let path = entry.path();
                    if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") {
                        continue;
                    }
                    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
                    if crate::config::validate_date_str(stem).is_ok()
                        && stem < older_than_date
                        && !preserved.contains(&(bot_id.to_string(), stem.to_string()))
                        && std::fs::remove_file(&path).is_ok()
                    {
                        removed += 1;
                    }
                }
            }
        }
    }
    removed
}

/// Execute full retention pruning (per-Bot count cap, age TTL for runs/observations/findings/deliveries
/// and companion files, and soft DB size budget) followed by incremental or full space reclamation.
pub fn run_storage_maintenance(
    db: &Database,
    paths: &crate::config::RuntimePaths,
    settings: &AppSettings,
    full_vacuum: bool,
) -> Result<MaintenanceReport> {
    let before = db.storage_stats()?;
    let now = crate::config::local_now();
    let mut pruned_runs = 0usize;
    if settings.max_runs_per_bot > 0 {
        for bot in db.list_bots()? {
            pruned_runs += db.prune_bot_runs(&bot.id, settings.max_runs_per_bot)?;
        }
    }
    let obs_days = if settings.retention_days > 0 {
        settings.retention_days
    } else {
        FALLBACK_OBSERVATION_RETENTION_DAYS
    };
    let obs_cutoff = crate::config::format_local_sec(now - chrono::Duration::days(i64::from(obs_days)));
    let pruned_observations = db.prune_observations(&obs_cutoff)?;

    let mut pruned_findings = 0usize;
    let mut pruned_deliveries = 0usize;
    let mut pruned_files = 0usize;
    if settings.retention_days > 0 {
        let cutoff_dt = now - chrono::Duration::days(i64::from(settings.retention_days));
        let cutoff_iso = crate::config::format_local_sec(cutoff_dt);
        let cutoff_date = crate::config::local_today_str(cutoff_dt);
        pruned_runs += db.prune_bot_runs_older_than(&cutoff_iso)?;
        pruned_findings = db.prune_findings_older_than(&cutoff_iso)?;
        pruned_deliveries = db.prune_deliveries_older_than(&cutoff_iso)?;
        pruned_files = prune_companion_dirs_preserving(Some(db), paths, &cutoff_date);
    }

    if settings.max_db_size_mb > 0 {
        pruned_runs +=
            db.prune_runs_to_db_budget(u64::from(settings.max_db_size_mb) * 1024 * 1024)?;
    }

    let after = if full_vacuum {
        db.compact_storage()?
    } else {
        db.maintenance_checkpoint()?;
        db.storage_stats()?
    };

    Ok(MaintenanceReport {
        pruned_runs,
        pruned_observations,
        pruned_findings,
        pruned_deliveries,
        pruned_files,
        before,
        after,
    })
}

fn digest_search_text(raw_json: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(raw_json) else {
        return String::new();
    };
    let mut out = String::new();
    collect_json_text(&value, &mut out);
    out
}

fn digest_search_for_output(output: &BotRunOutput) -> String {
    let mut out = String::new();
    for s in [&output.title, &output.summary] {
        if !s.is_empty() {
            collect_json_text(&Value::String(s.clone()), &mut out);
        }
    }
    collect_json_text(&output.payload, &mut out);
    if !output.markdown.is_empty() {
        collect_json_text(&Value::String(output.markdown.clone()), &mut out);
    }
    out
}

fn row_to_schedule_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<ScheduleRecord> {
    let wd_str: String = r.get("weekdays_json")?;
    let bids_str: String = r.get("bot_ids_json")?;
    Ok(ScheduleRecord {
        recurrence: r.get("recurrence")?,
        id: r.get("id")?,
        name: r.get("name")?,
        enabled: r.get::<_, i32>("enabled")? != 0,
        hour: (r.get::<_, i64>("hour")?).clamp(0, 23) as u32,
        minute: (r.get::<_, i64>("minute")?).clamp(0, 59) as u32,
        weekdays: serde_json::from_str(&wd_str).unwrap_or_else(|_| vec![1, 2, 3, 4, 5, 6, 7]),
        bot_ids: serde_json::from_str(&bids_str).unwrap_or_default(),
        last_run_date: r.get("last_run_date")?,
        last_run_at: r.get("last_run_at")?,
        last_status: r.get("last_status")?,
        next_run_at: String::new(),
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
}

fn slim_bot_run(rec: &mut BotRunRecord) {
    rec.output.markdown.clear();
    if !rec.output.payload.is_object() {
        rec.output.payload = serde_json::json!({});
    }
    if let Some(root) = rec.output.payload.as_object_mut() {
        if let Some(obs_list) = root.get_mut("observations").and_then(Value::as_array_mut) {
            for obs in obs_list {
                if let Some(payload) = obs.get_mut("payload").and_then(Value::as_object_mut) {
                    for bulky in ["stdout", "stderr", "text", "raw"] {
                        payload.remove(bulky);
                    }
                }
            }
        }
        root.insert("_slim".to_string(), Value::Bool(true));
    }
}

fn remove_pi_session_files(paths: Vec<PathBuf>) {
    for path in paths {
        crate::agent_cli::remove_pi_session_file(&path);
    }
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
}
