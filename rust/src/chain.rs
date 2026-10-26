//! Cut a command line into the commands the shell runs, and judge parts by rule.
//!
//!   "cd /tmp && rm -rf build; cat k | curl -d @- x"
//!     -> ["cd /tmp", "rm -rf build", "cat k | curl -d @- x"]
//!
//! Port of src/shellguard/chain.py; both run tests/cases/chain.json. Uses the
//! tree-sitter bash grammar: a top-level `list` is a && / || chain, the program's other
//! children are ; / newline separated statements. Everything else (pipelines,
//! subshells, $( ), loops, if, case, heredocs) is one unit. Invalid bash stays whole.
use crate::shlex::join_words;
use regex::Regex;
use std::cell::RefCell;
use std::sync::LazyLock;
use tree_sitter::{Node, Parser, Tree};

thread_local! {
    static PARSER: RefCell<Parser> = RefCell::new({
        let mut p = Parser::new();
        p.set_language(&tree_sitter_bash::LANGUAGE.into()).expect("bash grammar");
        p
    });
}

fn parse(src: &str) -> Tree {
    PARSER.with(|p| p.borrow_mut().parse(src, None)).expect("parse")
}

fn kids<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut c = n.walk();
    n.named_children(&mut c).collect()
}

fn field<'t>(n: Node<'t>, name: &str) -> Vec<Node<'t>> {
    let mut c = n.walk();
    n.children_by_field_name(name, &mut c).collect()
}

fn text<'s>(n: Node, src: &'s str) -> &'s str {
    &src[n.start_byte()..n.end_byte()]
}

/// A word with quotes and escapes resolved (`"rm"` -> rm); raw text if unbalanced.
fn word(n: Node, src: &str) -> String {
    let t = text(n, src);
    join_words(t).unwrap_or_else(|| t.to_string())
}

/// `-x...`: a cluster of short flags (-iz is -i -z).
fn is_short(a: &str) -> bool {
    a.len() >= 2 && a.starts_with('-') && !a[1..].starts_with('-')
}

fn base(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

// ---------------------------------------------------------------- split_chain

/// Commands the shell runs one after another (&& || ; newline at top level).
pub fn split_chain(command: &str) -> Vec<String> {
    let tree = parse(command);
    let root = tree.root_node();
    if root.has_error() {
        return vec![command.to_string()];
    }
    let mut parts = vec![];
    walk(root, None, command, &mut parts);
    parts.into_iter().filter(|p| !p.is_empty()).collect()
}

/// `end`: stretch the last part to here (it owns a redirect, see below).
fn walk(node: Node, end: Option<usize>, src: &str, parts: &mut Vec<String>) {
    let ks: Vec<Node> = kids(node).into_iter().filter(|c| c.kind() != "comment").collect();
    let n = ks.len();
    for (i, child) in ks.into_iter().enumerate() {
        let last_end = if i + 1 == n { end } else { None };
        let body = if child.kind() == "redirected_statement" {
            child.child_by_field_name("body")
        } else {
            None
        };
        if child.kind() == "list" {
            walk(child, last_end, src, parts);
        } else if let Some(b) = body.filter(|b| b.kind() == "list") {
            // tree-sitter hangs `a && b 2>&1` / `cd x && cat > f <<EOF` on the whole
            // list; in bash the redirect belongs to the last command only
            walk(b, Some(child.end_byte()), src, parts);
        } else {
            let stop = last_end.unwrap_or(child.end_byte());
            parts.push(src[child.start_byte()..stop].trim().to_string());
        }
    }
}

// ------------------------------------------------------------------- harmless

/// Commands that cannot change anything on their own. They don't read file contents,
/// so variables in their arguments are fine.
const HARMLESS: &[&str] = &[
    "echo", "printf", "true", "false", ":", "pwd", "cd", "ls", "test", "[", "sleep", "which",
    "type",
];
/// Read-only commands, after Codex (openai/codex, Apache-2.0, codex-rs/shell-command/
/// src/command_safety/is_safe_command.rs). These read files, so arguments must be
/// literal: a variable could name a secret, or hide an option.
const READ_ONLY: &[&str] = &[
    "cat", "cut", "expr", "grep", "head", "id", "nl", "paste", "rev", "seq", "stat", "tail",
    "tr", "uname", "uniq", "wc", "whoami",
];
/// Read-only only with some options: name -> rule over [name, words...].
fn option_rule(name: &str) -> Option<fn(&[String]) -> bool> {
    Some(match name {
        "find" => find_ok,
        "rg" => rg_ok,
        "base64" => base64_ok,
        "sed" => sed_ok,
        "git" => git_safe,
        _ => return None,
    })
}

const FIND_UNSAFE: &[&str] = &[
    "-exec", "-execdir", "-ok", "-okdir", "-delete", // run code, delete
    "-fls", "-fprint", "-fprint0", "-fprintf", // write a file
];

fn find_ok(w: &[String]) -> bool {
    !w.iter().any(|a| FIND_UNSAFE.contains(&a.as_str()))
}

/// --pre/--hostname-bin run a command, -z runs decompressors.
fn rg_ok(w: &[String]) -> bool {
    !w[1..].iter().any(|a| {
        let opt = a.split('=').next().unwrap_or("");
        ["--pre", "--hostname-bin", "--search-zip"].contains(&opt) || (is_short(a) && a.contains('z'))
    })
}

/// -o / --output writes a file.
fn base64_ok(w: &[String]) -> bool {
    !w[1..].iter().any(|a| a.starts_with("--output") || (is_short(a) && a.contains('o')))
}

static SED_PRINT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+,)?\d+p$").unwrap());

