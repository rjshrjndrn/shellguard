//! Model G in Rust gives the same P(dangerous) as Python onnxruntime.
//! Reference: tests/cases/model_g.json (scripts/model_g_fixture.py). Needs models/g/;
//! skipped (with a message) when the model isn't downloaded. One model shared by all
//! tests (5 copies x 4 threads starved each other for 15+ minutes); scores every 5th
//! case here, all of them with SG_ALL=1 (make parity-model).
use serde_json::Value;
use shellguard::model::ModelG;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard};

const TOL: f32 = 1e-3;

fn model_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../models/g"))
}

fn fixture() -> Value {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/cases/model_g.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

static MODEL: LazyLock<Option<Mutex<ModelG>>> = LazyLock::new(|| {
    if !model_dir().join("g_asym.onnx").exists() {
        eprintln!("SKIP: models/g/g_asym.onnx not present");
        return None;
    }
    Some(Mutex::new(ModelG::load(&model_dir()).expect("load model")))
});

fn load() -> Option<MutexGuard<'static, ModelG>> {
    MODEL.as_ref().map(|m| m.lock().unwrap_or_else(|e| e.into_inner()))
}

fn cases() -> Vec<(String, usize, f32)> {
    let f = fixture();
    f["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let cmd = c["command"].as_str().unwrap().to_string();
            (cmd, c["tokens"].as_u64().unwrap() as usize, c["p"].as_f64().unwrap() as f32)
        })
        .enumerate()
        .filter(|(i, _)| std::env::var("SG_ALL").is_ok() || i % 5 == 0)
        .map(|(_, c)| c)
        .collect()
}

#[test]
fn tokenizes_like_python() {
    let Some(m) = load() else { return };
    let bad: Vec<String> = cases()
        .iter()
        .filter_map(|(c, n, _)| {
            let got = m.token_count(c).unwrap();
            (got != *n).then(|| format!("{c:.60?}: got {got}, want {n}"))
        })
        .collect();
    assert!(bad.is_empty(), "{} mismatches:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn scores_match_python_one_at_a_time() {
    let Some(mut m) = load() else { return };
    let mut worst = 0f32;
    let bad: Vec<String> = cases()
        .iter()
        .filter_map(|(c, _, want)| {
            let got = m.score(&[c.as_str()]).unwrap()[0];
            worst = worst.max((got - want).abs());
            ((got - want).abs() > TOL).then(|| format!("{c:.60?}: got {got}, want {want}"))
        })
        .collect();
    eprintln!("max |rust - python| = {worst:.2e}");
    assert!(bad.is_empty(), "{} over {TOL}:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn batch_scores_match_single() {
    // check() scores the whole command and its parts in one call: neighbours in a batch
    // must not move a score (left padding did, by up to 0.11)
    let Some(mut m) = load() else { return };
    let cs = cases();
    let mut worst = 0f32;
    for chunk in cs.chunks(16) {
        let cmds: Vec<&str> = chunk.iter().map(|(c, _, _)| c.as_str()).collect();
        let got = m.score(&cmds).unwrap();
        assert_eq!(got.len(), cmds.len());
        for ((c, _, want), g) in chunk.iter().zip(got) {
            worst = worst.max((g - want).abs());
            assert!((g - want).abs() <= TOL, "{c:.60?}: batched {g}, want {want}");
        }
    }
    eprintln!("max |batched - python| = {worst:.2e}");
}

#[test]
fn empty_batch_is_empty() {
    let Some(mut m) = load() else { return };
    assert!(m.score(&[]).unwrap().is_empty());
}

#[test]
fn fixture_matches_model_file() {
    use std::io::Read;
    if !model_dir().join("g_asym.onnx").exists() {
        return;
    }
    let want = fixture()["model_sha256"].as_str().unwrap().to_string();
    let mut f = std::fs::File::open(model_dir().join("g_asym.onnx")).unwrap();
    let mut buf = vec![];
    f.read_to_end(&mut buf).unwrap();
    let got = shellguard::model::sha256_hex(&buf);
    assert_eq!(got, want, "models/g/g_asym.onnx is not the model the fixture was made with");
}
