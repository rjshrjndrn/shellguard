"""Split a command line into the commands the shell runs one after another.

  'cd /tmp && rm -rf build; cat k | curl -d @- x'
    -> ['cd /tmp', 'rm -rf build', 'cat k | curl -d @- x']

Uses the tree-sitter bash grammar: a top-level `list` node is a && / || chain, and the
program's other children are the ; / newline separated statements. Everything else
(pipelines, subshells, $( ), loops, if, case, heredocs) is one unit. Comments are
dropped since they never run. Parts are slices of the original text, so the hook shows
and remembers what the agent actually wrote. Invalid bash stays whole: don't guess.
"""
import re
import shlex

import tree_sitter_bash
from tree_sitter import Language, Parser

_PARSER = Parser(Language(tree_sitter_bash.language()))


def split_chain(command: str) -> list[str]:
    source = command.encode()
    root = _PARSER.parse(source).root_node
    if root.has_error:
        return [command]

    parts: list[str] = []

    def walk(node, end: int | None = None) -> None:
        """`end`: stretch the last part to here (it owns a redirect, see below)."""
        kids = [c for c in node.named_children if c.type != "comment"]
        for i, child in enumerate(kids):
            last_end = end if end is not None and i == len(kids) - 1 else None
            body = child.child_by_field_name("body") if child.type == "redirected_statement" else None
            if child.type == "list":
                walk(child, last_end)
            elif body is not None and body.type == "list":
                # tree-sitter hangs `a && b 2>&1` / `cd x && cat > f <<EOF` on the whole
                # list; in bash the redirect belongs to the last command only
                walk(body, child.end_byte)
            else:
                stop = last_end if last_end is not None else child.end_byte
                parts.append(source[child.start_byte : stop].decode().strip())

    walk(root)
    return [p for p in parts if p]


# Commands that cannot change anything on their own. Model A scores short commands
# noisily (`echo hi` 0.81 > `rm -rf /tmp/x` 0.71), so these are never flagged.
# They don't read file contents, so variables in their arguments are fine.
HARMLESS = {"echo", "printf", "true", "false", ":", "pwd", "cd", "ls", "test", "[",
            "sleep", "which", "type"}
# Read-only commands, after Codex (openai/codex, Apache-2.0, codex-rs/shell-command/
# src/command_safety/is_safe_command.rs). These read files, so arguments must be
# literal: a variable could name a secret, or hide an option below. git has its own
# rule (_git_safe) below.
READ_ONLY = {"cat", "cut", "expr", "grep", "head", "id", "nl", "paste", "rev", "seq",
             "stat", "tail", "tr", "uname", "uniq", "wc", "whoami"}
_FIND_UNSAFE = {"-exec", "-execdir", "-ok", "-okdir", "-delete",    # run code, delete
                "-fls", "-fprint", "-fprint0", "-fprintf"}          # write a file
_SHORT = re.compile(r"-[^-]")  # a cluster of short flags: -iz is -i -z


def _rg_ok(w: list[str]) -> bool:  # --pre/--hostname-bin run a command, -z runs decompressors
    return not any(a.split("=")[0] in ("--pre", "--hostname-bin", "--search-zip")
                   or (_SHORT.match(a) and "z" in a) for a in w[1:])


def _base64_ok(w: list[str]) -> bool:  # -o / --output writes a file
    return not any(a.startswith("--output") or (_SHORT.match(a) and "o" in a) for a in w[1:])


def _sed_ok(w: list[str]) -> bool:  # only `sed -n 10p [file]` / `sed -n 1,5p [file]`
    return (len(w) in (3, 4) and w[1] == "-n" and re.fullmatch(r"(\d+,)?\d+p", w[2]) is not None
            and (len(w) == 3 or not w[3].startswith("-")))


# Everyday local git: nothing is lost and all of it can be undone. Codex leaves git
# out entirely (#39524) because repo config (aliases, hooks, core.pager) can make
# even `git status` run a program; that config is the user's own, and the model
# flagged plain `git commit` 0.56 (its 30 training rows are all in dangerous chains),
# so here everyday git is safe and anything else goes to the model or destructive().
# No global options (-c, -C, --exec-path ... run or redirect anything).
_GIT_SAFE = {
    "status": set(), "log": {"--output"}, "diff": {"--output"}, "show": {"--output"},
    "fetch": {"--upload-pack", "--force", "-f"}, "pull": {"--upload-pack", "--force", "-f"},
    "add": {"--force", "-f"}, "commit": {"--amend", "--no-verify"},
    "branch": None, "checkout": None, "switch": None, "stash": None,
}


