//! Parity aid: one JSON command per stdin line -> one check() verdict line (model G).
use shellguard::check::check;
use shellguard::model::{default_dir, ModelG};
use std::io::{BufRead, Write};

fn main() {
    let mut m = ModelG::load(&default_dir()).expect("model");
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in std::io::stdin().lock().lines() {
        let cmd: String = serde_json::from_str(&line.unwrap()).unwrap();
        let v = check(&cmd, &mut m).expect("check");
        writeln!(out, "{}", serde_json::to_string(&v).unwrap()).unwrap();
    }
}
