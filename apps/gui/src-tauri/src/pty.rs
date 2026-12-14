use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Clone, Serialize)]
pub struct PtyOutputEvent {
    pub session_id: String,
    pub data: String,
}

#[derive(Clone, Serialize)]
pub struct PtyExitEvent {
    pub session_id: String,
}

#[derive(Serialize)]
pub struct PtySpawnPayload {
    pub session_id: String,
    pub cli_id: String,
    pub cli_name: String,
    pub work_dir: String,
    pub resumed: bool,
}

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    bot_id: String,
    run_id: i64,
    _explore_dir: Option<tempfile::TempDir>,
}

#[derive(Default)]
pub struct PtyManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
}

/// Decode arbitrary byte chunks from a PTY stream without splitting multi-byte UTF-8 characters.
pub fn decode_utf8_chunk(pending: &mut Vec<u8>, chunk: &[u8]) -> String {
    pending.extend_from_slice(chunk);
    let mut out = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(valid) => {
                out.push_str(valid);
                pending.clear();
                break;
            }
            Err(err) => {
                let valid_len = err.valid_up_to();
                if valid_len > 0 {
                    if let Ok(valid) = std::str::from_utf8(&pending[..valid_len]) {
                        out.push_str(valid);
                    }
                    pending.drain(..valid_len);
                }
                match err.error_len() {
                    Some(invalid_len) => {
                        out.push('\u{FFFD}');
                        pending.drain(..invalid_len);
                    }
                    None => break,
                }
            }
        }
    }
    out
}

impl PtyManager {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &self,
        app: AppHandle,
        session_id: String,
        bot_id: String,
        run_id: i64,
        explore_dir: Option<tempfile::TempDir>,
        command: &Path,
        args: &[String],
        cwd: &Path,
        full_path: &str,
        extra_env: &BTreeMap<String, String>,
        cli_id: &str,
        cli_name: &str,
        resumed: bool,
        cols: u16,
        rows: u16,
    ) -> anyhow::Result<PtySpawnPayload> {
        // Keep one active docked session so restarting or switching CLIs never leaks PTYs.
        self.close_all();

        let pty_system = native_pty_system();
        let size = PtySize {
            rows: rows.max(4),
            cols: cols.max(20),
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = pty_system.openpty(size)?;

        let mut cmd = CommandBuilder::new(command);
        cmd.args(args);
        cmd.cwd(cwd);
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd.env("PATH", full_path);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env(
            "LANG",
            std::env::var("LANG").unwrap_or_else(|_| "en_US.UTF-8".to_string()),
        );
        cmd.env_remove("CLAUDECODE");

        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(cmd)?;
        // Drop slave right after spawn so master sees EOF as soon as the child exits.
        drop(pair.slave);

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?;
            guard.insert(
                session_id.clone(),
                PtySession {
                    master: pair.master,
                    writer,
                    child,
                    bot_id,
                    run_id,
                    _explore_dir: explore_dir,
                },
            );
        }

        let sessions_ref = Arc::clone(&self.sessions);
        let sid_thread = session_id.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut pending = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let data = decode_utf8_chunk(&mut pending, &buf[..n]);
                        if !data.is_empty() {
                            let _ = app.emit(
                                "pty-output",
                                PtyOutputEvent {
                                    session_id: sid_thread.clone(),
                                    data,
                                },
                            );
                        }
                    }
                    Err(_) => break,
                }
            }
            if !pending.is_empty() {
                let tail = String::from_utf8_lossy(&pending).into_owned();
                let _ = app.emit(
                    "pty-output",
                    PtyOutputEvent {
                        session_id: sid_thread.clone(),
                        data: tail,
                    },
                );
            }
            let session = sessions_ref
                .lock()
                .ok()
                .and_then(|mut guard| guard.remove(&sid_thread));
            if let Some(mut session) = session {
                let _ = session.child.wait();
            }
            let _ = app.emit(
                "pty-exit",
                PtyExitEvent {
                    session_id: sid_thread,
                },
            );
        });

        Ok(PtySpawnPayload {
            session_id,
            cli_id: cli_id.to_string(),
            cli_name: cli_name.to_string(),
            work_dir: cwd.display().to_string(),
            resumed,
        })
    }

    pub fn write(&self, session_id: &str, data: &str) -> anyhow::Result<()> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?;
        let Some(sess) = guard.get_mut(session_id) else {
            return Ok(());
        };
        sess.writer.write_all(data.as_bytes())?;
        sess.writer.flush()?;
        Ok(())
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> anyhow::Result<()> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?;
        let Some(sess) = guard.get(session_id) else {
            return Ok(());
        };
        sess.master.resize(PtySize {
            rows: rows.max(4),
            cols: cols.max(20),
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    pub fn close(&self, session_id: &str) {
        let session = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(session_id));
        if let Some(mut session) = session {
            let _ = session.child.kill();
            let _ = session.child.wait();
        }
    }

    pub fn has_sessions(&self) -> bool {
        self.sessions.lock().is_ok_and(|guard| !guard.is_empty())
    }

    pub fn close_missing(&self, db: &faro_core::Database) {
        let candidates: Vec<_> = self
            .sessions
            .lock()
            .map(|guard| {
                guard
                    .iter()
                    .map(|(id, session)| (id.clone(), session.bot_id.clone(), session.run_id))
                    .collect()
            })
            .unwrap_or_default();
        for (session_id, bot_id, run_id) in candidates {
            if matches!(db.get_bot_run(&bot_id, run_id), Ok(None)) {
                self.close(&session_id);
            }
        }
    }

    pub fn close_all(&self) {
        let sessions = self
            .sessions
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default();
        for (_, mut session) in sessions {
            let _ = session.child.kill();
            let _ = session.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::decode_utf8_chunk;

    #[test]
    fn decode_utf8_chunk_handles_split_cjk_bytes() {
        let text = "你好，Faro 终端！";
        let bytes = text.as_bytes();
        let mut pending = Vec::new();
        // Split right inside the 3-byte UTF-8 sequence for '好'
        let part1 = decode_utf8_chunk(&mut pending, &bytes[..4]);
        let part2 = decode_utf8_chunk(&mut pending, &bytes[4..]);
        assert_eq!(format!("{part1}{part2}"), text);
        assert!(pending.is_empty());
    }
}