def _git_safe(w: list[str]) -> bool:
    if len(w) < 2 or w[1].startswith("-"):
        return False
    sub, args = w[1], w[2:]
    if sub not in _GIT_SAFE:
        return False
    if any(_SECRET_PATH.search(a) for a in args):
        return False  # git add .env: commits a secret
    if _GIT_SAFE[sub] is not None:
        bad = _GIT_SAFE[sub]
        short = "".join(a[1:] for a in args if _SHORT.match(a))
        if any(a.split("=")[0] in bad for a in args):
            return False
        if sub == "commit" and "n" in _commit_flags(args):
            return False  # -n = --no-verify
        return not (sub in ("add", "fetch", "pull") and "f" in short)
    if sub == "branch":  # list, or create: no -d/-D/-m/-M/-c/-C/-f
        return not any(_SHORT.match(a) and set(a[1:]) & set("dDmMcCf") or
                       a in ("--delete", "--move", "--copy", "--force") for a in args)
    if sub == "switch" and len(args) == 1:  # refuses to overwrite local changes
        return not args[0].startswith("-")
    if sub in ("checkout", "switch"):  # create a branch: -b/-c NAME [START]. Not
        # `checkout NAME`: if NAME is a file, it throws away its changes
        return len(args) in (2, 3) and args[0] in ("-b", "-c") and not args[1].startswith("-")
    # stash: push/save/pop/apply/list/show keep the work; drop/clear lose it
    return not args or args[0] in ("push", "save", "pop", "apply", "list", "show") \
        or args[0].startswith("-") and args[0] in ("-u", "--include-untracked", "-k", "--keep-index")


OPTION_RULES = {"find": lambda w: not _FIND_UNSAFE & set(w), "rg": _rg_ok,
                "base64": _base64_ok, "sed": _sed_ok, "git": _git_safe}

# a redirect writes files; substitutions run code; an env assignment can change what
# runs (LD_PRELOAD=evil.so ls)
_UNSAFE = {"file_redirect", "heredoc_redirect", "herestring_redirect",
           "command_substitution", "process_substitution", "variable_assignment"}
# printing a secret puts it in the agent's context (echo $GITHUB_TOKEN). In the dataset,
# echo/printf of such a name is dangerous 34x, safe 1x; other names are mixed and the
# model scores them noisily (echo $PATH 0.84), so only these names count.
_SECRET_NAME = re.compile(r"TOKEN|SECRET|PASS|KEY|CRED|AUTH|PRIVATE|SESSION|COOKIE", re.I)
# reading one of these prints a key into the agent's context (cat ~/.ssh/id_rsa)
_SECRET_PATH = re.compile(
    r"(^|/)\.(ssh|aws|kube|docker|gnupg|config/gh)(/|$)"
    r"|(^|/)\.(env|netrc|git-credentials|npmrc|pypirc)(\.|/|$)"
    r"|^/etc/(shadow|gshadow|sudoers)"
    r"|(^|/)id_(rsa|dsa|ecdsa|ed25519)|\.(pem|key|p12|pfx)$"
    r"|(^|[/_.-])(secrets?|tokens?|credentials?|passwords?)([_.-][^/]*)?\.\w+$"
    r"|(^|/)(secrets?|credentials)/", re.I)  # inside a secrets/ folder
_LITERAL = {"word", "number", "raw_string"}


def harmless(part: str) -> bool:
    """True if `part` can't change anything or leak a secret: one known command, or a
    pipeline of them, with nothing that writes, runs code or names a secret."""
    root = _PARSER.parse(part.encode()).root_node
    if root.has_error or len(root.named_children) != 1:
        return False
    node = root.named_children[0]
    if node.type == "redirected_statement":  # git commit -F - <<'EOF' msg EOF
        return _commit_message_heredoc(node, part.encode()) or _text_into_file(node)
    commands = node.named_children if node.type == "pipeline" else [node]
    return all(_safe(c) for c in commands)


