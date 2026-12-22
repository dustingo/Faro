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
    StatusSummary, ToolRecord,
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

CREATE VIRTUAL TABLE IF NOT EXISTS bot_runs_fts USING fts5(
  excerpt,
  error,
  finished_at,
  digest_search,
  content='bot_runs',
  content_rowid='id',
  tokenize='trigram'
);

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

-- Globally registered reusable capabilities (CLI / MCP / Skill).
-- Defined once, referenced by many Bots via bots.config_json -> tool_ids.
CREATE TABLE IF NOT EXISTS scheduled_bot_attempts (
  schedule_id     TEXT NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
  run_date        TEXT NOT NULL,
  bot_id          TEXT NOT NULL,
  status          TEXT NOT NULL,
  PRIMARY KEY (schedule_id, run_date, bot_id)
);

CREATE TABLE IF NOT EXISTS tools (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL,
  kind            TEXT NOT NULL DEFAULT 'cli',
  description     TEXT NOT NULL DEFAULT '',
  enabled         INTEGER NOT NULL DEFAULT 1,
  command         TEXT NOT NULL DEFAULT '',
  args_json       TEXT NOT NULL DEFAULT '[]',
  working_dir     TEXT NOT NULL DEFAULT '',
  env_json        TEXT NOT NULL DEFAULT '[]',
  timeout_seconds INTEGER NOT NULL DEFAULT 120,
  allow_exec      INTEGER NOT NULL DEFAULT 0,
  exclusive       INTEGER NOT NULL DEFAULT 0,
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS bot_memory (
  bot_id         TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  summary_md     TEXT NOT NULL DEFAULT '',
  incidents_json TEXT NOT NULL DEFAULT '{}',
  last_delta     TEXT NOT NULL DEFAULT '',
  last_run_id    INTEGER,
  updated_at     TEXT NOT NULL
);
"#;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DbFileIdentity {
    path: PathBuf,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    created_len: u64,
}

static CONNECTION_CACHE: OnceLock<Mutex<HashMap<DbFileIdentity, Arc<Mutex<Connection>>>>> =
    OnceLock::new();

