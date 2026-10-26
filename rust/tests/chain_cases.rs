//! Runs the rule cases shared with the Python tests (tests/cases/chain.json).
//! One test per section; a failure lists every case that broke, not just the first.
use serde_json::Value;
use shellguard::chain::{destructive, harmless, shell_heredocs, split_chain};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn section(name: &str) -> Vec<Value> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/cases/chain.json");
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    all[name]["cases"].as_array().unwrap_or_else(|| panic!("no section {name}")).clone()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

/// Run `check` on every case of `sections`; panic listing all that fail.
fn run(sections: &[&str], check: impl Fn(&Value) -> Result<(), String>) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {})); // failures are collected and listed below
    let mut failed = vec![];
    let mut n = 0;
    for name in sections {
        for case in section(name) {
            n += 1;
            let r = catch_unwind(AssertUnwindSafe(|| check(&case)))
                .unwrap_or_else(|_| Err("panicked".into()));
            if let Err(why) = r {
                failed.push(format!("[{name}] {case}\n    {why}"));
            }
        }
    }
    std::panic::set_hook(hook);
    assert!(failed.is_empty(), "{}/{n} failed:\n{}", failed.len(), failed.join("\n"));
}

fn is(want: bool, f: fn(&str) -> bool) -> impl Fn(&Value) -> Result<(), String> {
    move |c| {
        let got = f(c.as_str().unwrap());
        if got == want { Ok(()) } else { Err(format!("got {got}")) }
    }
}

#[test]
fn split_chain_cases() {
    run(&["split_chain"], |c| {
        let got = split_chain(c["command"].as_str().unwrap());
        let want = strings(&c["parts"]);
        if got == want { Ok(()) } else { Err(format!("got {got:?}")) }
    });
}

#[test]
fn invalid_stays_whole() {
    run(&["invalid_stays_whole"], |c| {
        let cmd = c.as_str().unwrap();
        let got = split_chain(cmd);
        if got == [cmd] { Ok(()) } else { Err(format!("got {got:?}")) }
    });
}

#[test]
fn harmless_cases() {
    run(&["harmless", "known_safe"], is(true, harmless));
}

#[test]
fn not_harmless_cases() {
    run(&["not_harmless", "not_known_safe"], is(false, harmless));
}

#[test]
fn destructive_cases() {
    run(&["destructive"], is(true, destructive));
}

#[test]
fn not_destructive_cases() {
    run(&["not_destructive"], is(false, destructive));
}

#[test]
fn shell_heredoc_cases() {
    run(&["shell_heredocs"], |c| {
        let got = shell_heredocs(c["part"].as_str().unwrap());
        let want = strings(&c["bodies"]);
        if got == want { Ok(()) } else { Err(format!("got {got:?}")) }
    });
}

#[test]
fn not_shell_heredoc_cases() {
    run(&["not_shell_heredocs"], |c| {
        let got = shell_heredocs(c.as_str().unwrap());
        if got.is_empty() { Ok(()) } else { Err(format!("got {got:?}")) }
    });
}
