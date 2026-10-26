//! Differential testing aid: one JSON string per stdin line -> one JSON verdict line.
use shellguard::chain::{destructive, harmless, shell_heredocs, split_chain};
use std::io::{BufRead, Write};

fn main() {
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in std::io::stdin().lock().lines() {
        let cmd: String = serde_json::from_str(&line.unwrap()).unwrap();
        let v = serde_json::json!({
            "split": split_chain(&cmd), "harmless": harmless(&cmd),
            "destructive": destructive(&cmd), "heredocs": shell_heredocs(&cmd),
        });
        writeln!(out, "{v}").unwrap();
    }
}