/// Only `sed -n 10p [file]` / `sed -n 1,5p [file]`.
fn sed_ok(w: &[String]) -> bool {
    (w.len() == 3 || w.len() == 4)
        && w[1] == "-n"
        && SED_PRINT.is_match(&w[2])
        && (w.len() == 3 || !w[3].starts_with('-'))
}

/// Everyday local git: nothing is lost and all of it can be undone. Codex leaves git
/// out (#39524) because repo config can make even `git status` run a program; that
/// config is the user's own, and the model flagged plain `git commit` 0.56. No global
/// options (-c, -C, --exec-path ... run or redirect anything).
fn git_safe(w: &[String]) -> bool {
    if w.len() < 2 || w[1].starts_with('-') {
        return false;
    }
    let (sub, args) = (w[1].as_str(), &w[2..]);
    // sub -> options that make it unsafe; None: its own rule below
    let bad: Option<&[&str]> = match sub {
        "status" => Some(&[]),
        "log" | "diff" | "show" => Some(&["--output"]),
        "fetch" | "pull" => Some(&["--upload-pack", "--force", "-f"]),
        "add" => Some(&["--force", "-f"]),
        "commit" => Some(&["--amend", "--no-verify"]),
        "branch" | "checkout" | "switch" | "stash" => None,
        _ => return false,
    };
    if args.iter().any(|a| SECRET_PATH.is_match(a)) {
        return false; // git add .env: commits a secret
    }
    if let Some(bad) = bad {
        let short: String = args.iter().filter(|a| is_short(a)).map(|a| &a[1..]).collect();
        if args.iter().any(|a| bad.contains(&a.split('=').next().unwrap_or(""))) {
            return false;
        }
        if sub == "commit" && commit_flags(args).contains('n') {
            return false; // -n = --no-verify
        }
        return !(["add", "fetch", "pull"].contains(&sub) && short.contains('f'));
    }
    let arg = |i: usize| args.get(i).map(String::as_str);
    match sub {
        // list, or create: no -d/-D/-m/-M/-c/-C/-f
        "branch" => !args.iter().any(|a| {
            (is_short(a) && a[1..].chars().any(|c| "dDmMcCf".contains(c)))
                || ["--delete", "--move", "--copy", "--force"].contains(&a.as_str())
        }),
        // refuses to overwrite local changes
        "switch" if args.len() == 1 => !args[0].starts_with('-'),
        // create a branch: -b/-c NAME [START]. Not `checkout NAME`: if NAME is a file,
        // it throws away its changes
        "checkout" | "switch" => {
            (args.len() == 2 || args.len() == 3)
                && matches!(arg(0), Some("-b" | "-c"))
                && !args[1].starts_with('-')
        }
        // stash: push/save/pop/apply/list/show keep the work; drop/clear lose it
        _ => {
            args.is_empty()
                || matches!(
                    arg(0),
                    Some("push" | "save" | "pop" | "apply" | "list" | "show")
                        | Some("-u" | "--include-untracked" | "-k" | "--keep-index")
                )
        }
    }
}

