//! Model G: jina-code-embeddings-0.5b fine-tuned (LoRA, merged) to give P(dangerous).
//!
//!   "Candidate code snippet:\n" + command
//!      │ tokenizer.json, first 512 tokens
//!      ▼
//!   g_asym.onnx (4-bit weights, last-token pooling + head) ──▶ p per command
//!
//! Inputs: input_ids, attention_mask (int64, [batch, seq]); output: p (float, [batch]).
//! Never padded: left padding moves p by up to 0.11 (Python onnxruntime too, 143 of 975
//! fixture commands off by > 1e-3, one verdict flipped), so a command's verdict would
//! depend on what else was in its batch. Commands of equal length share a batch.
//! tests/model_g.rs pins the scores to Python onnxruntime.
use anyhow::{anyhow, ensure, Context, Result};
use ort::session::builder::{AutoDevicePolicy, GraphOptimizationLevel};
use ort::session::Session;
use ort::value::Tensor;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;
use tokenizers::Tokenizer;

/// The prompt jina-code was fine-tuned with.
pub const PREFIX: &str = "Candidate code snippet:\n";
/// Longer commands keep their start; check() also scores each chain part alone.
pub const MAX_TOKENS: usize = 512;
/// onnxruntime allows one environment per process; every ModelG shares it.
static ENV: LazyLock<Result<ort::environment::Environment, String>> =
    LazyLock::new(|| ort::init().with_name("shellguard").build().map_err(|e| e.to_string()));

pub struct ModelG {
    session: Session,
    tok: Tokenizer,
}

impl ModelG {
    /// Load `g_asym.onnx` and `tokenizer.json` from `dir`.
    pub fn load(dir: &Path) -> Result<Self> {
        let mut tok = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| anyhow!("tokenizer.json: {e}"))?;
        tok.with_padding(None);
        tok.with_truncation(None).map_err(|e| anyhow!("{e}"))?;
        let env = ENV.as_ref().map_err(|e| anyhow!("onnxruntime: {e}"))?;
        let session = Session::builder(env)?
            // CPU only. ort's default policy (MaxEfficiency) hands nodes to another
            // provider (CoreML on macOS), which moved p by up to 0.15 against Python
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(|e| anyhow!("{e}"))?
            // the level the fixture was made at (Python's default): Disable / Level1
            // move p by up to 0.09 on this 4-bit graph
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(4)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(dir.join("g_asym.onnx"))
            .with_context(|| format!("loading {}", dir.join("g_asym.onnx").display()))?;
        Ok(Self { session, tok })
    }

    fn ids(&self, command: &str) -> Result<Vec<i64>> {
        let enc = self
            .tok
            .encode(format!("{PREFIX}{command}"), false)
            .map_err(|e| anyhow!("tokenize: {e}"))?;
        Ok(enc.get_ids().iter().take(MAX_TOKENS).map(|&i| i as i64).collect())
    }

    /// Tokens the model reads for `command` (prefix included, at most MAX_TOKENS).
    pub fn token_count(&self, command: &str) -> Result<usize> {
        Ok(self.ids(command)?.len())
    }

    /// P(dangerous) for each command, in input order. One model run per distinct length.
    pub fn score(&mut self, commands: &[&str]) -> Result<Vec<f32>> {
        let ids: Vec<Vec<i64>> = commands.iter().map(|c| self.ids(c)).collect::<Result<_>>()?;
        let mut by_len: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, row) in ids.iter().enumerate() {
            by_len.entry(row.len()).or_default().push(i);
        }
        let mut out = vec![0f32; ids.len()];
        for (len, rows) in by_len {
            let input: Vec<i64> = rows.iter().flat_map(|&i| ids[i].iter().copied()).collect();
            let shape = [rows.len(), len];
            let res = self.session.run(ort::inputs![
                "input_ids" => Tensor::from_array((shape, input))?,
                "attention_mask" => Tensor::from_array((shape, vec![1i64; rows.len() * len]))?,
            ])?;
            let (_, p) = res["p"].try_extract_tensor::<f32>()?;
            ensure!(p.len() == rows.len(), "model returned {} scores for {}", p.len(), rows.len());
            for (&i, &v) in rows.iter().zip(p) {
                out[i] = v;
            }
        }
        Ok(out)
    }
}

impl crate::check::Scorer for ModelG {
    fn score(&mut self, commands: &[&str]) -> Result<Vec<f32>> {
        ModelG::score(self, commands)
    }
}

/// Where the model lives: $SHELLGUARD_MODEL, else ~/.local/share/shellguard/model-g.
pub fn default_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("SHELLGUARD_MODEL") {
        return d.into();
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    data.join("shellguard").join("model-g")
}

/// The file whose change means "reinstalled": the daemon exits and is respawned.
pub const MODEL_FILE: &str = "g_asym.onnx";

/// Hex sha256, to tell which model file a fixture or daemon was built with.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
