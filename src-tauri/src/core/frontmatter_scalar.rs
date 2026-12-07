//! Reads one YAML frontmatter value the way the desktop editors write it.
//!
//! The skill and command editors always write descriptions as double-quoted
//! scalars, with `\n`, `\"` and `\\` escapes. Every Rust frontmatter reader
//! that returns a value goes through [`unquote_yaml_scalar`], so they read the
//! same text the frontend parser (`src/lib/frontmatter.ts`) reads.

/// Read a frontmatter value written on the same line as its key.
///
/// - `"..."` drops the quotes and unescapes `\n`, `\r`, `\t`, `\\` and `\"`
///   in one left-to-right pass. Other escapes stay as written.
/// - `'...'` drops the quotes and turns `''` into `'`.
/// - Anything else is returned trimmed, unchanged.
///
/// Only a matching pair of quotes counts, so `"unclosed` keeps its quote.
pub(crate) fn unquote_yaml_scalar(raw: &str) -> String {
    let value = raw.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        return unescape_double_quoted(&value[1..value.len() - 1]);
    }
    if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        return value[1..value.len() - 1].replace("''", "'");
    }
    value.to_string()
}

fn unescape_double_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::unquote_yaml_scalar;

    #[test]
    fn plain_values_are_trimmed_and_unchanged() {
        assert_eq!(unquote_yaml_scalar("  Review the diff  "), "Review the diff");
        assert_eq!(unquote_yaml_scalar(r"C:\path\n"), r"C:\path\n");
        assert_eq!(unquote_yaml_scalar(""), "");
    }

    #[test]
    fn double_quoted_values_are_unescaped() {
        assert_eq!(unquote_yaml_scalar(r#""two: lines\nhere""#), "two: lines\nhere");
        assert_eq!(unquote_yaml_scalar(r#""one\r\ntwo\tx""#), "one\r\ntwo\tx");
        assert_eq!(unquote_yaml_scalar(r#""He said \"hi\"""#), "He said \"hi\"");
        assert_eq!(unquote_yaml_scalar(r#""C:\\path \\n literal""#), r"C:\path \n literal");
        assert_eq!(unquote_yaml_scalar(r#""  padded  ""#), "  padded  ");
    }

    #[test]
    fn unescaping_is_one_left_to_right_pass() {
        // `\\n` is an escaped backslash then `n`, never a newline.
        assert_eq!(unquote_yaml_scalar(r#""a\\nb""#), r"a\nb");
        // Unknown escapes and a trailing backslash stay as written.
        assert_eq!(unquote_yaml_scalar(r#""\x41 \""#), r"\x41 \");
    }

    #[test]
    fn single_quoted_values_fold_doubled_quotes() {
        assert_eq!(unquote_yaml_scalar("'it''s'"), "it's");
        assert_eq!(unquote_yaml_scalar(r"'C:\path\n'"), r"C:\path\n");
    }

    #[test]
    fn unmatched_quotes_are_kept() {
        assert_eq!(unquote_yaml_scalar("\"unclosed"), "\"unclosed");
        assert_eq!(unquote_yaml_scalar("it's done'"), "it's done'");
        assert_eq!(unquote_yaml_scalar("\""), "\"");
    }
}