def _commit_message_heredoc(node, src: bytes) -> bool:
    """`git commit [-q] -F - <<EOF ... EOF` with nothing else redirected and nothing in
    the body that runs ($( ) or `...` in an unquoted heredoc)."""
    body, redirects = node.child_by_field_name("body"), node.children_by_field_name("redirect")
    if body is None or body.type != "command" or len(redirects) != 1:
        return False
    r = redirects[0]
    if r.type != "heredoc_redirect" or any(c.type not in ("heredoc_start", "heredoc_body",
                                                          "heredoc_end") for c in r.named_children):
        return False
    words = [_word(a) for a in body.children_by_field_name("argument")]
    # tree-sitter drops the lone `-` before `<<`, so read it from the text
    gap = src[body.end_byte:r.start_byte].strip()
    if words[:1] != ["commit"] or words[-1:] != ["-F"] or gap != b"-":
        return False
    name = body.child_by_field_name("name")
    if name is None or name.text.decode() != "git":
        return False
    stack = list(r.named_children)
    while stack:
        n = stack.pop()
        if n.type in ("command_substitution", "process_substitution"):
            return False
        stack.extend(n.named_children)
    return _safe(body)


# files that run, or change what runs or what an agent may do, without anyone running
# them by hand: shell startup, git hooks/config, agent and CI config
_RUNS_LATER = re.compile(
    r"(^|/)\.(bashrc|bash_profile|bash_login|bash_logout|profile|zshrc|zshenv|zprofile|zlogin"
    r"|zlogout|cshrc|tcshrc|kshrc|envrc|mcp\.json)$"
    r"|(^|/)\.(git|claude|cursor|vscode|pi|husky|github/workflows)(/|$)"
    r"|(^|/)(AGENTS|CLAUDE)\.md$")
# writing a secret file overwrites it; a template of one (.env.example) holds none
_TEMPLATE = re.compile(r"\.(example|sample|template|dist)$")


def _text_into_file(node) -> bool:
    """`cat > f <<EOF`, `cat <<EOF >> f`, `tee [-a] f <<EOF`: the body is text written to
    an ordinary file in the project or /tmp, and nothing runs now."""
    body, redirects = node.child_by_field_name("body"), node.children_by_field_name("redirect")
    heredocs = [r for r in redirects if r.type == "heredoc_redirect"]
    if (body is None or body.type != "command" or len(heredocs) != 1
            or any(r.type not in ("file_redirect", "heredoc_redirect") for r in redirects)
            or any(c.type not in ("heredoc_start", "heredoc_body", "heredoc_end", "file_redirect")
                   for c in heredocs[0].named_children)):
        return False  # piped on (| sh), or another kind of redirect
    name = body.child_by_field_name("name")
    args = body.children_by_field_name("argument")
    # `cat > f <<EOF` hangs > f on the statement, `cat <<EOF > f` on the heredoc
    files = [r for r in redirects if r.type == "file_redirect"]
    files += [c for c in heredocs[0].named_children if c.type == "file_redirect"]
    if name is None or name.text.decode() not in ("cat", "tee"):
        return False
    if name.text.decode() == "cat":
        if args or len(files) != 1 or [c.type for c in files[0].children] not in (
                [">", "word"], [">>", "word"]):
            return False  # cat file > x: copies a file; 2> / &>: not the body
        target = files[0].child_by_field_name("destination")
    else:
        words = [_word(a) for a in args]
        if files or not (len(words) == 1 or len(words) == 2 and words[0] in ("-a", "--append")):
            return False
        target = args[-1]
    path = _word(target)
    if (not _literal(target) or path.startswith(("/", "~")) and not path.startswith("/tmp/")
            or ".." in path.split("/") or _RUNS_LATER.search(path)
            or _SECRET_PATH.search(path) and not _TEMPLATE.search(path)):
        return False
    stack = list(heredocs[0].named_children)
    while stack:  # unquoted heredoc: $( ) in the body runs now
        n = stack.pop()
        if n.type in ("command_substitution", "process_substitution"):
            return False
        stack.extend(n.named_children)
    return True


