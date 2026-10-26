//! Python's `"".join(shlex.split(s))`: the words with quotes and escapes resolved.

/// None where Python raises ValueError (unclosed quote, trailing backslash).
pub fn join_words(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {}
            '\\' => out.push(it.next()?),
            '\'' => loop {
                match it.next()? {
                    '\'' => break,
                    x => out.push(x),
                }
            },
            '"' => loop {
                match it.next()? {
                    '"' => break,
                    '\\' => match it.next()? {
                        x @ ('"' | '\\') => out.push(x),
                        x => {
                            out.push('\\');
                            out.push(x);
                        }
                    },
                    x => out.push(x),
                }
            },
            x => out.push(x),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::join_words;

    #[test]
    fn matches_python_shlex() {
        for (s, want) in [
            ("a b", Some("ab")),
            ("'rm'", Some("rm")),
            ("\"rm\"", Some("rm")),
            ("\\rm", Some("rm")),
            ("a\\;b", Some("a;b")),
            ("\"a \\\" \\$x\"", Some("a \" \\$x")),
            ("a'b c'd", Some("ab cd")),
            ("'x", None),
            ("x\\", None),
            ("\"x", None),
            ("-F", Some("-F")),
        ] {
            assert_eq!(join_words(s).as_deref(), want, "{s:?}");
        }
    }
}
