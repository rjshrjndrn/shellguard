//! Shared daemon: load the model once, answer check() over a unix socket.
//!
//!   shellguard --serve        # ~/.cache/shellguard/sock, one JSON line in, one out
//!
//!   agent A ─┐                                 ┌─────────────────────────────┐
//!   agent B ─┼── ~/.cache/shellguard/sock ────▶│ serve(): check() per line    │
//!   agent C ─┘                                 └─────────────────────────────┘
//!
//! Single instance: an exclusive flock on <sock>.lock. Whoever holds it owns the socket
//! path, so it may remove a leftover socket file from a crashed daemon. The kernel drops
//! the lock when the process dies, so a crash never blocks the next start.
//!
//! Exits on its own (clients respawn it) when:
//! - idle for `idle`                          -> no orphan forever
//! - the model file changed or vanished       -> reinstall picks up the new model
//! - its socket file was removed or replaced  -> it would be unreachable
//!
//! Port of src/shellguard/daemon.py; tests/daemon.rs mirrors tests/test_daemon.py.
use crate::check::{check, Scorer, Verdict};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::fs::{File, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Options {
    /// exit after this long without a request
    pub idle: Duration,
    /// how often to look at the clock, the socket file and the model file
    pub poll: Duration,
    /// exit when this file changes or vanishes
    pub model_file: PathBuf,
}

pub fn default_socket() -> PathBuf {
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home).join(".cache").join("shellguard").join("sock")
}

/// What the CLI prints and the daemon sends: the command, then the verdict.
#[derive(Serialize)]
pub struct Answer<'a> {
    pub command: &'a str,
    #[serde(flatten)]
    pub verdict: Verdict,
}

/// Identity of a file: changes when it is rewritten, replaced or removed.
fn file_id(p: &Path) -> Option<(u64, i64, i64, u64)> {
    std::fs::metadata(p).ok().map(|m| (m.ino(), m.mtime(), m.mtime_nsec(), m.size()))
}

type Shared = Arc<Mutex<Option<Box<dyn Scorer + Send>>>>;

/// Run until a stop condition; return why ("idle", "model changed", ...).
/// `load` runs after the socket is up: early requests wait for it instead of failing.
pub fn serve(
    sock: &Path,
    opts: &Options,
    load: impl FnOnce() -> Result<Box<dyn Scorer + Send>>,
) -> Result<String> {
    let dir = sock.parent().context("socket path has no directory")?;
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    let lock_path = sock.with_file_name(format!(
        "{}.lock",
        sock.file_name().context("socket path has no name")?.to_string_lossy()
    ));
    let lock = File::create(&lock_path)?;
    if lock.try_lock().is_err() {
        return Ok("already running".into());
    }

    let model_id = file_id(&opts.model_file);
    let _ = std::fs::remove_file(sock); // we hold the lock: any socket file is a leftover
    let listener = UnixListener::bind(sock)?;
    std::fs::set_permissions(sock, Permissions::from_mode(0o600))?;
    let sock_id = file_id(sock);

    let scorer: Shared = Arc::new(Mutex::new(None));
    let loading = scorer.lock().unwrap_or_else(|e| e.into_inner()); // held until loaded
    let last = Arc::new(Mutex::new(Instant::now()));
    let stop = Arc::new(AtomicBool::new(false));
    {
        let (scorer, last, stop) = (scorer.clone(), last.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(conn) = conn {
                    let (scorer, last) = (scorer.clone(), last.clone());
                    std::thread::spawn(move || handle(conn, &scorer, &last));
                }
            }
        });
    }
    let mut loading = loading;
    let reason = match load() {
        Ok(s) => {
            *loading = Some(s);
            drop(loading);
            watch(sock, opts, sock_id, model_id, &last)
        }
        Err(e) => {
            drop(loading);
            format!("model failed to load: {e:#}")
        }
    };

    stop.store(true, Ordering::SeqCst);
    if reason != "socket gone" {
        let _ = UnixStream::connect(sock); // wake the accept loop so it sees `stop`
        let _ = std::fs::remove_file(sock);
    }
    drop(lock); // releases the flock
    Ok(reason)
}

fn watch(
    sock: &Path,
    opts: &Options,
    sock_id: Option<(u64, i64, i64, u64)>,
    model_id: Option<(u64, i64, i64, u64)>,
    last: &Mutex<Instant>,
) -> String {
    loop {
        std::thread::sleep(opts.poll);
        if file_id(sock) != sock_id {
            return "socket gone".into();
        }
        if file_id(&opts.model_file) != model_id {
            return "model changed".into();
        }
        if last.lock().unwrap_or_else(|e| e.into_inner()).elapsed() > opts.idle {
            return "idle".into();
        }
    }
}

fn handle(conn: UnixStream, scorer: &Shared, last: &Mutex<Instant>) {
    let Ok(mut out) = conn.try_clone() else { return };
    let touch = || *last.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    for line in BufReader::new(conn).lines() {
        let Ok(line) = line else { return };
        touch();
        let reply = answer(&line, scorer);
        if out.write_all(format!("{reply}\n").as_bytes()).is_err() {
            return;
        }
        touch();
    }
}

fn answer(line: &str, scorer: &Shared) -> Value {
    let command = match serde_json::from_str::<Value>(line) {
        Ok(v) => match v.get("command").and_then(Value::as_str) {
            Some(c) if !c.trim().is_empty() => c.to_string(),
            _ => return serde_json::json!({"error": "bad request: command must be a non-empty string"}),
        },
        Err(e) => return serde_json::json!({"error": format!("bad request: {e}")}),
    };
    let mut guard = scorer.lock().unwrap_or_else(|e| e.into_inner()); // one model, one caller
    let Some(s) = guard.as_mut() else {
        return serde_json::json!({"error": "model not loaded"});
    };
    match check(&command, s.as_mut()) {
        Ok(verdict) => serde_json::to_value(Answer { command: &command, verdict }).unwrap_or_default(),
        Err(e) => serde_json::json!({"error": format!("check failed: {e:#}")}),
    }
}
