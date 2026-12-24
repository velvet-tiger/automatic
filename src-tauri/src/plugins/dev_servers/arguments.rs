//! Splits a typed argument line into arguments without a shell.

/// Split `line` at whitespace, keeping quoted text together.
///
/// Single quotes keep their text as written. Double quotes do too, except
/// that `\"` is a quote. Outside quotes, a backslash before whitespace or a
/// quote keeps that character. Any other backslash is an ordinary character,
/// so Windows paths need no escaping. Nothing is expanded.
///
/// Errors when a quote is never closed.
pub fn split_arguments(line: &str) -> Result<Vec<String>, String> {
    let mut arguments = Vec::new();
    // `Some` once an argument has begun, so `""` gives an empty argument.
    let mut current: Option<String> = None;
    let mut open_quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match open_quote {
            Some(quote) if c == quote => open_quote = None,
            Some(quote) => {
                let escaped = (c == '\\' && quote == '"').then(|| chars.next_if_eq(&'"')).flatten();
                current.get_or_insert_default().push(escaped.unwrap_or(c));
            }
            None if c.is_whitespace() => arguments.extend(current.take()),
            None if c == '"' || c == '\'' => {
                open_quote = Some(c);
                current.get_or_insert_default();
            }
            None => {
                let escaped = (c == '\\')
                    .then(|| chars.next_if(|next| next.is_whitespace() || matches!(next, '"' | '\'')))
                    .flatten();
                current.get_or_insert_default().push(escaped.unwrap_or(c));
            }
        }
    }
    if let Some(quote) = open_quote {
        return Err(format!("The arguments have an opening {quote} quote with no closing one: {line}"));
    }
    arguments.extend(current);
    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_any_run_of_whitespace() {
        assert_eq!(split_arguments("  run\t--bin   api ").unwrap(), ["run", "--bin", "api"]);
        assert!(split_arguments("   ").unwrap().is_empty());
    }

    #[test]
    fn quotes_keep_text_together_and_join_what_they_touch() {
        assert_eq!(split_arguments(r#"--app="my app" 'it is' """#).unwrap(), ["--app=my app", "it is", ""]);
        assert_eq!(split_arguments(r#""it's" 'say "hi"'"#).unwrap(), ["it's", r#"say "hi""#]);
    }

    #[test]
    fn backslashes_escape_only_quotes_and_spaces() {
        assert_eq!(split_arguments(r#"my\ app "a \"b\"" \'"#).unwrap(), ["my app", r#"a "b""#, "'"]);
        assert_eq!(split_arguments(r"C:\src\api 'C:\my src\'").unwrap(), [r"C:\src\api", r"C:\my src\"]);
    }

    #[test]
    fn shell_syntax_is_plain_text() {
        assert_eq!(split_arguments("a; $HOME && `b` *").unwrap(), ["a;", "$HOME", "&&", "`b`", "*"]);
    }

    #[test]
    fn an_unclosed_quote_is_an_error() {
        for line in ["run 'api", "run \"api", "'", r#""a\""#] {
            assert!(split_arguments(line).unwrap_err().contains("no closing one"), "{line}");
        }
    }
}