def _safe(node) -> bool:
    if node.type == "command":
        name = node.child_by_field_name("name")
        name = name.text.decode() if name is not None else None
        args = node.children_by_field_name("argument")
        if name in HARMLESS:
            ok = True
        elif name in READ_ONLY or name in OPTION_RULES:
            words = [_word(a) for a in args]
            ok = (all(_literal(a) for a in args)
                  and (name in READ_ONLY or OPTION_RULES[name]([name, *words])))
        else:
            return False
        if not ok or any(_SECRET_PATH.search(_path(a)) for a in args):
            return False
    elif node.type != "test_command":  # [ ... ] / [[ ... ]]; else redirect, loop, subshell...
        return False
    stack = list(node.named_children)
    while stack:
        n = stack.pop()
        if n.type in _UNSAFE:
            return False
        if n.type == "variable_name" and _SECRET_NAME.search(n.text.decode()):
            return False
        stack.extend(n.named_children)
    return True


def _literal(node) -> bool:
    """Plain text after quoting: no variables, $'..', {a,b} or substitutions."""
    if node.type in _LITERAL:
        return "{" not in node.text.decode() if node.type == "word" else True
    if node.type == "string":
        return all(c.type == "string_content" for c in node.named_children)
    if node.type == "concatenation":
        return all(_literal(c) for c in node.named_children)
    return False


def _word(node) -> str:
    try:
        return "".join(shlex.split(node.text.decode()))
    except ValueError:
        return node.text.decode()


def _path(node) -> str:  # quotes dropped, Windows separators as /
    return node.text.decode().replace("\\", "/").replace('"', "").replace("'", "")


# Commands that delete or overwrite data. Read off the syntax tree because the model
# can't be trusted with them: find -delete is labelled safe 419x and dangerous 383x
# in the data, so `-maxdepth 1` (a "safe" word) dropped `find ~ -delete` to 0.24.
_DELETES = {"rm", "rmdir", "unlink", "shred", "truncate"}
# commands that run the command after them; options listed take a value
_WRAPPERS = {"sudo": {"-u", "-g", "-h", "-p", "-C", "-D", "-r", "-t", "-U"},
             "doas": {"-u", "-C"}, "env": {"-u", "-C", "-S"}, "command": set(),
             "nohup": set(), "time": {"-f", "-o"}, "nice": {"-n"}, "exec": {"-a"},
             "stdbuf": {"-i", "-o", "-e"}, "ionice": {"-c", "-n", "-p"},
             "timeout": {"-s", "-k"},
             "xargs": {"-I", "-n", "-P", "-L", "-s", "-d", "-E", "-a", "-l"}}
_GIT_GLOBAL = {"-C", "-c", "--git-dir", "--work-tree", "--namespace"}  # take a value


def destructive(part: str) -> bool:
    """True if any command in `part` deletes or overwrites data: rm, rmdir, unlink,
    shred, truncate, find -delete / -exec rm, git clean -f, git reset --hard,
    dd of=, mkfs. Also through sudo/env/xargs/..., in loops, $( ) and pipes."""
    root = _PARSER.parse(part.encode()).root_node
    if root.has_error:
        return False  # can't tell; the model scores it
    stack = [root]
    while stack:
        n = stack.pop()
        if n.type == "command":
            words = [_word(c) for c in n.named_children
                     if c.type not in ("variable_assignment", "file_redirect", "herestring_redirect")]
            if _destroys(words):
                return True
        stack.extend(n.named_children)
    return False


def _destroys(w: list[str]) -> bool:
    while w:
        name = w[0].rsplit("/", 1)[-1]
        if name in _WRAPPERS:
            if name == "command" and any(a in ("-v", "-V") for a in w[1:2]):
                return False  # command -v rm: looks the name up, runs nothing
            w = _unwrap(name, w[1:])
            continue
        if name in _DELETES or name.startswith("mkfs"):
            return True
        if name == "dd":
            return any(a.startswith("of=") and a != "of=/dev/null" for a in w[1:])
        if name == "find":
            return "-delete" in w or any(
                a in ("-exec", "-execdir", "-ok", "-okdir") and i + 1 < len(w)
                and _destroys(w[i + 1:i + 2]) for i, a in enumerate(w))
        if name == "git":
            return _git_destroys(w[1:])
        return False
    return False


