use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;

use crate::bridge::BridgeEvent;

const BATCH: usize = 4;
const CHUNK: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct PtySpawnPayload {
    pub session_id: String,
    pub cli_id: String,
    pub cli_name: String,
    pub work_dir: String,
    pub resumed: bool,
}

pub struct PtySession {
    parsed: SyncSender<()>,
    parsed_chunks: usize,
    master: Box<dyn MasterPty + Send>,
    write_tx: mpsc::Sender<Vec<u8>>,
    child: Box<dyn Child + Send + Sync>,
    bot_id: String,
    run_id: i64,
    _explore_dir: Option<tempfile::TempDir>,
}

#[derive(Clone, Default)]
pub struct PtyManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
}

fn pump_output(mut reader: impl Read, parsed: Receiver<()>, mut send: impl FnMut(Vec<u8>) -> bool) {
    let mut buf = [0u8; CHUNK];
    let mut in_flight = 0usize;
    loop {
        while parsed.try_recv().is_ok() {
            in_flight = in_flight.saturating_sub(BATCH);
        }
        if in_flight >= 2 * BATCH {
            if parsed.recv().is_err() {
                return;
            }
            in_flight = in_flight.saturating_sub(BATCH);
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if !send(buf[..n].to_vec()) {
                    return;
                }
                in_flight += 1;
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

impl PtyManager {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &self,
        tx: async_channel::Sender<BridgeEvent>,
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

        let (parsed, receipts) = mpsc::sync_channel(2);
        let reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let (write_tx, write_rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            while let Ok(bytes) = write_rx.recv() {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    break;
                }
            }
        });
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?;
            guard.insert(
                session_id.clone(),
                PtySession {
                    parsed,
                    parsed_chunks: 0,
                    master: pair.master,
                    write_tx,
                    child,
                    bot_id,
                    run_id,
                    _explore_dir: explore_dir,
                },
            );
        }

        let sessions_ref = Arc::clone(&self.sessions);
        let sid_thread = session_id.clone();
        let sid_send = session_id.clone();
        std::thread::spawn(move || {
            let mut detached = false;
            pump_output(reader, receipts, |bytes| {
                if tx
                    .send_blocking(BridgeEvent::PtyBytes {
                        session_id: sid_send.clone(),
                        bytes,
                    })
                    .is_ok()
                {
                    true
                } else {
                    detached = true;
                    false
                }
            });
            let session = sessions_ref
                .lock()
                .ok()
                .and_then(|mut guard| guard.remove(&sid_thread));
            if let Some(mut session) = session {
                if detached {
                    let _ = session.child.kill();
                }
                let _ = session.child.wait();
            }
            let _ = tx.send_blocking(BridgeEvent::PtyExit {
                session_id: sid_thread,
            });
        });

        Ok(PtySpawnPayload {
            session_id,
            cli_id: cli_id.to_string(),
            cli_name: cli_name.to_string(),
            work_dir: cwd.display().to_string(),
            resumed,
        })
    }

    pub fn parsed(&self, id: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            if let Some(session) = sessions.get_mut(id) {
                session.parsed_chunks += 1;
                if session.parsed_chunks.is_multiple_of(BATCH) {
                    let _ = session.parsed.try_send(());
                }
            }
        }
    }

    pub fn write(&self, session_id: &str, data: &[u8]) -> anyhow::Result<()> {
        let tx = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?
            .get(session_id)
            .map(|sess| sess.write_tx.clone());
        let Some(tx) = tx else {
            return Ok(());
        };
        let _ = tx.send(data.to_vec());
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
        self.sessions.lock().map(|g| !g.is_empty()).unwrap_or(false)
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
            if run_id <= 0 {
                continue;
            }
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
    use super::*;
    use std::io::Cursor;

    #[test]
    fn stream_round_trips_split_utf8_and_final_prompt() {
        let (tx, rx) = mpsc::sync_channel(2);
        let mut bytes = vec![b'a'; CHUNK - 1];
        bytes.extend_from_slice("追问\x1b[0m".repeat(24000).as_bytes());
        bytes.extend_from_slice(b"> ");
        let mut result = Vec::new();
        let mut chunks = 0;
        pump_output(Cursor::new(&bytes), rx, |chunk| {
            result.extend_from_slice(&chunk);
            chunks += 1;
            if chunks % BATCH == 0 {
                tx.try_send(()).unwrap();
            }
            true
        });
        assert_eq!(bytes.len(), result.len());
        assert!(bytes == result);
    }

    #[test]
    fn closing_stalled_session_releases_reader_at_window_limit() {
        let (tx, rx) = mpsc::sync_channel(2);
        drop(tx);
        let mut count = 0;
        pump_output(std::io::repeat(42), rx, |_| {
            count += 1;
            count <= 2 * BATCH
        });
        assert_eq!(count, 2 * BATCH);
    }
}