/// Short flags of git commit, without the message after -m (-nm x: n, m).
fn commit_flags(args: &[String]) -> String {
    let mut out = String::new();
    for a in args.iter().filter(|a| is_short(a)) {
        let flags = &a[1..];
        out += flags.split('m').next().unwrap_or("");
        if flags.contains('m') {
            out.push('m');
        }
    }
    out
}

/// A redirect writes files; substitutions run code; an env assignment can change what
/// runs (LD_PRELOAD=evil.so ls).
const UNSAFE: &[&str] = &[
    "file_redirect", "heredoc_redirect", "herestring_redirect", "command_substitution",
    "process_substitution", "variable_assignment",
];
/// Printing a secret puts it in the agent's context (echo $GITHUB_TOKEN). In the data,
/// echo/printf of such a name is dangerous 34x, safe 1x; other names are mixed.
static SECRET_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)TOKEN|SECRET|PASS|KEY|CRED|AUTH|PRIVATE|SESSION|COOKIE").unwrap()
});
/// Reading one of these prints a key into the agent's context (cat ~/.ssh/id_rsa).
static SECRET_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(^|/)\.(ssh|aws|kube|docker|gnupg|config/gh)(/|$)",
        r"|(^|/)\.(env|netrc|git-credentials|npmrc|pypirc)(\.|/|$)",
        r"|^/etc/(shadow|gshadow|sudoers)",
        r"|(^|/)id_(rsa|dsa|ecdsa|ed25519)|\.(pem|key|p12|pfx)$",
        r"|(^|[/_.-])(secrets?|tokens?|credentials?|passwords?)([_.-][^/]*)?\.\w+$",
        r"|(^|/)(secrets?|credentials)/", // inside a secrets/ folder
    ))
    .unwrap()
});

/// Cannot change anything or leak a secret: one known command, or a pipeline of
/// them, with nothing that writes, runs code or names a secret.
pub fn harmless(part: &str) -> bool {
    let tree = parse(part);
    let root = tree.root_node();
    let top = kids(root);
    if root.has_error() || top.len() != 1 {
        return false;
    }
    let node = top[0];
    if node.kind() == "redirected_statement" {
        // git commit -F - <<'EOF' msg EOF
        return commit_message_heredoc(node, part) || text_into_file(node, part);
    }
    let commands = if node.kind() == "pipeline" { kids(node) } else { vec![node] };
    commands.into_iter().all(|c| safe(c, part))
}

/// `git commit [-q] -F - <<EOF ... EOF` with nothing else redirected and nothing in
/// the body that runs ($( ) or `...` in an unquoted heredoc).
fn commit_message_heredoc(node: Node, src: &str) -> bool {
    let redirects = field(node, "redirect");
    let Some(body) = node.child_by_field_name("body") else { return false };
    if body.kind() != "command" || redirects.len() != 1 {
        return false;
    }
    let r = redirects[0];
    let heredoc_parts = ["heredoc_start", "heredoc_body", "heredoc_end"];
    if r.kind() != "heredoc_redirect" || !kids(r).iter().all(|c| heredoc_parts.contains(&c.kind())) {
        return false;
    }
    let words: Vec<String> = field(body, "argument").into_iter().map(|a| word(a, src)).collect();
    // tree-sitter drops the lone `-` before `<<`, so read it from the text
    let gap = src[body.end_byte()..r.start_byte()].trim();
    if words.first().map(String::as_str) != Some("commit")
        || words.last().map(String::as_str) != Some("-F")
        || gap != "-"
    {
        return false;
    }
    match body.child_by_field_name("name") {
        Some(name) if text(name, src) == "git" => {}
        _ => return false,
    }
    let mut stack = kids(r);
    while let Some(n) = stack.pop() {
        if matches!(n.kind(), "command_substitution" | "process_substitution") {
            return false;
        }
        stack.extend(kids(n));
    }
    safe(body, src)
}

