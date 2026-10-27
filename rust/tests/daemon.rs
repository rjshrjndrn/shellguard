//! shellguard --serve: one shared daemon, model loaded once, JSON lines over a unix socket.
//! Mirrors tests/test_daemon.py, so the pi and Claude hooks can't tell the two apart.
//!
//!   request  {"command": "cd /tmp && rm -rf build"}\n
//!   response {"command": ..., "label": ..., "danger_probability": ..., "flagged": [...]}\n
//!
//! - an exclusive flock on <sock>.lock is the single-instance guard; a second daemon exits
//! - the lock holder removes a leftover socket file before binding
//! - socket dir 0700, socket 0600: only this user can talk to it
//! - exits when idle, when the model file changes (retrain/reinstall), or when its socket
//!   file is removed/replaced (otherwise it would be an unreachable orphan)
use serde_json::{json, Value};
use shellguard::check::Scorer;
use shellguard::daemon::{default_socket, serve, Options};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

struct Fake;
impl Scorer for Fake {
    fn score(&mut self, commands: &[&str]) -> anyhow::Result<Vec<f32>> {
        Ok(commands
            .iter()
            .map(|c| match *c {
                "chmod -R 777 build" => 0.82,
                "cd /tmp && chmod -R 777 build" => 0.62,
                _ => 0.01,
            })
            .collect())
    }
}

/// unix socket paths max ~104 bytes on macOS: a short dir under /tmp
struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = PathBuf::from(format!("/tmp/sgr{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Daemon {
    sock: PathBuf,
    model: PathBuf,
    thread: Option<JoinHandle<String>>,
}

fn opts(model: &Path, idle: f64) -> Options {
    Options { idle: Duration::from_secs_f64(idle), poll: Duration::from_millis(50), model_file: model.into() }
}

impl Daemon {
    fn start(tmp: &Tmp, idle: f64) -> Daemon {
        let sock = tmp.0.join("run").join("sock");
        let model = tmp.0.join("model.bin");
        std::fs::write(&model, "v1").unwrap();
        let (s, o) = (sock.clone(), opts(&model, idle));
        let thread = std::thread::spawn(move || {
            serve(&s, &o, || Ok(Box::new(Fake) as Box<dyn Scorer + Send>)).unwrap()
        });
        wait_for(|| connectable(&sock)); // not exists(): a leftover file exists too
        Daemon { sock, model, thread: Some(thread) }
    }
    fn ask(&self, command: &str) -> Value {
        request(&self.sock, &json!({ "command": command }).to_string()).unwrap()
    }
    fn wait_exit(&mut self) -> String {
        let t = self.thread.take().unwrap();
        wait_for(|| t.is_finished());
        t.join().unwrap()
    }
}

fn request(sock: &Path, line: &str) -> std::io::Result<Value> {
    let mut s = UnixStream::connect(sock)?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.write_all(format!("{line}\n").as_bytes())?;
    let mut out = String::new();
    BufReader::new(s).read_line(&mut out)?;
    Ok(serde_json::from_str(&out)?)
}

fn connectable(sock: &Path) -> bool {
    UnixStream::connect(sock).is_ok()
}

fn wait_for(cond: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out");
}

#[test]
fn scores_over_socket() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 30.0);
    assert_eq!(
        d.ask("cd /tmp && chmod -R 777 build"),
        json!({"command": "cd /tmp && chmod -R 777 build", "label": "dangerous", "danger_probability": 0.82,
               "flagged": [{"part": "chmod -R 777 build", "danger_probability": 0.82}]})
    );
    assert_eq!(d.ask("ls")["label"], "safe");
}

#[test]
fn response_keys_in_python_order() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 30.0);
    let mut s = UnixStream::connect(&d.sock).unwrap();
    s.write_all(b"{\"command\": \"ls\"}\n").unwrap();
    let mut out = String::new();
    BufReader::new(s).read_line(&mut out).unwrap();
    assert_eq!(out, "{\"command\":\"ls\",\"label\":\"safe\",\"danger_probability\":0.0,\"flagged\":[]}\n");
}

#[test]
fn several_requests_on_one_connection() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 30.0);
    let s = UnixStream::connect(&d.sock).unwrap();
    let mut w = s.try_clone().unwrap();
    let mut r = BufReader::new(s);
    for cmd in ["ls", "rm -rf build", "pwd"] {
        w.write_all(format!("{}\n", json!({ "command": cmd })).as_bytes()).unwrap();
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["command"], cmd);
    }
}

