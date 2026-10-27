//! check() against the cases shared with Python (tests/cases/check.json), fake model.
use serde_json::Value;
use shellguard::check::{check, Scorer, THRESHOLD};
use std::collections::HashMap;

struct Fake {
    table: HashMap<String, f32>,
    calls: Vec<Vec<String>>,
}

impl Scorer for Fake {
    fn score(&mut self, commands: &[&str]) -> anyhow::Result<Vec<f32>> {
        self.calls.push(commands.iter().map(|s| s.to_string()).collect());
        Ok(commands.iter().map(|c| self.table.get(*c).copied().unwrap_or(0.0)).collect())
    }
}

fn cases() -> Value {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/cases/check.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn threshold_matches_shared_cases() {
    assert_eq!(cases()["threshold"].as_f64().unwrap() as f32, THRESHOLD);
}

#[test]
fn check_cases() {
    let all = cases();
    let mut failed = vec![];
    for c in all["cases"].as_array().unwrap() {
        let table = c["scores"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_f64().unwrap() as f32))
            .collect();
        let mut fake = Fake { table, calls: vec![] };
        let got = serde_json::to_value(check(c["command"].as_str().unwrap(), &mut fake).unwrap()).unwrap();
        let calls = serde_json::to_value(&fake.calls).unwrap();
        if got != c["want"] || calls != c["calls"] {
            failed.push(format!(
                "{}\n    got  {got} calls {calls}\n    want {} calls {}",
                c["name"], c["want"], c["calls"]
            ));
        }
    }
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}