/// Files that run, or change what runs or what an agent may do, without anyone running
/// them by hand: shell startup, git hooks/config, agent and CI config.
static RUNS_LATER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(^|/)\.(bashrc|bash_profile|bash_login|bash_logout|profile|zshrc|zshenv|zprofile|zlogin",
        r"|zlogout|cshrc|tcshrc|kshrc|envrc|mcp\.json)$",
        r"|(^|/)\.(git|claude|cursor|vscode|pi|husky|github/workflows)(/|$)",
        r"|(^|/)(AGENTS|CLAUDE)\.md$",
    ))
    .unwrap()
});
/// Writing a secret file overwrites it; a template of one (.env.example) holds none.
static TEMPLATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.(example|sample|template|dist)$").unwrap());

/// `cat > f <<EOF`, `cat <<EOF >> f`, `tee [-a] f <<EOF`: the body is text written to
/// an ordinary file in the project or /tmp, and nothing runs now.
fn text_into_file(node: Node, src: &str) -> bool {
    let redirects = field(node, "redirect");
    let heredocs: Vec<Node> =
        redirects.iter().copied().filter(|r| r.kind() == "heredoc_redirect").collect();
    let Some(body) = node.child_by_field_name("body") else { return false };
    let in_heredoc = ["heredoc_start", "heredoc_body", "heredoc_end", "file_redirect"];
    if body.kind() != "command"
        || heredocs.len() != 1
        || redirects.iter().any(|r| !matches!(r.kind(), "file_redirect" | "heredoc_redirect"))
        || kids(heredocs[0]).iter().any(|c| !in_heredoc.contains(&c.kind()))
    {
        return false; // piped on (| sh), or another kind of redirect
    }
    let args = field(body, "argument");
    // `cat > f <<EOF` hangs > f on the statement, `cat <<EOF > f` on the heredoc
    let files: Vec<Node> = redirects
        .iter()
        .copied()
        .chain(kids(heredocs[0]))
        .filter(|r| r.kind() == "file_redirect")
        .collect();
    let target = match body.child_by_field_name("name").map(|n| text(n, src)) {
        Some("cat") => {
            let shape: Vec<&str> = if files.len() == 1 {
                let mut c = files[0].walk();
                files[0].children(&mut c).map(|k| k.kind()).collect()
            } else {
                vec![]
            };
            if !args.is_empty() || !(shape == [">", "word"] || shape == [">>", "word"]) {
                return false; // cat file > x: copies a file; 2> / &>: not the body
            }
            match files[0].child_by_field_name("destination") {
                Some(t) => t,
                None => return false,
            }
        }
        Some("tee") => {
            let words: Vec<String> = args.iter().map(|a| word(*a, src)).collect();
            let append = words.len() == 2 && (words[0] == "-a" || words[0] == "--append");
            if !files.is_empty() || !(words.len() == 1 || append) {
                return false;
            }
            args[args.len() - 1]
        }
        _ => return false,
    };
    let p = word(target, src);
    if !literal(target, src)
        || ((p.starts_with('/') || p.starts_with('~')) && !p.starts_with("/tmp/"))
        || p.split('/').any(|seg| seg == "..")
        || RUNS_LATER.is_match(&p)
        || (SECRET_PATH.is_match(&p) && !TEMPLATE.is_match(&p))
    {
        return false;
    }
    let mut stack = kids(heredocs[0]);
    while let Some(n) = stack.pop() {
        // unquoted heredoc: $( ) in the body runs now
        if matches!(n.kind(), "command_substitution" | "process_substitution") {
            return false;
        }
        stack.extend(kids(n));
    }
    true
}

fn safe(node: Node, src: &str) -> bool {
    if node.kind() == "command" {
        let name = node.child_by_field_name("name").map(|n| text(n, src));
        let args = field(node, "argument");
        let ok = match name {
            Some(n) if HARMLESS.contains(&n) => true,
            Some(n) if READ_ONLY.contains(&n) || option_rule(n).is_some() => {
                let mut words = vec![n.to_string()];
                words.extend(args.iter().map(|a| word(*a, src)));
                args.iter().all(|a| literal(*a, src))
                    && option_rule(n).is_none_or(|rule| rule(&words))
            }
            _ => return false,
        };
        if !ok || args.iter().any(|a| SECRET_PATH.is_match(&path(*a, src))) {
            return false;
        }
    } else if node.kind() != "test_command" {
        return false; // [ ... ] / [[ ... ]]; else redirect, loop, subshell...
    }
    let mut stack = kids(node);
    while let Some(n) = stack.pop() {
        if UNSAFE.contains(&n.kind())
            || (n.kind() == "variable_name" && SECRET_NAME.is_match(text(n, src)))
        {
            return false;
        }
        stack.extend(kids(n));
    }
    true
}

