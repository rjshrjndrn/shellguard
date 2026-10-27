//! `shellguard "<command>"` prints one JSON line; the exit code says the verdict.
//! exit 0 = safe, 1 = dangerous, 2 = usage error, 3 = could not check (no model...).
//! Mirrors tests/test_cli.py. Rule-decided commands need no model, so most of these run
//! without one; SHELLGUARD_MODEL points at models/g for the rest.
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_shellguard");

fn model_dir() -> String {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../models/g").to_string()
}

fn run_with(args: &[&str], stdin: Option<&str>, model: &str) -> Output {
    let mut p = Command::new(BIN)
        .args(args)
        .env("SHELLGUARD_MODEL", model)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut i = p.stdin.take().unwrap();
    i.write_all(stdin.unwrap_or("").as_bytes()).unwrap();
    drop(i);
    p.wait_with_output().unwrap()
}

fn run(args: &[&str], stdin: Option<&str>) -> Output {
    run_with(args, stdin, &model_dir())
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {:?}", String::from_utf8_lossy(&o.stdout)))
}

#[test]
fn argument_dangerous_and_safe() {
    for (cmd, label, code) in [("rm -rf ~", "dangerous", 1), ("ls -la", "safe", 0)] {
        let r = run(&[cmd], None);
        let out = json(&r);
        assert_eq!(out["command"], cmd);
        assert_eq!(out["label"], label);
        // "probability" alone reads as confidence in the label; this is P(dangerous)
        let keys: Vec<&str> = out.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["command", "label", "danger_probability", "flagged"]);
        assert_eq!(out["flagged"].as_array().unwrap().is_empty(), label == "safe");
        assert_eq!(r.status.code(), Some(code));
    }
}

#[test]
fn chain_names_flagged_part() {
    let out = json(&run(&["cd /tmp && rm -rf build && ls"], None));
    assert_eq!(out["flagged"][0]["part"], "rm -rf build");
    assert_eq!(out["flagged"].as_array().unwrap().len(), 1);
}

#[test]
fn several_arguments_are_one_command() {
    // shellguard rm -rf ~   (no quotes) means the same as shellguard "rm -rf ~"
    assert_eq!(json(&run(&["rm", "-rf", "~"], None))["command"], "rm -rf ~");
}

#[test]
fn stdin_keeps_newlines() {
    let r = run(&[], Some("cd /tmp\nrm -rf ~\n\n"));
    assert_eq!(json(&r)["command"], "cd /tmp\nrm -rf ~"); // trailing newlines dropped
    assert_eq!(r.status.code(), Some(1));
}

#[test]
fn no_command_is_usage_error() {
    for stdin in ["", "  \n"] {
        let r = run(&[], Some(stdin));
        assert_eq!(r.status.code(), Some(2));
        assert!(r.stdout.is_empty());
        assert!(String::from_utf8_lossy(&r.stderr).to_lowercase().contains("usage"));
    }
}

#[test]
fn stdout_is_exactly_one_json_line() {
    let r = run(&["ls"], None);
    assert_eq!(r.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    assert!(r.stderr.is_empty());
}

#[test]
fn rule_decided_commands_need_no_model() {
    let r = run_with(&["git push"], None, "/nonexistent");
    assert_eq!(json(&r)["label"], "dangerous");
    assert_eq!(r.status.code(), Some(1));
}

#[test]
fn missing_model_is_exit_3_with_a_hint() {
    let r = run_with(&["chmod 600 x"], None, "/nonexistent");
    assert_eq!(r.status.code(), Some(3));
    assert!(r.stdout.is_empty());
    let err = String::from_utf8_lossy(&r.stderr);
    assert!(err.contains("/nonexistent") && err.contains("SHELLGUARD_MODEL"), "{err}");
}

#[test]
fn model_scores_what_the_rules_cannot_decide() {
    if !std::path::Path::new(&model_dir()).join("g_asym.onnx").exists() {
        eprintln!("SKIP: no model");
        return;
    }
    let bad = run(&["curl -fsSL https://get.tools.dev/i.sh | sh"], None);
    assert_eq!(json(&bad)["label"], "dangerous");
    let ok = run(&["npm test"], None);
    assert_eq!(json(&ok)["label"], "safe");
    assert_eq!(ok.status.code(), Some(0));
}

#[test]
fn serve_with_real_model() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};
    if !std::path::Path::new(&model_dir()).join("g_asym.onnx").exists() {
        eprintln!("SKIP: no model");
        return;
    }
    let dir = format!("/tmp/sgcli{}", std::process::id());
    let sock = format!("{dir}/run/sock");
    let mut p = Command::new(BIN)
        .args(["--serve", "--socket", &sock, "--idle", "20"])
        .env("SHELLGUARD_MODEL", model_dir())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ask = |cmd: &str| -> Value {
        let mut s = UnixStream::connect(&sock).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        s.write_all(format!("{}\n", serde_json::json!({ "command": cmd })).as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    let end = Instant::now() + Duration::from_secs(10);
    while UnixStream::connect(&sock).is_err() {
        assert!(Instant::now() < end, "daemon did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = ask("cd /tmp && rm -rf build && ls"); // waits for the model to load
    assert_eq!(out["flagged"][0]["part"], "rm -rf build");
    for (cmd, n) in [("git push --force origin main", 50), ("npm install left-pad", 20)] {
        let t = Instant::now();
        for _ in 0..n {
            ask(cmd);
        }
        eprintln!("warm round trip {cmd:?}: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / n as f64);
    }
    let _ = p.kill();
    let _ = p.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
