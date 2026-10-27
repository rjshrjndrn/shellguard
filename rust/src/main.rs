//! CLI: shellguard "<command>"  |  echo "<command>" | shellguard  |  shellguard --serve
//!
//! Prints one JSON line. Exit code: 0 safe, 1 dangerous, 2 usage error, 3 could not
//! check (model missing or broken). The model loads only if the rules can't decide.
use shellguard::check::{check, Scorer};
use shellguard::daemon::{default_socket, serve, Answer, Options};
use shellguard::model::{default_dir, ModelG, MODEL_FILE};
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "usage: shellguard \"<command>\"   or   echo \"<command>\" | shellguard\n       \
                     shellguard --serve [--socket PATH] [--idle SECONDS]\n\
                     model: $SHELLGUARD_MODEL, else ~/.local/share/shellguard/model-g";

/// Loads model G on the first score() call.
struct Lazy(Option<ModelG>);
impl Scorer for Lazy {
    fn score(&mut self, commands: &[&str]) -> anyhow::Result<Vec<f32>> {
        if self.0.is_none() {
            self.0 = Some(load()?);
        }
        self.0.as_mut().map_or_else(|| unreachable!(), |m| m.score(commands))
    }
}

fn load() -> anyhow::Result<ModelG> {
    let dir = default_dir();
    ModelG::load(&dir).map_err(|e| {
        anyhow::anyhow!("{e:#}\nmodel G not found or broken in {} (set SHELLGUARD_MODEL)", dir.display())
    })
}

fn serve_main(args: &[String]) -> ExitCode {
    let (mut sock, mut idle) = (default_socket(), 1800.0);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            ("--socket", Some(v)) => sock = PathBuf::from(v),
            ("--idle", Some(v)) => match v.parse() {
                Ok(n) => idle = n,
                Err(_) => return usage(),
            },
            _ => return usage(),
        }
    }
    let opts = Options {
        idle: Duration::from_secs_f64(idle),
        poll: Duration::from_secs(1),
        model_file: default_dir().join(MODEL_FILE),
    };
    match serve(&sock, &opts, || {
        let mut m = load()?;
        m.score(&["ls"])?; // warm up now, not on the first request
        Ok(Box::new(m) as Box<dyn Scorer + Send>)
    }) {
        Ok(reason) => {
            eprintln!("shellguard daemon stopped: {reason}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("shellguard daemon: {e:#}");
            ExitCode::from(3)
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--serve") {
        return serve_main(&args[1..]);
    }
    let command = if args.is_empty() {
        let mut s = String::new();
        if std::io::stdin().read_to_string(&mut s).is_err() {
            return usage();
        }
        s.trim_end_matches('\n').to_string()
    } else {
        args.join(" ")
    };
    if command.trim().is_empty() {
        return usage();
    }
    match check(&command, &mut Lazy(None)) {
        Ok(verdict) => {
            let dangerous = verdict.label == "dangerous";
            match serde_json::to_string(&Answer { command: &command, verdict }) {
                Ok(line) => println!("{line}"),
                Err(e) => {
                    eprintln!("shellguard: {e}");
                    return ExitCode::from(3);
                }
            }
            ExitCode::from(if dangerous { 1 } else { 0 })
        }
        Err(e) => {
            eprintln!("shellguard: {e:#}");
            ExitCode::from(3)
        }
    }
}