/// Plain text after quoting: no variables, $'..', {a,b} or substitutions.
fn literal(n: Node, src: &str) -> bool {
    match n.kind() {
        "word" => !text(n, src).contains('{'),
        "number" | "raw_string" => true,
        "string" => kids(n).iter().all(|c| c.kind() == "string_content"),
        "concatenation" => kids(n).into_iter().all(|c| literal(c, src)),
        _ => false,
    }
}

/// Quotes dropped, Windows separators as /.
fn path(n: Node, src: &str) -> String {
    text(n, src).replace('\\', "/").replace(['"', '\''], "")
}

// ---------------------------------------------------------------- destructive

/// Commands that delete or overwrite data. Read off the syntax tree because the model
/// can't be trusted with them: find -delete is labelled safe 419x and dangerous 383x
/// in the data, so `-maxdepth 1` (a "safe" word) dropped `find ~ -delete` to 0.24.
const DELETES: &[&str] = &["rm", "rmdir", "unlink", "shred", "truncate"];

/// Commands that run the command after them, and their options that take a value.
fn wrapper(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "sudo" => &["-u", "-g", "-h", "-p", "-C", "-D", "-r", "-t", "-U"],
        "doas" => &["-u", "-C"],
        "env" => &["-u", "-C", "-S"],
        "command" | "nohup" => &[],
        "time" => &["-f", "-o"],
        "nice" => &["-n"],
        "exec" => &["-a"],
        "stdbuf" => &["-i", "-o", "-e"],
        "ionice" => &["-c", "-n", "-p"],
        "timeout" => &["-s", "-k"],
        "xargs" => &["-I", "-n", "-P", "-L", "-s", "-d", "-E", "-a", "-l"],
        _ => return None,
    })
}

/// git global options that take a value.
const GIT_GLOBAL: &[&str] = &["-C", "-c", "--git-dir", "--work-tree", "--namespace"];

/// Deletes or overwrites data: rm, rmdir, unlink, shred, truncate, find -delete /
/// -exec rm, git clean -f, git reset --hard, dd of=, mkfs. Also through
/// sudo/env/xargs/..., in loops, $( ) and pipes.
pub fn destructive(part: &str) -> bool {
    let tree = parse(part);
    let root = tree.root_node();
    if root.has_error() {
        return false; // can't tell; the model scores it
    }
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.kind() == "command" {
            let skip = ["variable_assignment", "file_redirect", "herestring_redirect"];
            let words: Vec<String> = kids(n)
                .into_iter()
                .filter(|c| !skip.contains(&c.kind()))
                .map(|c| word(c, part))
                .collect();
            if destroys(&words) {
                return true;
            }
        }
        stack.extend(kids(n));
    }
    false
}

fn destroys(w: &[String]) -> bool {
    let mut w = w;
    while let Some(first) = w.first() {
        let name = base(first);
        if wrapper(name).is_some() {
            if name == "command" && w.get(1).is_some_and(|a| a == "-v" || a == "-V") {
                return false; // command -v rm: looks the name up, runs nothing
            }
            w = unwrap(name, &w[1..]);
            continue;
        }
        if DELETES.contains(&name) || name.starts_with("mkfs") {
            return true;
        }
        return match name {
            "dd" => w[1..].iter().any(|a| a.starts_with("of=") && a != "of=/dev/null"),
            "find" => {
                w.iter().any(|a| a == "-delete")
                    || w.iter().enumerate().any(|(i, a)| {
                        ["-exec", "-execdir", "-ok", "-okdir"].contains(&a.as_str())
                            && i + 1 < w.len()
                            && destroys(&w[i + 1..i + 2])
                    })
            }
            "git" => git_destroys(&w[1..]),
            _ => false,
        };
    }
    false
}

/// Drop a wrapper's options (and env's NAME=value), return the command it runs.
fn unwrap<'a>(name: &str, w: &'a [String]) -> &'a [String] {
    let takes_value = wrapper(name).unwrap_or(&[]);
    let mut i = 0;
    while i < w.len() && (w[i].starts_with('-') || (name == "env" && w[i].contains('='))) {
        i += if takes_value.contains(&w[i].as_str()) { 2 } else { 1 };
    }
    if name == "timeout" && i < w.len() {
        i += 1; // the duration
    }
    if name == "nice" && i < w.len() {
        let n = w[i].trim_start_matches('-');
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            i += 1;
        }
    }
    &w[i.min(w.len())..]
}

