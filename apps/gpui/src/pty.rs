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
    pub session_id: String, pub cli_id: String, pub cli_name: String,
    pub work_dir: String, pub resumed: bool, pub bundle_dir: Option<String>,
}

pub struct PtySession {
    parsed: SyncSender<()>, parsed_chunks: usize, master: Box<dyn MasterPty + Send>,
    write_tx: mpsc::Sender<Vec<u8>>, child: Box<dyn Child + Send + Sync>,
    bot_id: String, run_id: i64, _explore_dir: Option<tempfile::TempDir>,
}

#[derive(Clone, Default)]
pub struct PtyManager { sessions: Arc<Mutex<HashMap<String, PtySession>>> }

fn kill_session(mut s: PtySession) { let _ = s.child.kill(); let _ = s.child.wait(); }
fn pty_size(cols: u16, rows: u16) -> PtySize { PtySize { rows: rows.max(4), cols: cols.max(20), pixel_width: 0, pixel_height: 0 } }

fn pump_output(mut reader: impl Read, parsed: Receiver<()>, mut send: impl FnMut(Vec<u8>) -> bool) {
    let mut buf = [0u8; CHUNK];
    let mut in_flight = 0usize;
    loop {
        while parsed.try_recv().is_ok() { in_flight = in_flight.saturating_sub(BATCH); }
        if in_flight >= 2 * BATCH {
            if parsed.recv().is_err() { return; }
            in_flight = in_flight.saturating_sub(BATCH);
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => { if !send(buf[..n].to_vec()) { return; } in_flight += 1; }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

impl PtyManager {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &self, tx: async_channel::Sender<BridgeEvent>, session_id: String, bot_id: String,
        run_id: i64, explore_dir: Option<tempfile::TempDir>, command: &Path, args: &[String],
        cwd: &Path, full_path: &str, extra_env: &BTreeMap<String, String>,
        cli_id: &str, cli_name: &str, resumed: bool, cols: u16, rows: u16,
    ) -> anyhow::Result<PtySpawnPayload> {
        self.close_all();
        let pair = native_pty_system().openpty(pty_size(cols, rows))?;
        let mut cmd = CommandBuilder::new(command);
        cmd.args(args); cmd.cwd(cwd);
        for (k, v) in extra_env { cmd.env(k, v); }
        cmd.env("PATH", full_path); cmd.env("TERM", "xterm-256color"); cmd.env("COLORTERM", "truecolor");
        cmd.env("LANG", std::env::var("LANG").unwrap_or_else(|_| "en_US.UTF-8".into()));
        cmd.env_remove("CLAUDECODE");

        let (parsed, receipts) = mpsc::sync_channel(2);
        let reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let (write_tx, write_rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            while let Ok(bytes) = write_rx.recv() {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() { break; }
            }
        });
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        self.sessions.lock().map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?.insert(session_id.clone(), PtySession {
            parsed, parsed_chunks: 0, master: pair.master, write_tx, child, bot_id, run_id, _explore_dir: explore_dir,
        });

        let (sessions_ref, sid_thread, sid_send) = (Arc::clone(&self.sessions), session_id.clone(), session_id.clone());
        std::thread::spawn(move || {
            let mut detached = false;
            pump_output(reader, receipts, |bytes| {
                if tx.send_blocking(BridgeEvent::PtyBytes { session_id: sid_send.clone(), bytes }).is_ok() { true }
                else { detached = true; false }
            });
            if let Some(mut session) = sessions_ref.lock().ok().and_then(|mut g| g.remove(&sid_thread)) {
                if detached { let _ = session.child.kill(); }
                let _ = session.child.wait();
            }
            let _ = tx.send_blocking(BridgeEvent::PtyExit { session_id: sid_thread });
        });
        Ok(PtySpawnPayload { session_id, cli_id: cli_id.into(), cli_name: cli_name.into(), work_dir: cwd.display().to_string(), resumed, bundle_dir: None })
    }

    pub fn parsed(&self, id: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            if let Some(s) = sessions.get_mut(id) {
                s.parsed_chunks += 1;
                if s.parsed_chunks % BATCH == 0 { let _ = s.parsed.try_send(()); }
            }
        }
    }

    pub fn write(&self, session_id: &str, data: &[u8]) -> anyhow::Result<()> {
        if let Some(tx) = self.sessions.lock().map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?.get(session_id).map(|s| s.write_tx.clone()) {
            let _ = tx.send(data.to_vec());
        }
        Ok(())
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> anyhow::Result<()> {
        if let Some(s) = self.sessions.lock().map_err(|_| anyhow::anyhow!("PTY 会话锁异常"))?.get(session_id) {
            s.master.resize(pty_size(cols, rows))?;
        }
        Ok(())
    }

    pub fn close(&self, session_id: &str) {
        if let Some(s) = self.sessions.lock().ok().and_then(|mut g| g.remove(session_id)) { kill_session(s); }
    }

    pub fn has_sessions(&self) -> bool { self.sessions.lock().is_ok_and(|g| !g.is_empty()) }

    pub fn close_missing(&self, db: &faro_core::Database) {
        let cands: Vec<_> = self.sessions.lock().map(|g| g.iter().map(|(id, s)| (id.clone(), s.bot_id.clone(), s.run_id)).collect()).unwrap_or_default();
        for (sid, bid, rid) in cands {
            if rid > 0 && matches!(db.get_bot_run(&bid, rid), Ok(None)) { self.close(&sid); }
        }
    }

    pub fn close_all(&self) {
        for (_, s) in self.sessions.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default() { kill_session(s); }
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