fn db_file_identity(path: &Path) -> Option<DbFileIdentity> {
    let canonical = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&canonical).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(DbFileIdentity {
            path: canonical,
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Some(DbFileIdentity {
            path: canonical,
            created_len: meta.len(),
        })
    }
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

pub const RUN_INDEX_LIMIT: i64 = 1000;
pub const OVERVIEW_TREND_DAYS: usize = 14;
pub const OVERVIEW_BOT_PULSE_RUNS: usize = 12;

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
            "PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON; PRAGMA cache_size=-4000;",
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
        conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE); PRAGMA optimize;")?;
        Ok(())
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
        for (table, column, decl) in [
            ("tools", "exclusive", "INTEGER NOT NULL DEFAULT 0"),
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
            }
        }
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
        let mut rebuild_fts = added_search;
        let fts_sql: Option<String> = tx
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'bot_runs_fts'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let needs_external_content = fts_sql
            .as_deref()
            .is_some_and(|sql| !sql.to_ascii_lowercase().contains("content='bot_runs'"));
        if needs_external_content {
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
        tx.execute_batch(FTS_TRIGGERS_SQL)?;
        crate::privacy::migrate(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings> {
        let conn = self.connect()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let mut settings = match raw {
            Some(s) => serde_json::from_str::<AppSettings>(&decode(
                "settings.value_json:app_settings",
                s,
            )?)?,
            None => AppSettings::default(),
        };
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
               status = excluded.status,
               content_hash = excluded.content_hash,
               payload_preview = excluded.payload_preview,
               error = excluded.error,
               sent_at = excluded.sent_at",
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

    pub fn list_tools(&self) -> Result<Vec<ToolRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare_cached("SELECT * FROM tools ORDER BY kind ASC, id ASC")?;
        let rows = stmt.query_map([], row_to_tool_record)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_tool(&self, tool_id: &str) -> Result<Option<ToolRecord>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT * FROM tools WHERE id = ?",
            params![tool_id],
            row_to_tool_record,
        )
        .optional()
        .map_err(Into::into)
    }

    /// Resolve the Tool records bound to a Bot, preserving the Bot's declared order.
    /// Unknown / disabled Tools are skipped rather than failing the run.
    pub fn resolve_bot_tools(&self, tool_ids: &[String]) -> Result<Vec<ToolRecord>> {
        if tool_ids.is_empty() {
            return Ok(Vec::new());
        }
        let all = self.list_tools()?;
        let by_id: std::collections::HashMap<&str, &ToolRecord> =
            all.iter().map(|t| (t.id.as_str(), t)).collect();
        let mut out = Vec::new();
        for id in tool_ids {
            if let Some(t) = by_id.get(id.as_str()) {
                if t.enabled {
                    out.push((*t).clone());
                }
            }
        }
        Ok(out)
    }

    /// Bot that currently holds an exclusive Tool, if any.
    pub fn exclusive_owner_of(&self, tool_id: &str) -> Result<Option<BotRecord>> {
        let tool = match self.get_tool(tool_id)? {
            Some(t) if t.exclusive => t,
            _ => return Ok(None),
        };
        for bot in self.list_bots()? {
            if bot.config.tool_ids.iter().any(|id| id == &tool.id) {
                return Ok(Some(bot));
            }
        }
        Ok(None)
    }

    /// Enforce the exclusivity invariant before a Bot's bindings are written.
    /// `bot_id` may keep a Tool it already owns; any *other* Bot holding it is a conflict.
    pub fn assert_can_bind(&self, bot_id: &str, tool_ids: &[String]) -> Result<()> {
        for id in tool_ids {
            let Some(tool) = self.get_tool(id)? else {
                continue;
            };
            if !tool.exclusive {
                continue;
            }
            for other in self.list_bots()? {
                if other.id == bot_id {
                    continue;
                }
                if other.config.tool_ids.iter().any(|t| t == id) {
                    anyhow::bail!(
                        "工具「{}」被标记为独占，已绑定在 Bot「{}」上，不能同时绑定到「{}」",
                        tool.name,
                        other.name,
                        bot_id
                    );
                }
            }
        }
        Ok(())
    }

    /// Refuse to turn a shared Tool into an exclusive one while several Bots use it.
    pub fn assert_can_make_exclusive(&self, tool: &ToolRecord) -> Result<()> {
        if !tool.exclusive {
            return Ok(());
        }
        let current = self.get_tool(&tool.id)?;
        if current.map(|c| c.exclusive).unwrap_or(false) {
            return Ok(()); // already exclusive; no new conflict
        }
        let users: Vec<String> = self
            .list_bots()?
            .into_iter()
            .filter(|b| b.config.tool_ids.iter().any(|t| t == &tool.id))
            .map(|b| b.name)
            .collect();
        if users.len() > 1 {
            anyhow::bail!(
                "工具「{}」当前被 {} 个 Bot 共用（{}），标记独占前请先解除其他 Bot 的绑定",
                tool.name,
                users.len(),
                users.join("、")
            );
        }
        Ok(())
    }

    pub fn upsert_tool(&self, tool: &ToolRecord, now_iso: &str) -> Result<ToolRecord> {
        if tool.id.trim().is_empty() {
            anyhow::bail!("Tool ID 不能为空");
        }
        if tool.name.trim().is_empty() {
            anyhow::bail!("Tool 名称不能为空");
        }
        self.assert_can_make_exclusive(tool)?;
        let conn = self.connect()?;
        let args_json = serde_json::to_string(&tool.args_template)?;
        let env_json = encode(
            &conn,
            &format!("tools.env_json:{}", tool.id.trim()),
            serde_json::to_string(&tool.env)?,
        )?;
        conn.execute(
            "INSERT INTO tools (id, name, kind, description, enabled, command, args_json, working_dir, env_json, timeout_seconds, allow_exec, exclusive, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               kind = excluded.kind,
               description = excluded.description,
               enabled = excluded.enabled,
               command = excluded.command,
               args_json = excluded.args_json,
               working_dir = excluded.working_dir,
               env_json = excluded.env_json,
               timeout_seconds = excluded.timeout_seconds,
               allow_exec = excluded.allow_exec,
               exclusive = excluded.exclusive,
               updated_at = excluded.updated_at",
            params![
                tool.id.trim(),
                tool.name.trim(),
                tool.kind.trim(),
                tool.description.trim(),
                i32::from(tool.enabled),
                tool.command.trim(),
                args_json,
                tool.working_dir.trim(),
                env_json,
                tool.timeout_seconds.max(1) as i64,
                i32::from(tool.allow_exec),
                i32::from(tool.exclusive),
                now_iso,
                now_iso
            ],
        )?;
        drop(conn);
        self.get_tool(tool.id.trim())?
            .ok_or_else(|| anyhow::anyhow!("tool '{}' not found after upsert", tool.id))
    }

    pub fn delete_tool(&self, tool_id: &str) -> Result<bool> {
        let conn = self.connect()?;
        let changed = conn.execute("DELETE FROM tools WHERE id = ?", params![tool_id])?;
        Ok(changed > 0)
    }

    /// Remove a deleted Tool's ID from every Bot that referenced it.
    pub fn detach_tool_from_bots(&self, tool_id: &str, now_iso: &str) -> Result<usize> {
        let bots = self.list_bots()?;
        let mut touched = 0usize;
        for mut bot in bots {
            let before = bot.config.tool_ids.len();
            bot.config.tool_ids.retain(|t| t != tool_id);
            if bot.config.tool_ids.len() != before {
                self.upsert_bot(
                    &bot.id,
                    &bot.name,
                    &bot.description,
                    &bot.bot_type,
                    bot.enabled,
                    &bot.config,
                    now_iso,
                )?;
                touched += 1;
            }
        }
        Ok(touched)
    }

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
    /// Pass `None` to leave an existing spec untouched (legacy callers).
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
        // Enforced centrally so no caller (GUI, CLI, tests) can bypass exclusivity.
        config.execution.validate()?;
        self.assert_can_bind(id, &config.tool_ids)?;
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
        let session_paths = {
            let mut stmt = tx.prepare_cached(
                "SELECT digest_json FROM bot_runs WHERE bot_id = ? AND instr(digest_json, 'pi-session-') > 0",
            )?;
            let rows = stmt
                .query_map(params![bot_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            collect_pi_sessions_for_query(rows)
        };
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
        conn.execute(
            "INSERT INTO bot_runs (
               bot_id, schedule_id, trigger_type, started_at, finished_at, status,
               digest_date, window_start, window_end, focus_count, secondary_count,
               all_sources_failed, digest_json, slim_json, digest_search, deliveries_json, error, excerpt
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
                excerpt
            ],
        )?;
        Ok(conn.last_insert_rowid())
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
    pub fn run_index(&self, query: &str) -> Result<Vec<RunIndexRecord>> {
        let q = query.trim();
        let conn = self.connect()?;
        let mut out = Vec::new();
        if q.is_empty() {
            let mut stmt = conn.prepare_cached(
                "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at,
                        r.is_read, r.starred, r.excerpt, r.focus_count
                 FROM bot_runs r JOIN bots b ON b.id = r.bot_id
                 ORDER BY r.id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![RUN_INDEX_LIMIT], row_to_run_index_record)?;
            for row in rows {
                out.push(row?);
            }
        } else if q.chars().count() < 3 {
            let mut stmt = conn.prepare_cached(
                "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at,
                        r.is_read, r.starred, r.excerpt, r.focus_count
                 FROM bot_runs r JOIN bots b ON b.id = r.bot_id
                 WHERE instr(lower(b.name), lower(?1)) > 0
                    OR instr(lower(r.excerpt), lower(?1)) > 0
                    OR instr(lower(coalesce(r.error, '')), lower(?1)) > 0
                    OR instr(r.finished_at, ?1) > 0
                    OR instr(lower(r.digest_search), lower(?1)) > 0
                 ORDER BY r.id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![q, RUN_INDEX_LIMIT], row_to_run_index_record)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let phrase = format!("\"{}\"", q.replace('"', "\"\""));
            let mut stmt = conn.prepare_cached(
                "SELECT r.id, r.bot_id, r.status, r.trigger_type, r.finished_at,
                        r.is_read, r.starred, r.excerpt, r.focus_count
                 FROM bot_runs r JOIN bots b ON b.id = r.bot_id
                 WHERE instr(lower(b.name), lower(?1)) > 0
                    OR r.id IN (
                        SELECT rowid FROM bot_runs_fts WHERE bot_runs_fts MATCH ?2
                    )
                 ORDER BY r.id DESC LIMIT ?3",
            )?;
            let rows =
                stmt.query_map(params![q, phrase, RUN_INDEX_LIMIT], row_to_run_index_record)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Computes exact Overview aggregates across all `bot_runs` rows so the
    /// dashboard is never truncated by `RUN_INDEX_LIMIT`.
    pub fn overview_stats(&self, today: chrono::NaiveDate, days: usize) -> Result<OverviewStats> {
        let days = days.max(1);
        let start = today - chrono::Duration::days((days - 1) as i64);
        let start_str = start.format("%Y-%m-%d").to_string();
        let today_str = today.format("%Y-%m-%d").to_string();

        let conn = self.connect()?;

        let mut totals = StatusCounts::default();
        let mut unread = 0usize;
        {
            let mut stmt = conn.prepare_cached(
                "SELECT status, COUNT(*), COALESCE(SUM(CASE WHEN is_read = 0 THEN 1 ELSE 0 END), 0)
                 FROM bot_runs
                 GROUP BY status",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as usize,
                ))
            })?;
            for row in rows {
                let (status, count, unread_count) = row?;
                totals.add_status(&status, count);
                unread += unread_count;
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
                "SELECT substr(finished_at, 1, 10) AS day, status, COUNT(*)
                 FROM bot_runs
                 WHERE substr(finished_at, 1, 10) >= ?1 AND substr(finished_at, 1, 10) <= ?2
                 GROUP BY day, status",
            )?;
            let rows = stmt.query_map(params![start_str, today_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?.max(0) as usize,
                ))
            })?;
            for row in rows {
                let (day, status, count) = row?;
                if let Some(&idx) = day_index.get(&day) {
                    daily[idx].1.add_status(&status, count);
                }
            }
        }

        let mut by_bot: HashMap<String, BotOverviewStats> = HashMap::new();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT bot_id, COUNT(*), COALESCE(SUM(CASE WHEN status = 'ok' THEN 1 ELSE 0 END), 0)
                 FROM bot_runs
                 GROUP BY bot_id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as usize,
                ))
            })?;
            for row in rows {
                let (bot_id, total_runs, ok_runs) = row?;
                by_bot.insert(
                    bot_id,
                    BotOverviewStats {
                        total_runs,
                        ok_runs,
                        ..Default::default()
                    },
                );
            }
        }
        {
            let mut stmt = conn.prepare_cached(
                "SELECT bot_id, id, finished_at, status, focus_count, rn
                 FROM (
                   SELECT bot_id, id, finished_at, status, focus_count,
                          ROW_NUMBER() OVER (PARTITION BY bot_id ORDER BY id DESC) AS rn
                   FROM bot_runs
                 )
                 WHERE rn <= ?1
                 ORDER BY bot_id, rn DESC",
            )?;
            let rows = stmt.query_map(params![OVERVIEW_BOT_PULSE_RUNS as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })?;
            for row in rows {
                let (bot_id, id, finished_at, status, focus_count, rn) = row?;
                let entry = by_bot.entry(bot_id).or_default();
                entry.recent_statuses.push(status.clone());
                if rn == 1 {
                    entry.latest_id = Some(id);
                    entry.latest_finished_at = Some(finished_at);
                    entry.latest_status = Some(status);
                    entry.latest_focus_count = focus_count;
                }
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
        let mut stmt = conn.prepare_cached(
            "SELECT digest_json FROM bot_runs WHERE instr(digest_json, 'pi-session-') > 0",
        )?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut out = HashSet::new();
        for digest_json in rows {
            for path in crate::agent_cli::extract_pi_session_paths_from_digest_json(&digest_json) {
                out.insert(PathBuf::from(path));
            }
        }
        Ok(out)
    }

    pub fn delete_bot_run(&self, bot_id: &str, run_id: i64) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let session_paths = {
            let mut stmt = tx.prepare_cached(
                "SELECT digest_json FROM bot_runs WHERE id = ? AND bot_id = ? AND instr(digest_json, 'pi-session-') > 0",
            )?;
            let rows = stmt
                .query_map(params![run_id, bot_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            collect_pi_sessions_for_query(rows)
        };
        let changed = tx.execute(
            "DELETE FROM bot_runs WHERE id = ? AND bot_id = ?",
            params![run_id, bot_id],
        )?;
        if changed > 0 {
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
        let session_paths = {
            let mut stmt = tx.prepare_cached(
                "SELECT digest_json FROM bot_runs WHERE bot_id = ? AND instr(digest_json, 'pi-session-') > 0",
            )?;
            let rows = stmt
                .query_map(params![bot_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            collect_pi_sessions_for_query(rows)
        };
        let changed = tx.execute("DELETE FROM bot_runs WHERE bot_id = ?", params![bot_id])?;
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
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let session_paths = {
            let mut stmt = tx.prepare_cached(
                "SELECT digest_json FROM bot_runs
                 WHERE bot_id = ? AND starred = 0
                   AND id NOT IN (
                     SELECT id FROM bot_runs WHERE bot_id = ? ORDER BY id DESC LIMIT ?
                   )
                   AND instr(digest_json, 'pi-session-') > 0",
            )?;
            let rows = stmt
                .query_map(params![bot_id, bot_id, keep_latest as i64], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            collect_pi_sessions_for_query(rows)
        };
        let changed = tx.execute(
            "DELETE FROM bot_runs
             WHERE bot_id = ? AND starred = 0
               AND id NOT IN (
                 SELECT id FROM bot_runs WHERE bot_id = ? ORDER BY id DESC LIMIT ?
               )",
            params![bot_id, bot_id, keep_latest as i64],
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
        let timing_changed = prev.as_ref().is_some_and(|(h, m, w, rule)| {
            rule != recurrence || *h != clamped_hour || *m != clamped_minute || *w != weekdays_json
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
        let fails = prev + 1;
        let base = every_seconds.max(60) as i64;
        let delay = (base * (1i64 << fails.min(6))).min(3600);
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
}

fn normalize_bot_type(raw: &str) -> String {
    raw.trim().to_string()
}

/// Whether `bot_type` is one this build knows how to execute.
/// `custom` is a valid stored type but is not runnable until a capability is chosen.
pub fn is_runnable_bot_type(raw: &str) -> bool {
    matches!(normalize_bot_type(raw).as_str(), "cli_task" | "agent_task")
}

fn row_to_tool_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<ToolRecord> {
    let args_str: String = r.get("args_json")?;
    let env_str = decode(
        &format!("tools.env_json:{}", r.get::<_, String>("id")?),
        r.get("env_json")?,
    )?;
    Ok(ToolRecord {
        id: r.get("id")?,
        name: r.get("name")?,
        kind: r.get("kind")?,
        description: r.get("description")?,
        enabled: r.get::<_, i32>("enabled")? != 0,
        command: r.get("command")?,
        args_template: serde_json::from_str(&args_str).unwrap_or_default(),
        working_dir: r.get("working_dir")?,
        env: serde_json::from_str(&env_str).unwrap_or_default(),
        timeout_seconds: r.get::<_, i64>("timeout_seconds")?.max(1) as u64,
        allow_exec: r.get::<_, i32>("allow_exec")? != 0,
        exclusive: r.get::<_, i32>("exclusive")? != 0,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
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
    match value {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(items) => {
            for item in items {
                collect_json_text(item, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_json_text(v, out);
            }
        }
        _ => {}
    }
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
    let Ok(value) = serde_json::to_value(output) else {
        return String::new();
    };
    let mut out = String::new();
    collect_json_text(&value, &mut out);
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

fn collect_pi_sessions_for_query(rows: Vec<String>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for digest_json in rows {
        for path in crate::agent_cli::extract_pi_session_paths_from_digest_json(&digest_json) {
            out.push(PathBuf::from(path));
        }
    }
    out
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
}
