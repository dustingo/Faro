use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::config::AppSettings;
use crate::models::{
    BotConfig, BotRecord, BotRunOutput, BotRunRecord, DailyDigest, DeliveryResult, DeliveryRow,
    ScheduleRecord, Sighting, SourceConfig, SourceRecord, SourceRunStat, StatusSummary,
    VulnRadarParams, Vulnerability,
};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
  key        TEXT PRIMARY KEY,
  value_json TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sources (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL,
  kind            TEXT NOT NULL,
  tier            TEXT NOT NULL DEFAULT 'T1',
  enabled         INTEGER NOT NULL DEFAULT 1,
  config_json     TEXT NOT NULL DEFAULT '{}',
  cursor          TEXT,
  initialized_at  TEXT,
  last_fetch_at   TEXT,
  last_ok_at      TEXT,
  last_error      TEXT,
  updated_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS fetch_runs (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  source_id       TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  started_at      TEXT NOT NULL,
  finished_at     TEXT NOT NULL,
  status          TEXT NOT NULL,
  found_count     INTEGER NOT NULL DEFAULT 0,
  high_risk_count INTEGER NOT NULL DEFAULT 0,
  new_count       INTEGER NOT NULL DEFAULT 0,
  latency_ms      INTEGER NOT NULL DEFAULT 0,
  error           TEXT
);

CREATE INDEX IF NOT EXISTS fetch_runs_source_idx ON fetch_runs(source_id, id DESC);

CREATE TABLE IF NOT EXISTS vulnerabilities (
  canonical_key          TEXT PRIMARY KEY,
  cve_id                 TEXT UNIQUE,
  aliases_json           TEXT NOT NULL DEFAULT '[]',
  title                  TEXT NOT NULL,
  severity               TEXT NOT NULL,
  cvss_score             REAL,
  is_kev                 INTEGER NOT NULL DEFAULT 0,
  affected_products_json TEXT NOT NULL DEFAULT '[]',
  disclosed_at           TEXT,
  disclosed_date_only    INTEGER NOT NULL DEFAULT 0,
  discovered_at          TEXT NOT NULL,
  is_backfill            INTEGER NOT NULL DEFAULT 0,
  primary_source_id      TEXT NOT NULL,
  primary_url            TEXT NOT NULL,
  raw_summary            TEXT NOT NULL DEFAULT '',
  content_hash           TEXT NOT NULL,
  reported_date          TEXT,
  updated_at             TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS vulns_discovered_idx ON vulnerabilities(discovered_at DESC);
CREATE INDEX IF NOT EXISTS vulns_disclosed_idx ON vulnerabilities(disclosed_at DESC);

CREATE TABLE IF NOT EXISTS vuln_sightings (
  vuln_key       TEXT NOT NULL REFERENCES vulnerabilities(canonical_key) ON DELETE CASCADE ON UPDATE CASCADE,
  source_id      TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  source_item_id TEXT NOT NULL,
  url            TEXT NOT NULL,
  title          TEXT NOT NULL,
  severity       TEXT NOT NULL,
  cvss_score     REAL,
  disclosed_at   TEXT,
  discovered_at  TEXT NOT NULL,
  raw_json       TEXT NOT NULL DEFAULT '{}',
  PRIMARY KEY (vuln_key, source_id)
);

CREATE INDEX IF NOT EXISTS sightings_source_idx ON vuln_sightings(source_id, discovered_at DESC);

CREATE TABLE IF NOT EXISTS llm_receipts (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  logical_key    TEXT NOT NULL UNIQUE,
  model          TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  status         TEXT NOT NULL,
  request_json   TEXT NOT NULL DEFAULT '{}',
  response_json  TEXT,
  usage_json     TEXT,
  error          TEXT,
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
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
  bot_type             TEXT NOT NULL DEFAULT 'radar',
  enabled              INTEGER NOT NULL DEFAULT 1,
  config_json          TEXT NOT NULL DEFAULT '{}',
  created_at           TEXT NOT NULL,
  updated_at           TEXT NOT NULL,
  last_run_at          TEXT,
  last_status          TEXT,
  last_focus_count     INTEGER NOT NULL DEFAULT 0,
  last_secondary_count INTEGER NOT NULL DEFAULT 0,
  last_error           TEXT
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
"#;

pub fn severity_rank(sev: &str) -> i32 {
    match sev {
        "CRITICAL" => 4,
        "HIGH" => 3,
        "MEDIUM" => 2,
        "LOW" => 1,
        _ => 0,
    }
}

pub fn tier_priority(tier: &str) -> i32 {
    match tier {
        "T1" => 0,
        "T1_5" => 1,
        _ => 2,
    }
}

#[derive(Clone)]
pub struct Database {
    db_path: PathBuf,
}

impl Database {
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create db dir {}", parent.display()))?;
        }
        let db = Self { db_path: path };
        db.init_schema()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.db_path
    }

    fn connect(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)
            .with_context(|| format!("failed to open sqlite db {}", self.db_path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        Ok(conn)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.connect()?;
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings> {
        let conn = self.connect()?;
        let raw: Option<String> = conn
            .query_row("SELECT value_json FROM settings WHERE key = 'app_settings'", [], |r| r.get(0))
            .optional()?;
        let mut settings = match raw {
            Some(s) => serde_json::from_str::<AppSettings>(&s).unwrap_or_default(),
            None => AppSettings::default(),
        };
        settings.apply_env_overrides();
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings, now_iso: &str) -> Result<()> {
        let conn = self.connect()?;
        let json = serde_json::to_string(settings)?;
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
            .query_row("SELECT value_json FROM settings WHERE key = 'scheduler_last_run_date'", [], |r| r.get(0))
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

    pub fn sync_sources_if_empty(&self, configs: &[SourceConfig], now_iso: &str) -> Result<usize> {
        let conn = self.connect()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM sources", [], |r| r.get(0))?;
        if count > 0 {
            return Ok(0);
        }
        drop(conn);
        self.sync_sources(configs, now_iso)
    }

    pub fn sync_sources(&self, configs: &[SourceConfig], now_iso: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        for cfg in configs {
            let cfg_json = serde_json::to_string(&cfg.config)?;
            tx.execute(
                "INSERT INTO sources (id, name, kind, tier, enabled, config_json, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET
                   name = excluded.name,
                   kind = excluded.kind,
                   tier = excluded.tier,
                   enabled = excluded.enabled,
                   config_json = excluded.config_json,
                   updated_at = excluded.updated_at",
                params![cfg.id, cfg.name, cfg.kind, cfg.tier, i32::from(cfg.enabled), cfg_json, now_iso],
            )?;
        }
        tx.commit()?;
        Ok(configs.len())
    }

    pub fn upsert_source(&self, cfg: &SourceConfig, now_iso: &str) -> Result<()> {
        self.sync_sources(std::slice::from_ref(cfg), now_iso)?;
        Ok(())
    }

    pub fn set_source_enabled(&self, source_id: &str, enabled: bool, now_iso: &str) -> Result<bool> {
        let conn = self.connect()?;
        let changed = conn.execute(
            "UPDATE sources SET enabled = ?, updated_at = ? WHERE id = ?",
            params![i32::from(enabled), now_iso, source_id],
        )?;
        Ok(changed > 0)
    }

    pub fn list_sources(&self, enabled_only: bool) -> Result<Vec<SourceRecord>> {
        let conn = self.connect()?;
        let sql = if enabled_only {
            "SELECT * FROM sources WHERE enabled = 1 ORDER BY tier ASC, id ASC"
        } else {
            "SELECT * FROM sources ORDER BY tier ASC, id ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], row_to_source_record)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_source(&self, source_id: &str) -> Result<Option<SourceRecord>> {
        let conn = self.connect()?;
        conn.query_row("SELECT * FROM sources WHERE id = ?", params![source_id], row_to_source_record)
            .optional()
            .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_fetch_run(
        &self,
        source_id: &str,
        started_at: &str,
        finished_at: &str,
        status: &str,
        found_count: usize,
        high_risk_count: usize,
        new_count: usize,
        latency_ms: i64,
        error: Option<&str>,
        next_cursor: Option<&str>,
        mark_initialized: bool,
    ) -> Result<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO fetch_runs (source_id, started_at, finished_at, status, found_count, high_risk_count, new_count, latency_ms, error)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                source_id,
                started_at,
                finished_at,
                status,
                found_count as i64,
                high_risk_count as i64,
                new_count as i64,
                latency_ms,
                error
            ],
        )?;
        if status == "ok" {
            tx.execute(
                "UPDATE sources SET
                   last_fetch_at = ?,
                   last_ok_at = ?,
                   last_error = NULL,
                   cursor = COALESCE(?, cursor),
                   initialized_at = CASE WHEN ? = 1 THEN COALESCE(initialized_at, ?) ELSE initialized_at END,
                   updated_at = ?
                 WHERE id = ?",
                params![finished_at, finished_at, next_cursor, i32::from(mark_initialized), finished_at, finished_at, source_id],
            )?;
        } else {
            tx.execute(
                "UPDATE sources SET last_fetch_at = ?, last_error = ?, updated_at = ? WHERE id = ?",
                params![finished_at, error, finished_at, source_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_vulnerability_and_sighting(
        &self,
        canonical_key: &str,
        cve_id: Option<&str>,
        aliases: &[String],
        title: &str,
        severity: &str,
        cvss_score: Option<f64>,
        is_kev: bool,
        affected_products: &[String],
        disclosed_at: Option<&str>,
        disclosed_date_only: bool,
        discovered_at: &str,
        is_backfill: bool,
        source_id: &str,
        source_tier: &str,
        source_item_id: &str,
        url: &str,
        raw_summary: &str,
        content_hash: &str,
        raw_json: &Value,
        now_iso: &str,
    ) -> Result<(String, bool)> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;

        let existing = find_existing_vuln(&tx, canonical_key, cve_id, aliases)?;
        let (target_key, created) = match existing {
            None => {
                let alias_set: BTreeSet<String> = aliases.iter().cloned().collect();
                let prod_set: BTreeSet<String> = affected_products.iter().cloned().collect();
                tx.execute(
                    "INSERT INTO vulnerabilities (
                       canonical_key, cve_id, aliases_json, title, severity, cvss_score, is_kev,
                       affected_products_json, disclosed_at, disclosed_date_only, discovered_at, is_backfill,
                       primary_source_id, primary_url, raw_summary, content_hash, updated_at
                     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        canonical_key,
                        cve_id,
                        serde_json::to_string(&alias_set)?,
                        title,
                        severity,
                        cvss_score,
                        i32::from(is_kev),
                        serde_json::to_string(&prod_set)?,
                        disclosed_at,
                        i32::from(disclosed_date_only),
                        discovered_at,
                        i32::from(is_backfill),
                        source_id,
                        url,
                        raw_summary,
                        content_hash,
                        now_iso
                    ],
                )?;
                (canonical_key.to_string(), true)
            }
            Some(old) => {
                let target = if cve_id.is_some() && old.cve_id.is_none() {
                    canonical_key.to_string()
                } else {
                    old.canonical_key.clone()
                };

                let mut alias_set: BTreeSet<String> = serde_json::from_str(&old.aliases_json).unwrap_or_default();
                alias_set.extend(aliases.iter().cloned());
                if target != old.canonical_key {
                    alias_set.insert(old.canonical_key.clone());
                }

                let mut prod_set: BTreeSet<String> = serde_json::from_str(&old.affected_products_json).unwrap_or_default();
                prod_set.extend(affected_products.iter().cloned());

                let merged_kev = old.is_kev || is_kev;
                let merged_sev = if severity_rank(severity) > severity_rank(&old.severity) {
                    severity.to_string()
                } else {
                    old.severity.clone()
                };
                let merged_cvss = match (old.cvss_score, cvss_score) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };

                let old_tier: String = tx
                    .query_row("SELECT tier FROM sources WHERE id = ?", params![old.primary_source_id], |r| r.get(0))
                    .optional()?
                    .unwrap_or_else(|| "T2".to_string());
                let old_pri = tier_priority(&old_tier);
                let new_pri = tier_priority(source_tier);
                let prefer_new = new_pri < old_pri || (new_pri == old_pri && raw_summary.len() > old.raw_summary.len());

                let merged_title = if prefer_new && !title.is_empty() { title } else { &old.title };
                let merged_summary = if prefer_new && !raw_summary.is_empty() { raw_summary } else { &old.raw_summary };
                let merged_primary_src = if prefer_new { source_id } else { &old.primary_source_id };
                let merged_primary_url = if prefer_new && !url.is_empty() { url } else { &old.primary_url };
                let merged_hash = if prefer_new { content_hash } else { &old.content_hash };

                let (merged_disclosed, merged_date_only) = match (old.disclosed_at.as_deref(), disclosed_at) {
                    (Some(o_d), Some(n_d)) => {
                        if !old.disclosed_date_only && disclosed_date_only {
                            (Some(o_d.to_string()), false)
                        } else if old.disclosed_date_only && !disclosed_date_only {
                            (Some(n_d.to_string()), false)
                        } else {
                            (Some(o_d.min(n_d).to_string()), old.disclosed_date_only && disclosed_date_only)
                        }
                    }
                    (None, Some(n_d)) => (Some(n_d.to_string()), disclosed_date_only),
                    (Some(o_d), None) => (Some(o_d.to_string()), old.disclosed_date_only),
                    (None, None) => (None, false),
                };

                let merged_discovered = if discovered_at < old.discovered_at.as_str() {
                    discovered_at
                } else {
                    old.discovered_at.as_str()
                };
                let merged_backfill = old.is_backfill && is_backfill;

                if target != old.canonical_key {
                    tx.execute(
                        "UPDATE vulnerabilities SET canonical_key = ?, cve_id = ? WHERE canonical_key = ?",
                        params![target, cve_id, old.canonical_key],
                    )?;
                }

                tx.execute(
                    "UPDATE vulnerabilities SET
                       cve_id = COALESCE(cve_id, ?),
                       aliases_json = ?,
                       title = ?,
                       severity = ?,
                       cvss_score = ?,
                       is_kev = ?,
                       affected_products_json = ?,
                       disclosed_at = ?,
                       disclosed_date_only = ?,
                       discovered_at = ?,
                       is_backfill = ?,
                       primary_source_id = ?,
                       primary_url = ?,
                       raw_summary = ?,
                       content_hash = ?,
                       updated_at = ?
                     WHERE canonical_key = ?",
                    params![
                        cve_id,
                        serde_json::to_string(&alias_set)?,
                        merged_title,
                        merged_sev,
                        merged_cvss,
                        i32::from(merged_kev),
                        serde_json::to_string(&prod_set)?,
                        merged_disclosed,
                        i32::from(merged_date_only),
                        merged_discovered,
                        i32::from(merged_backfill),
                        merged_primary_src,
                        merged_primary_url,
                        merged_summary,
                        merged_hash,
                        now_iso,
                        target
                    ],
                )?;
                (target, false)
            }
        };

        tx.execute(
            "INSERT INTO vuln_sightings (vuln_key, source_id, source_item_id, url, title, severity, cvss_score, disclosed_at, discovered_at, raw_json)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(vuln_key, source_id) DO UPDATE SET
               source_item_id = excluded.source_item_id,
               url = excluded.url,
               title = excluded.title,
               severity = excluded.severity,
               cvss_score = COALESCE(excluded.cvss_score, vuln_sightings.cvss_score),
               disclosed_at = COALESCE(excluded.disclosed_at, vuln_sightings.disclosed_at),
               raw_json = excluded.raw_json",
            params![
                target_key,
                source_id,
                source_item_id,
                url,
                title,
                severity,
                cvss_score,
                disclosed_at,
                discovered_at,
                serde_json::to_string(raw_json)?
            ],
        )?;
        tx.commit()?;
        Ok((target_key, created))
    }

    pub fn mark_vulnerabilities_reported(&self, digest_date: &str, keys: &[String]) -> Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        for k in keys {
            tx.execute(
                "UPDATE vulnerabilities SET reported_date = ? WHERE canonical_key = ? AND reported_date IS NULL",
                params![digest_date, k],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn query_window_vulnerabilities(
        &self,
        window_start_iso: &str,
        window_end_iso: &str,
        include_backfill: bool,
        digest_date: Option<&str>,
    ) -> Result<Vec<Vulnerability>> {
        self.query_window_vulnerabilities_for_sources(
            window_start_iso,
            window_end_iso,
            include_backfill,
            None,
            digest_date,
        )
    }

    pub fn query_window_vulnerabilities_for_sources(
        &self,
        window_start_iso: &str,
        window_end_iso: &str,
        include_backfill: bool,
        source_ids: Option<&[String]>,
        digest_date: Option<&str>,
    ) -> Result<Vec<Vulnerability>> {
        let start_date = &window_start_iso[..10.min(window_start_iso.len())];
        let end_date = &window_end_iso[..10.min(window_end_iso.len())];
        let reported_clause = if include_backfill || digest_date.is_none() {
            ""
        } else {
            "AND (reported_date IS NULL OR reported_date = ?5)"
        };
        let undated_clause = if include_backfill { "" } else { "AND is_backfill = 0" };

        let sql = format!(
            "SELECT * FROM vulnerabilities
             WHERE (
               (disclosed_at IS NOT NULL AND disclosed_date_only = 0 AND disclosed_at >= ?1 AND disclosed_at < ?2)
               OR (disclosed_at IS NOT NULL AND disclosed_date_only = 1 AND substr(disclosed_at, 1, 10) >= ?3 AND substr(disclosed_at, 1, 10) <= ?4)
               OR (disclosed_at IS NULL AND discovered_at >= ?1 AND discovered_at < ?2 {undated_clause})
             )
             {reported_clause}
             AND (severity IN ('CRITICAL', 'HIGH') OR cvss_score >= 7.0 OR is_kev = 1)
             ORDER BY is_kev DESC,
                      CASE severity WHEN 'CRITICAL' THEN 4 WHEN 'HIGH' THEN 3 WHEN 'MEDIUM' THEN 2 WHEN 'LOW' THEN 1 ELSE 0 END DESC,
                      COALESCE(cvss_score, 0) DESC,
                      canonical_key ASC"
        );

        let conn = self.connect()?;
        let mut stmt = conn.prepare(&sql)?;
        let rows = if include_backfill || digest_date.is_none() {
            stmt.query_map(params![window_start_iso, window_end_iso, start_date, end_date], row_to_vuln)?
        } else {
            stmt.query_map(
                params![window_start_iso, window_end_iso, start_date, end_date, digest_date.unwrap()],
                row_to_vuln,
            )?
        };
        let mut vulns = Vec::new();
        for r in rows {
            vulns.push(r?);
        }
        if vulns.is_empty() {
            return Ok(vulns);
        }

        let mut by_key: HashMap<String, Vec<Sighting>> = HashMap::new();
        let mut s_stmt = conn.prepare(
            "SELECT vs.*, s.name AS source_name, s.tier AS source_tier
             FROM vuln_sightings vs
             JOIN sources s ON s.id = vs.source_id
             WHERE vs.vuln_key = ?
             ORDER BY s.tier ASC, vs.source_id ASC",
        )?;
        for v in &mut vulns {
            let s_rows = s_stmt.query_map(params![v.canonical_key], |r| {
                Ok(Sighting {
                    vuln_key: r.get("vuln_key")?,
                    source_id: r.get("source_id")?,
                    source_name: r.get("source_name")?,
                    source_tier: r.get("source_tier")?,
                    source_item_id: r.get("source_item_id")?,
                    url: r.get("url")?,
                    title: r.get("title")?,
                    severity: r.get("severity")?,
                    cvss_score: r.get("cvss_score")?,
                    disclosed_at: r.get("disclosed_at")?,
                    discovered_at: r.get("discovered_at")?,
                })
            })?;
            let list = by_key.entry(v.canonical_key.clone()).or_default();
            for sr in s_rows {
                list.push(sr?);
            }
            v.sightings = by_key.remove(&v.canonical_key).unwrap_or_default();
        }

        if let Some(ids) = source_ids {
            if !ids.is_empty() {
                let allowed: std::collections::HashSet<&str> =
                    ids.iter().map(|s| s.as_str()).collect();
                vulns.retain(|v| {
                    allowed.contains(v.primary_source_id.as_str())
                        || v.sightings
                            .iter()
                            .any(|s| allowed.contains(s.source_id.as_str()))
                });
            }
        }
        Ok(vulns)
    }

    pub fn latest_source_stats(&self) -> Result<Vec<SourceRunStat>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT s.id, s.name, s.kind, s.tier,
                    fr.status, fr.latency_ms, fr.found_count, fr.high_risk_count, fr.new_count, fr.error
             FROM sources s
             LEFT JOIN fetch_runs fr ON fr.id = (
               SELECT id FROM fetch_runs WHERE source_id = s.id ORDER BY id DESC LIMIT 1
             )
             WHERE s.enabled = 1
             ORDER BY s.tier ASC, s.id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SourceRunStat {
                source_id: r.get("id")?,
                source_name: r.get("name")?,
                kind: r.get("kind")?,
                tier: r.get("tier")?,
                status: r.get::<_, Option<String>>("status")?.unwrap_or_else(|| "skipped".to_string()),
                latency_ms: r.get::<_, Option<i64>>("latency_ms")?.unwrap_or(0),
                found_count: r.get::<_, Option<i64>>("found_count")?.unwrap_or(0) as usize,
                high_risk_count: r.get::<_, Option<i64>>("high_risk_count")?.unwrap_or(0) as usize,
                new_count: r.get::<_, Option<i64>>("new_count")?.unwrap_or(0) as usize,
                window_count: 0,
                exclusive_count: 0,
                corroborated_count: 0,
                error: r.get("error")?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_completed_receipt(&self, logical_key: &str) -> Result<Option<(i64, String)>> {
        let conn = self.connect()?;
        conn.query_row(
            "SELECT id, response_json FROM llm_receipts WHERE logical_key = ? AND status = 'completed' AND response_json IS NOT NULL",
            params![logical_key],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_receipt(
        &self,
        logical_key: &str,
        model: &str,
        prompt_version: &str,
        status: &str,
        request_obj: &Value,
        response_obj: Option<&Value>,
        usage_obj: Option<&Value>,
        error: Option<&str>,
        now_iso: &str,
    ) -> Result<i64> {
        let conn = self.connect()?;
        let req_json = serde_json::to_string(request_obj)?;
        let resp_json = response_obj.map(serde_json::to_string).transpose()?;
        let usage_json = usage_obj.map(serde_json::to_string).transpose()?;
        conn.execute(
            "INSERT INTO llm_receipts (logical_key, model, prompt_version, status, request_json, response_json, usage_json, error, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(logical_key) DO UPDATE SET
               status = excluded.status,
               response_json = excluded.response_json,
               usage_json = excluded.usage_json,
               error = excluded.error,
               updated_at = excluded.updated_at",
            params![logical_key, model, prompt_version, status, req_json, resp_json, usage_json, error, now_iso, now_iso],
        )?;
        let id: i64 = conn.query_row("SELECT id FROM llm_receipts WHERE logical_key = ?", params![logical_key], |r| r.get(0))?;
        Ok(id)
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
        let sources = self.list_sources(false)?;
        let last_scheduled_run_date = self.get_last_scheduled_run_date()?;
        let conn = self.connect()?;
        let vulnerabilities_total: i64 = conn.query_row("SELECT COUNT(*) FROM vulnerabilities", [], |r| r.get(0))?;
        let high_risk_total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM vulnerabilities WHERE severity IN ('CRITICAL', 'HIGH') OR cvss_score >= 7.0 OR is_kev = 1",
            [],
            |r| r.get(0),
        )?;
        let completed_llm_receipts: i64 =
            conn.query_row("SELECT COUNT(*) FROM llm_receipts WHERE status = 'completed'", [], |r| r.get(0))?;
        let mut stmt = conn.prepare(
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
            sources,
            vulnerabilities_total,
            high_risk_total,
            completed_llm_receipts,
            last_scheduled_run_date,
            recent_deliveries,
        })
    }

    pub fn seed_default_bots_and_schedules(&self, now_iso: &str) -> Result<usize> {
        let conn = self.connect()?;
        let bot_count: i64 = conn.query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0))?;
        let sched_count: i64 = conn.query_row("SELECT COUNT(*) FROM schedules", [], |r| r.get(0))?;
        drop(conn);

        if bot_count == 0 {
            let legacy = self.get_settings().unwrap_or_default();
            let radar_params = VulnRadarParams {
                source_ids: vec![
                    "cisa_kev".into(),
                    "ghsa".into(),
                    "redhat_cve".into(),
                    "nvd_cve".into(),
                ],
                lookback_hours: legacy.lookback_hours.max(1),
                all_high: legacy.all_high,
                include_backfill: false,
                github_token: legacy.github_token.clone(),
                nvd_api_key: legacy.nvd_api_key.clone(),
            };
            let radar_cfg = BotConfig {
                params: serde_json::to_value(&radar_params)?,
                llm_enabled: legacy.llm_enabled,
                llm_base_url: legacy.llm_base_url,
                llm_api_key: legacy.llm_api_key,
                llm_model: legacy.llm_model,
                llm_timeout_seconds: legacy.llm_timeout_seconds,
                prompt_override: String::new(),
                notify_enabled: legacy.notify_enabled,
                notify_channels: legacy.notify_channels,
                webhook_feishu: legacy.webhook_feishu,
                webhook_dingtalk: legacy.webhook_dingtalk,
                webhook_wecom: legacy.webhook_wecom,
                webhook_generic: legacy.webhook_generic,
                ..BotConfig::default()
            };
            self.upsert_bot(
                "vuln_daily_radar",
                "高危漏洞雷达",
                "内置安全能力 Bot：聚合 CISA KEV、GHSA、Red Hat、NVD 过去 24H 高危漏洞并支持外部 AVD 导入。",
                "vuln_radar",
                true,
                &radar_cfg,
                now_iso,
            )?;
        }

        if sched_count == 0 {
            let legacy = self.get_settings().unwrap_or_default();
            self.upsert_schedule(
                "morning_0900",
                "每日 09:00 定时巡检",
                legacy.schedule_enabled,
                legacy.schedule_hour,
                legacy.schedule_minute,
                &[1, 2, 3, 4, 5, 6, 7],
                &["vuln_daily_radar".to_string()],
                now_iso,
            )?;
        }

        Ok(usize::from(bot_count == 0))
    }

    pub fn list_bots(&self) -> Result<Vec<BotRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare("SELECT * FROM bots ORDER BY created_at ASC, id ASC")?;
        let rows = stmt.query_map([], row_to_bot_record)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_bot(&self, bot_id: &str) -> Result<Option<BotRecord>> {
        let conn = self.connect()?;
        conn.query_row("SELECT * FROM bots WHERE id = ?", params![bot_id], row_to_bot_record)
            .optional()
            .map_err(Into::into)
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
        let conn = self.connect()?;
        let cfg_json = serde_json::to_string(config)?;
        conn.execute(
            "INSERT INTO bots (id, name, description, bot_type, enabled, config_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               description = excluded.description,
               bot_type = excluded.bot_type,
               enabled = excluded.enabled,
               config_json = excluded.config_json,
               updated_at = excluded.updated_at",
            params![id, name, description, bot_type, i32::from(enabled), cfg_json, now_iso, now_iso],
        )?;
        drop(conn);
        self.get_bot(id)?
            .ok_or_else(|| anyhow::anyhow!("bot '{id}' not found after upsert"))
    }

    pub fn delete_bot(&self, bot_id: &str, now_iso: &str) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let changed = tx.execute("DELETE FROM bots WHERE id = ?", params![bot_id])?;
        if changed > 0 {
            let mut stmt = tx.prepare("SELECT id, bot_ids_json FROM schedules")?;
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
        let deliveries_json = serde_json::to_string(deliveries)?;
        conn.execute(
            "INSERT INTO bot_runs (
               bot_id, schedule_id, trigger_type, started_at, finished_at, status,
               digest_date, window_start, window_end, focus_count, secondary_count,
               all_sources_failed, digest_json, deliveries_json, error
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
                deliveries_json,
                error
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_bot_runs(&self, bot_id: &str, limit: usize) -> Result<Vec<BotRunRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT * FROM bot_runs WHERE bot_id = ? ORDER BY id DESC LIMIT ?",
        )?;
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
                params![finished_at, status, focus_count, secondary_count, error, bot_id],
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

    pub fn delete_bot_run(&self, bot_id: &str, run_id: i64) -> Result<bool> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "DELETE FROM bot_runs WHERE id = ? AND bot_id = ?",
            params![run_id, bot_id],
        )?;
        if changed > 0 {
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    pub fn clear_bot_runs(&self, bot_id: &str) -> Result<usize> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let changed = tx.execute("DELETE FROM bot_runs WHERE bot_id = ?", params![bot_id])?;
        if changed > 0 {
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn prune_bot_runs(&self, bot_id: &str, keep_latest: usize) -> Result<usize> {
        if keep_latest == 0 {
            return Ok(0);
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "DELETE FROM bot_runs
             WHERE bot_id = ?
               AND id NOT IN (
                 SELECT id FROM bot_runs WHERE bot_id = ? ORDER BY id DESC LIMIT ?
               )",
            params![bot_id, bot_id, keep_latest as i64],
        )?;
        if changed > 0 {
            Self::sync_bot_last_run_from_history(&tx, bot_id)?;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn get_latest_bot_runs_map(&self) -> Result<HashMap<String, BotRunRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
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

    pub fn list_schedules(&self) -> Result<Vec<ScheduleRecord>> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare("SELECT * FROM schedules ORDER BY hour ASC, minute ASC, id ASC")?;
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
        let conn = self.connect()?;
        let clamped_hour = hour.min(23) as i64;
        let clamped_minute = minute.min(59) as i64;
        let weekdays_json = serde_json::to_string(weekdays)?;
        let bot_ids_json = serde_json::to_string(bot_ids)?;

        let prev: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT hour, minute, weekdays_json FROM schedules WHERE id = ?",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let timing_changed = prev
            .as_ref()
            .is_some_and(|(h, m, w)| *h != clamped_hour || *m != clamped_minute || *w != weekdays_json);

        if timing_changed {
            conn.execute(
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
            conn.execute(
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
        drop(conn);
        self.get_schedule(id)?
            .ok_or_else(|| anyhow::anyhow!("schedule '{id}' not found after upsert"))
    }

    pub fn set_schedule_enabled(&self, schedule_id: &str, enabled: bool, now_iso: &str) -> Result<bool> {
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

struct OldVulnRow {
    canonical_key: String,
    cve_id: Option<String>,
    aliases_json: String,
    title: String,
    severity: String,
    cvss_score: Option<f64>,
    is_kev: bool,
    affected_products_json: String,
    disclosed_at: Option<String>,
    disclosed_date_only: bool,
    discovered_at: String,
    is_backfill: bool,
    primary_source_id: String,
    primary_url: String,
    raw_summary: String,
    content_hash: String,
}

fn find_existing_vuln(
    conn: &Connection,
    canonical_key: &str,
    cve_id: Option<&str>,
    aliases: &[String],
) -> Result<Option<OldVulnRow>> {
    if let Some(row) = query_old_row(conn, "SELECT * FROM vulnerabilities WHERE canonical_key = ?", params![canonical_key])? {
        return Ok(Some(row));
    }
    if let Some(cve) = cve_id {
        if let Some(row) = query_old_row(conn, "SELECT * FROM vulnerabilities WHERE cve_id = ?", params![cve])? {
            return Ok(Some(row));
        }
    }
    for alias in aliases {
        if let Some(row) = query_old_row(conn, "SELECT * FROM vulnerabilities WHERE canonical_key = ?", params![alias])? {
            return Ok(Some(row));
        }
        let pattern = format!("%\"{alias}\"%");
        let mut stmt = conn.prepare("SELECT * FROM vulnerabilities WHERE aliases_json LIKE ?")?;
        let candidates = stmt.query_map(params![pattern], map_old_row)?;
        for cand in candidates {
            let cand = cand?;
            let list: Vec<String> = serde_json::from_str(&cand.aliases_json).unwrap_or_default();
            if list.iter().any(|a| a == alias) {
                return Ok(Some(cand));
            }
        }
    }
    Ok(None)
}

fn query_old_row(conn: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Option<OldVulnRow>> {
    conn.query_row(sql, p, map_old_row).optional().map_err(Into::into)
}

fn map_old_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<OldVulnRow> {
    Ok(OldVulnRow {
        canonical_key: r.get("canonical_key")?,
        cve_id: r.get("cve_id")?,
        aliases_json: r.get("aliases_json")?,
        title: r.get("title")?,
        severity: r.get("severity")?,
        cvss_score: r.get("cvss_score")?,
        is_kev: r.get::<_, i32>("is_kev")? != 0,
        affected_products_json: r.get("affected_products_json")?,
        disclosed_at: r.get("disclosed_at")?,
        disclosed_date_only: r.get::<_, i32>("disclosed_date_only")? != 0,
        discovered_at: r.get("discovered_at")?,
        is_backfill: r.get::<_, i32>("is_backfill")? != 0,
        primary_source_id: r.get("primary_source_id")?,
        primary_url: r.get("primary_url")?,
        raw_summary: r.get("raw_summary")?,
        content_hash: r.get("content_hash")?,
    })
}

fn row_to_source_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<SourceRecord> {
    let cfg_str: String = r.get("config_json")?;
    Ok(SourceRecord {
        id: r.get("id")?,
        name: r.get("name")?,
        kind: r.get("kind")?,
        tier: r.get("tier")?,
        enabled: r.get::<_, i32>("enabled")? != 0,
        config: serde_json::from_str(&cfg_str).unwrap_or(Value::Object(Default::default())),
        cursor: r.get("cursor")?,
        initialized_at: r.get("initialized_at")?,
        last_fetch_at: r.get("last_fetch_at")?,
        last_ok_at: r.get("last_ok_at")?,
        last_error: r.get("last_error")?,
    })
}

fn row_to_vuln(r: &rusqlite::Row<'_>) -> rusqlite::Result<Vulnerability> {
    let aliases_str: String = r.get("aliases_json")?;
    let prod_str: String = r.get("affected_products_json")?;
    Ok(Vulnerability {
        canonical_key: r.get("canonical_key")?,
        cve_id: r.get("cve_id")?,
        aliases: serde_json::from_str(&aliases_str).unwrap_or_default(),
        title: r.get("title")?,
        severity: r.get("severity")?,
        cvss_score: r.get("cvss_score")?,
        is_kev: r.get::<_, i32>("is_kev")? != 0,
        affected_products: serde_json::from_str(&prod_str).unwrap_or_default(),
        disclosed_at: r.get("disclosed_at")?,
        disclosed_date_only: r.get::<_, i32>("disclosed_date_only")? != 0,
        discovered_at: r.get("discovered_at")?,
        is_backfill: r.get::<_, i32>("is_backfill")? != 0,
        primary_source_id: r.get("primary_source_id")?,
        primary_url: r.get("primary_url")?,
        raw_summary: r.get("raw_summary")?,
        content_hash: r.get("content_hash")?,
        sightings: Vec::new(),
    })
}

fn normalize_bot_type(raw: &str) -> String {
    match raw {
        "radar" | "sentinel" | "vuln_radar" => "vuln_radar".to_string(),
        "rss" | "rss_digest" => "rss_digest".to_string(),
        "http_monitor" => "http_monitor".to_string(),
        "ai_brief" => "ai_brief".to_string(),
        other => other.to_string(),
    }
}

fn row_to_bot_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotRecord> {
    let cfg_str: String = r.get("config_json")?;
    let raw_type: String = r.get("bot_type")?;
    let bot_type = normalize_bot_type(&raw_type);
    let mut config = serde_json::from_str::<BotConfig>(&cfg_str).unwrap_or_default();
    if bot_type == "vuln_radar" && (config.params.is_null() || config.params.as_object().is_some_and(|m| m.is_empty())) {
        let vp = config.vuln_params();
        if let Ok(v) = serde_json::to_value(vp) {
            config.params = v;
        }
    }
    Ok(BotRecord {
        id: r.get("id")?,
        name: r.get("name")?,
        description: r.get("description")?,
        bot_type,
        enabled: r.get::<_, i32>("enabled")? != 0,
        config,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        last_run_at: r.get("last_run_at")?,
        last_status: r.get("last_status")?,
        last_focus_count: r.get("last_focus_count")?,
        last_secondary_count: r.get("last_secondary_count")?,
        last_error: r.get("last_error")?,
    })
}

fn row_to_bot_run_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<BotRunRecord> {
    let raw_json: String = r.get("digest_json")?;
    let deliv_str: String = r.get("deliveries_json")?;
    let focus_count = r.get::<_, i64>("focus_count")? as usize;
    let secondary_count = r.get::<_, i64>("secondary_count")? as usize;
    let all_sources_failed = r.get::<_, i32>("all_sources_failed")? != 0;

    let (output, digest) = if let Ok(out) = serde_json::from_str::<BotRunOutput>(&raw_json) {
        let d = if out.kind == "vuln_radar" {
            serde_json::from_value::<DailyDigest>(out.payload.clone()).ok()
        } else {
            None
        };
        (out, d)
    } else if let Ok(d) = serde_json::from_str::<DailyDigest>(&raw_json) {
        let out = BotRunOutput {
            kind: "vuln_radar".to_string(),
            title: format!("高危漏洞报告 ({})", d.digest_date),
            summary: format!("重点 {} 条 · 次要 {} 条", d.items.len(), d.secondary_items.len()),
            item_count: d.items.len(),
            markdown: d.markdown.clone(),
            payload: serde_json::to_value(&d).unwrap_or(Value::Null),
        };
        (out, Some(d))
    } else {
        (
            BotRunOutput {
                kind: "unknown".to_string(),
                title: "运行结果".to_string(),
                summary: String::new(),
                item_count: focus_count,
                markdown: String::new(),
                payload: Value::Null,
            },
            None,
        )
    };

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
        digest,
        deliveries: serde_json::from_str(&deliv_str).unwrap_or_default(),
        error: r.get("error")?,
    })
}

fn row_to_schedule_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<ScheduleRecord> {
    let wd_str: String = r.get("weekdays_json")?;
    let bids_str: String = r.get("bot_ids_json")?;
    Ok(ScheduleRecord {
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