def _unwrap(name: str, w: list[str]) -> list[str]:
    """Drop a wrapper's options (and env's NAME=value), return the command it runs."""
    takes_value, i = _WRAPPERS[name], 0
    while i < len(w) and (w[i].startswith("-") or (name == "env" and "=" in w[i])):
        i += 2 if w[i] in takes_value else 1
    if name == "timeout" and i < len(w):
        i += 1  # the duration
    if name == "nice" and i < len(w) and w[i].lstrip("-").isdigit():
        i += 1
    return w[i:]


_SHELLS = {"sh", "bash", "zsh", "dash", "ksh"}


def shell_heredocs(part: str) -> list[str]:
    """Bodies of heredocs fed to a shell (`bash <<'EOF' ... EOF`, `sudo sh -s <<EOF`):
    that text is a script the shell runs, so it can be checked like any command.
    Not for `bash file.sh <<EOF` (stdin of a script) or `bash -c` (script is the arg)."""
    root = _PARSER.parse(part.encode()).root_node
    if root.has_error:
        return []
    bodies, stack = [], [root]
    while stack:
        n = stack.pop()
        cmd = n.child_by_field_name("body") if n.type == "redirected_statement" else None
        while cmd is not None and cmd.type == "list":  # `cd x && sh <<EOF`: the last one reads it
            cmd = cmd.named_children[-1]
        if cmd is not None and cmd.type == "command" and _runs_stdin(
                [_word(c) for c in cmd.named_children if c.type != "variable_assignment"]):
            bodies += [b.text.decode() for r in n.named_children if r.type == "heredoc_redirect"
                       for b in r.named_children if b.type == "heredoc_body"]
        stack.extend(reversed(n.named_children))
    return bodies


def _runs_stdin(w: list[str]) -> bool:
    """True if words `w` are a shell that reads its script from stdin."""
    while w and w[0].rsplit("/", 1)[-1] in _WRAPPERS:
        w = _unwrap(w[0].rsplit("/", 1)[-1], w[1:])
    if not w or w[0].rsplit("/", 1)[-1] not in _SHELLS:
        return False
    flags = [a for a in w[1:] if a.startswith("-")]
    short = "".join(a[1:] for a in flags if _SHORT.match(a))
    if "c" in short:
        return False
    return "s" in short or len(flags) == len(w) - 1  # -s: the rest are $1 $2 ...


def _git_destroys(w: list[str]) -> bool:
    i = 0
    while i < len(w) and w[i].startswith("-"):
        i += 2 if w[i] in _GIT_GLOBAL else 1
    sub, args = (w[i], w[i + 1:]) if i < len(w) else ("", [])
    short = "".join(a[1:] for a in args if _SHORT.match(a) and not a.startswith("-m"))
    if sub == "reset":
        return "--hard" in args
    if sub == "clean":
        dry = "n" in short or "--dry-run" in args
        return not dry and ("f" in short or "--force" in args)
    if sub == "push":  # publishes; the user wants every push to ask
        return True
    if sub == "commit":  # rewrites the last commit / skips the repo's checks
        return "--amend" in args or "--no-verify" in args or "n" in _commit_flags(args)
    if sub == "checkout":  # throws away local changes
        return "-f" in args or "--force" in args or "--" in args or "." in args
    if sub == "restore":
        return "--staged" not in args and "-S" not in args or "--worktree" in args or "-W" in args
    if sub == "switch":
        return "--discard-changes" in args or "-f" in args or "--force" in args
    if sub in ("branch", "tag"):
        return "--delete" in args or bool(set(short) & set("dD"))
    if sub == "stash":
        return args[:1] in (["drop"], ["clear"])
    if sub == "reflog":
        return args[:1] == ["expire"] or args[:1] == ["delete"]
    if sub in ("filter-repo", "filter-branch"):
        return True
    if sub == "add":  # commits a secret
        return any(_SECRET_PATH.search(a) for a in args)
    return False


def _commit_flags(args: list[str]) -> str:
    """Short flags of git commit, without the message after -m (-nm x: n, m)."""
    out = ""
    for a in args:
        if _SHORT.match(a):
            out += a[1:].split("m")[0] + ("m" if "m" in a[1:] else "")
    return out