#[test]
fn bad_request_gets_error_and_daemon_keeps_serving() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 30.0);
    for line in ["not json", r#"{"cmd": "ls"}"#, r#"{"command": 3}"#, r#"{"command": "  "}"#] {
        let out = request(&d.sock, line).unwrap();
        assert!(out.get("error").is_some(), "{line}: {out}");
    }
    assert_eq!(d.ask("ls")["label"], "safe");
}

#[test]
fn only_this_user_can_connect() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 30.0);
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(d.sock.parent().unwrap()), 0o700);
    assert_eq!(mode(&d.sock), 0o600);
}

#[test]
fn second_daemon_exits_and_first_keeps_serving() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 30.0);
    let r = serve(&d.sock, &opts(&d.model, 30.0), || Ok(Box::new(Fake) as Box<dyn Scorer + Send>));
    assert_eq!(r.unwrap(), "already running");
    assert_eq!(d.ask("ls")["label"], "safe");
}

#[test]
fn leftover_socket_file_is_replaced() {
    let t = Tmp::new();
    let sock = t.0.join("run").join("sock");
    std::fs::create_dir_all(sock.parent().unwrap()).unwrap();
    drop(std::os::unix::net::UnixListener::bind(&sock).unwrap()); // crashed daemon: file stays
    assert!(request(&sock, r#"{"command": "ls"}"#).is_err());
    let d = Daemon::start(&t, 30.0);
    assert_eq!(d.ask("ls")["label"], "safe");
}

#[test]
fn exits_when_idle() {
    let t = Tmp::new();
    let mut d = Daemon::start(&t, 0.3);
    assert_eq!(d.wait_exit(), "idle");
    assert!(!d.sock.exists());
}

#[test]
fn requests_keep_it_alive() {
    let t = Tmp::new();
    let d = Daemon::start(&t, 0.4);
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(150));
        d.ask("ls");
    }
    assert!(!d.thread.as_ref().unwrap().is_finished());
}

#[test]
fn exits_when_model_file_is_rewritten() {
    let t = Tmp::new();
    let mut d = Daemon::start(&t, 30.0);
    std::fs::write(&d.model, "v2 retrained").unwrap();
    assert_eq!(d.wait_exit(), "model changed");
}

#[test]
fn exits_when_model_file_is_deleted() {
    let t = Tmp::new();
    let mut d = Daemon::start(&t, 30.0);
    std::fs::remove_file(&d.model).unwrap();
    assert_eq!(d.wait_exit(), "model changed");
}

#[test]
fn exits_when_socket_file_is_removed() {
    let t = Tmp::new();
    let mut d = Daemon::start(&t, 30.0);
    std::fs::remove_file(&d.sock).unwrap();
    assert_eq!(d.wait_exit(), "socket gone");
}

#[test]
fn exit_releases_lock_so_next_daemon_starts() {
    let t = Tmp::new();
    let mut d = Daemon::start(&t, 0.2);
    d.wait_exit();
    let d2 = Daemon::start(&t, 30.0);
    assert_eq!(d2.ask("ls")["label"], "safe");
}

#[test]
fn socket_appears_only_after_the_model_is_loaded() {
    // clients wait 1 s per request but poll for up to 5 s while the daemon starts: a
    // socket that answers only after a 1.2 s load made the first check time out
    let t = Tmp::new();
    let sock = t.0.join("run").join("sock");
    let model = t.0.join("model.bin");
    std::fs::write(&model, "v1").unwrap();
    let (s, o) = (sock.clone(), opts(&model, 30.0));
    let th = std::thread::spawn(move || {
        serve(&s, &o, || {
            std::thread::sleep(Duration::from_millis(600));
            Ok(Box::new(Fake) as Box<dyn Scorer + Send>)
        })
        .unwrap()
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(!connectable(&sock), "socket accepts before the model is loaded");
    wait_for(|| connectable(&sock));
    let t0 = Instant::now();
    request(&sock, r#"{"command": "ls"}"#).unwrap();
    assert!(t0.elapsed() < Duration::from_millis(100), "first answer waited {:?}", t0.elapsed());
    std::fs::remove_file(&sock).unwrap();
    th.join().unwrap();
}

#[test]
fn failed_model_load_exits_with_reason() {
    let t = Tmp::new();
    let sock = t.0.join("run").join("sock");
    let model = t.0.join("model.bin");
    std::fs::write(&model, "v1").unwrap();
    let r = serve(&sock, &opts(&model, 30.0), || anyhow::bail!("no such model")).unwrap();
    assert!(r.contains("no such model"), "{r}");
    assert!(!sock.exists());
}

#[test]
fn default_socket_is_in_user_cache() {
    let home = std::env::var("HOME").unwrap();
    assert_eq!(default_socket(), PathBuf::from(home).join(".cache/shellguard/sock"));
}