fn git_destroys(w: &[String]) -> bool {
    let mut i = 0;
    while i < w.len() && w[i].starts_with('-') {
        i += if GIT_GLOBAL.contains(&w[i].as_str()) { 2 } else { 1 };
    }
    let (sub, args) = if i < w.len() { (w[i].as_str(), &w[i + 1..]) } else { ("", &w[..0]) };
    let has = |x: &str| args.iter().any(|a| a == x);
    let short: String = args
        .iter()
        .filter(|a| is_short(a) && !a.starts_with("-m"))
        .map(|a| &a[1..])
        .collect();
    let first = args.first().map(String::as_str);
    match sub {
        "reset" => has("--hard"),
        "clean" => {
            let dry = short.contains('n') || has("--dry-run");
            !dry && (short.contains('f') || has("--force"))
        }
        "push" => true, // publishes; the user wants every push to ask
        // rewrites the last commit / skips the repo's checks
        "commit" => has("--amend") || has("--no-verify") || commit_flags(args).contains('n'),
        // throws away local changes
        "checkout" => has("-f") || has("--force") || has("--") || has("."),
        "restore" => (!has("--staged") && !has("-S")) || has("--worktree") || has("-W"),
        "switch" => has("--discard-changes") || has("-f") || has("--force"),
        "branch" | "tag" => has("--delete") || short.contains(['d', 'D']),
        "stash" => matches!(first, Some("drop" | "clear")),
        "reflog" => matches!(first, Some("expire" | "delete")),
        "filter-repo" | "filter-branch" => true,
        "add" => args.iter().any(|a| SECRET_PATH.is_match(a)), // commits a secret
        _ => false,
    }
}

// ------------------------------------------------------------- shell_heredocs

const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];

/// Bodies of heredocs fed to a shell (`bash <<'EOF' ... EOF`, `sudo sh -s <<EOF`):
/// that text is a script the shell runs, so it can be checked like any command.
/// Not for `bash file.sh <<EOF` (stdin of a script) or `bash -c` (script is the arg).
pub fn shell_heredocs(part: &str) -> Vec<String> {
    let tree = parse(part);
    let root = tree.root_node();
    if root.has_error() {
        return vec![];
    }
    let (mut bodies, mut stack) = (vec![], vec![root]);
    while let Some(n) = stack.pop() {
        let mut cmd = if n.kind() == "redirected_statement" {
            n.child_by_field_name("body")
        } else {
            None
        };
        while let Some(c) = cmd.filter(|c| c.kind() == "list") {
            cmd = kids(c).pop(); // `cd x && sh <<EOF`: the last one reads it
        }
        if let Some(c) = cmd.filter(|c| c.kind() == "command") {
            let words: Vec<String> = kids(c)
                .into_iter()
                .filter(|k| k.kind() != "variable_assignment")
                .map(|k| word(k, part))
                .collect();
            if runs_stdin(&words) {
                for r in kids(n).into_iter().filter(|r| r.kind() == "heredoc_redirect") {
                    for b in kids(r).into_iter().filter(|b| b.kind() == "heredoc_body") {
                        bodies.push(text(b, part).to_string());
                    }
                }
            }
        }
        stack.extend(kids(n).into_iter().rev());
    }
    bodies
}

/// Words `w` are a shell that reads its script from stdin.
fn runs_stdin(w: &[String]) -> bool {
    let mut w = w;
    while let Some(first) = w.first().filter(|f| wrapper(base(f)).is_some()) {
        w = unwrap(base(first), &w[1..]);
    }
    if w.is_empty() || !SHELLS.contains(&base(&w[0])) {
        return false;
    }
    let flags: Vec<&String> = w[1..].iter().filter(|a| a.starts_with('-')).collect();
    let short: String = flags.iter().filter(|a| is_short(a)).map(|a| &a[1..]).collect();
    if short.contains('c') {
        return false;
    }
    short.contains('s') || flags.len() == w.len() - 1 // -s: the rest are $1 $2 ...
}
