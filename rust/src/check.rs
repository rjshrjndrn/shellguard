//! check(command): rules + model -> verdict, shared by the CLI and the daemon.
//!
//!   check("cd /tmp && rm -rf build && ls")
//!     -> {"label": "dangerous", "danger_probability": 1.0,
//!         "flagged": [{"part": "rm -rf build", "danger_probability": 1.0}]}
//!
//! Dangerous if the whole command OR any non-harmless part of the chain scores >= the
//! threshold: scoring only the whole let a long script dilute a dangerous line.
//! flagged = every part >= threshold, highest first; the whole command if no part is
//! dangerous alone (the danger is the combination). Harmless parts are never flagged;
//! a command made only of them is safe without asking the model. Destructive parts are
//! flagged 1.0 without asking it. Port of src/shellguard/check.py; tests/cases/check.json.
use crate::chain::{destructive, harmless, shell_heredocs, split_chain};
use anyhow::{ensure, Result};
use serde::Serialize;

pub const THRESHOLD: f32 = 0.35;

/// Anything that turns commands into P(dangerous): model G, or a fake in tests.
pub trait Scorer {
    fn score(&mut self, commands: &[&str]) -> Result<Vec<f32>>;
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Flag {
    pub part: String,
    pub danger_probability: f64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Verdict {
    pub label: &'static str,
    pub danger_probability: f64,
    pub flagged: Vec<Flag>,
}

/// Round like Python's round(x, 3): correctly rounded from the exact value.
fn round3(x: f32) -> f64 {
    format!("{:.3}", x as f64).parse().unwrap_or(x as f64)
}

pub fn check(command: &str, score: &mut dyn Scorer) -> Result<Verdict> {
    let mut parts = split_chain(command);
    let mut i = 0;
    while i < parts.len() {
        // `bash <<EOF` runs its body: check those commands too (grows: nesting)
        let more: Vec<String> =
            shell_heredocs(&parts[i]).iter().flat_map(|b| split_chain(b)).collect();
        parts.extend(more);
        i += 1;
    }
    let mut seen = std::collections::HashSet::new();
    parts.retain(|p| seen.insert(p.clone())); // unique, order kept
    if !parts.is_empty() && parts.iter().all(|p| harmless(p)) {
        return Ok(Verdict { label: "safe", danger_probability: 0.0, flagged: vec![] });
    }
    let ruled: Vec<&String> = parts.iter().filter(|p| destructive(p)).collect();
    let mut hits: Vec<(f32, &str)> = ruled.iter().map(|p| (1.0, p.as_str())).collect();
    let rest: Vec<&str> = parts
        .iter()
        .filter(|p| !ruled.contains(p) && !harmless(p))
        .map(String::as_str)
        .collect();
    let (mut p, mut qs) = (0f32, vec![]);
    if !rest.is_empty() || ruled.is_empty() {
        // something left the rules can't judge
        let risky: Vec<&str> = if parts != [command] { rest } else { vec![] };
        let batch: Vec<&str> = std::iter::once(command).chain(risky.iter().copied()).collect();
        let scores = score.score(&batch)?; // one batch
        ensure!(scores.len() == batch.len(), "scorer returned {} for {}", scores.len(), batch.len());
        p = scores[0];
        qs = scores[1..].to_vec();
        hits.extend(qs.iter().zip(&risky).filter(|(q, _)| **q >= THRESHOLD).map(|(q, s)| (*q, *s)));
    }
    hits.sort_by(|a, b| b.0.total_cmp(&a.0)); // stable: ties keep their order
    let mut flagged: Vec<Flag> = hits
        .iter()
        .map(|(q, s)| Flag { part: s.to_string(), danger_probability: round3(*q) })
        .collect();
    if p >= THRESHOLD && flagged.is_empty() {
        // single command, or the danger is the combination
        flagged.push(Flag { part: command.to_string(), danger_probability: round3(p) });
    }
    let worst = qs.iter().copied().chain([p]).chain(ruled.iter().map(|_| 1.0)).fold(0f32, f32::max);
    Ok(Verdict {
        label: if flagged.is_empty() { "safe" } else { "dangerous" },
        danger_probability: round3(worst),
        flagged,
    })
}
