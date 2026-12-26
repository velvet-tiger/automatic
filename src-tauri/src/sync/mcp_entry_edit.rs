//! Takes one MCP server's entry out of the text of an agent config file, or
//! puts another entry in its place.
//!
//! The file belongs to the user as much as to Automatic, so only the entry's
//! own text changes. Parsing the file and writing it again would reorder its
//! keys and drop its formatting. Every edit is parsed afterwards and compared
//! with the edit made on the parsed file, and refused when the two differ.
//!
//! Everything here is pure. No error holds text from the file, because the
//! file holds keys.

use std::ops::Range;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use super::plain_text_values::SERVER_MAPS;
use crate::agent::without_mcp_server;
use crate::core::mcp_literals::holds_value_in_agent_file;

const UNSAFE_EDIT: &str = "Automatic cannot edit this file without changing other parts of it";

/// The syntax of an agent config file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Syntax {
    Json,
    Toml,
}

impl Syntax {
    pub fn of(path: &Path) -> Self {
        if path.extension().is_some_and(|extension| extension == "toml") {
            Self::Toml
        } else {
            Self::Json
        }
    }
}

/// An agent config file as JSON values.
pub(super) struct Parsed {
    pub root: Value,
    /// False for JSON that holds comments or trailing commas.
    pub strict: bool,
}

/// `text` parsed, or `None` when it is not valid. JSON with comments and
/// trailing commas is read too, because some agents accept it.
pub(super) fn parse_config(text: &str, syntax: Syntax) -> Option<Parsed> {
    let strict = match syntax {
        Syntax::Toml => toml::from_str(text).ok(),
        Syntax::Json => serde_json::from_str(text).ok(),
    };
    match (strict, syntax) {
        (Some(root), _) => Some(Parsed { root, strict: true }),
        (None, Syntax::Json) => serde_json::from_str(&plain_json(text)).ok().map(|root| Parsed { root, strict: false }),
        (None, Syntax::Toml) => None,
    }
}

/// `text` without its comments and trailing commas.
fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Where in `out` a comma stands that nothing but space has followed.
    let mut comma = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(comment) = rest.strip_prefix("//") {
            rest = &comment[comment.find('\n').unwrap_or(comment.len())..];
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.find("*/").map_or("", |end| &comment[end + 2..]);
            continue;
        }
        let len = if c == '"' { value_end(rest, 0).unwrap_or(rest.len()) } else { c.len_utf8() };
        match (c, comma) {
            (']' | '}', Some(at)) => {
                out.remove(at);
                comma = None;
            }
            (',', _) => comma = Some(out.len()),
            _ if !c.is_whitespace() => comma = None,
            _ => {}
        }
        out.push_str(&rest[..len]);
        rest = &rest[len..];
    }
    out
}

/// One server's entry as an agent's own writer rendered it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Entry {
    Json(Value),
    /// The server's tables, headers included.
    Toml(String),
}

/// The entry `name` in `text`, a file an agent's writer has just made, or
/// `None` when the writer left the server out.
pub(super) fn rendered_entry(text: &str, syntax: Syntax, name: &str) -> Option<Entry> {
    match syntax {
        Syntax::Toml => without_mcp_server(text, name).map(|found| Entry::Toml(found.section)),
        Syntax::Json => {
            let root: Value = serde_json::from_str(text).ok()?;
            SERVER_MAPS.iter().find_map(|map| lookup(&root, map)?.get(name).cloned()).map(Entry::Json)
        }
    }
}

/// `text` with the entry `name` removed, or replaced by `replacement`. Where
/// the file lists the server more than once, every entry that holds a value
/// is changed.
pub(super) fn edit_entry(text: &str, syntax: Syntax, name: &str, replacement: Option<&Entry>) -> Result<String, String> {
    match (syntax, replacement) {
        (Syntax::Json, None) => edit_json(text, name, None),
        (Syntax::Json, Some(Entry::Json(value))) => edit_json(text, name, Some(value)),
        (Syntax::Toml, None) => edit_toml(text, name, None),
        (Syntax::Toml, Some(Entry::Toml(section))) => edit_toml(text, name, Some(section)),
        (Syntax::Json, Some(Entry::Toml(_))) | (Syntax::Toml, Some(Entry::Json(_))) => Err(UNSAFE_EDIT.to_string()),
    }
}

fn lookup<'a>(root: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().try_fold(root, |node, key| node.get(key))
}

// ── TOML ─────────────────────────────────────────────────────────────────────

fn edit_toml(text: &str, name: &str, section: Option<&str>) -> Result<String, String> {
    let parse = |text: &str| toml::from_str::<toml::Table>(text).ok();
    let mut expected = parse(text).ok_or("The file is not valid TOML")?;
    let found = without_mcp_server(text, name).ok_or(UNSAFE_EDIT)?;

    let mut edited = found.rest;
    let mut entry = None;
    if let Some(section) = section {
        entry = parse(section).and_then(|mut table| table.remove("mcp_servers")?.as_table_mut()?.remove(name));
        if entry.is_none() {
            return Err(UNSAFE_EDIT.to_string());
        }
        let ends_file = edited[found.at..].is_empty();
        let mut insert = format!("{}\n{}", section.trim_end(), if ends_file { "" } else { "\n" });
        if text.contains("\r\n") {
            insert = insert.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        edited.insert_str(found.at, &insert);
    }

    let mut after = parse(&edited).ok_or(UNSAFE_EDIT)?;
    let servers = expected.get_mut("mcp_servers").and_then(toml::Value::as_table_mut).ok_or(UNSAFE_EDIT)?;
    match entry {
        Some(entry) => servers.insert(name.to_string(), entry),
        None => servers.remove(name),
    };
    // Without its last server, the table has no header left to declare it.
    for table in [&mut expected, &mut after] {
        if table.get("mcp_servers").and_then(toml::Value::as_table).is_some_and(toml::Table::is_empty) {
            table.remove("mcp_servers");
        }
    }
    if after == expected {
        Ok(edited)
    } else {
        Err(UNSAFE_EDIT.to_string())
    }
}

// ── JSON ─────────────────────────────────────────────────────────────────────

fn edit_json(text: &str, name: &str, replacement: Option<&Value>) -> Result<String, String> {
    let Parsed { root: mut expected, strict } = parse_config(text, Syntax::Json).ok_or("The file is not valid JSON")?;
    if !strict {
        return Err("The file holds comments or trailing commas, so Automatic does not edit it. \
                    Remove the server's values from it yourself"
            .to_string());
    }
    let maps_with = |holds_value: bool| -> Vec<&[&str]> {
        SERVER_MAPS
            .into_iter()
            .filter(|map| {
                lookup(&expected, map)
                    .and_then(|servers| servers.get(name))
                    .is_some_and(|entry| !holds_value || holds_value_in_agent_file(entry))
            })
            .collect()
    };
    let mut maps = maps_with(true);
    if maps.is_empty() {
        maps = maps_with(false);
    }
    if maps.is_empty() {
        return Err("The server is not where Automatic looks for it in this file".to_string());
    }
    let mut edited = text.to_string();
    for map in maps {
        edited = edit_json_member(&edited, map, name, replacement).ok_or(UNSAFE_EDIT)?;
        let servers = map
            .iter()
            .try_fold(&mut expected, |node, key| node.get_mut(key))
            .and_then(Value::as_object_mut)
            .ok_or(UNSAFE_EDIT)?;
        match replacement {
            Some(value) => servers.insert(name.to_string(), value.clone()),
            None => servers.remove(name),
        };
    }
    match serde_json::from_str::<Value>(&edited) {
        Ok(after) if after == expected => Ok(edited),
        Ok(_) | Err(_) => Err(UNSAFE_EDIT.to_string()),
    }
}

/// One member of a JSON object, as positions in the text.
struct Member {
    key: String,
    /// From the opening quote of the key to the end of the value.
    span: Range<usize>,
    value: Range<usize>,
}

/// Change the member `name` of the object at `map`. `None` when a key on the
/// way is missing or there twice.
fn edit_json_member(text: &str, map: &[&str], name: &str, replacement: Option<&Value>) -> Option<String> {
    let mut object = skip_space(text, 0);
    for key in map {
        let (members, _) = members_of(text, object)?;
        object = members[only(&members, key)?].value.start;
    }
    let (members, close) = members_of(text, object)?;
    let index = only(&members, name)?;
    let member = &members[index];
    let (range, insert) = match replacement {
        Some(value) => (member.value.clone(), render_member_value(text, member, map.len() + 1, value)?),
        // With the text up to the next key, or from the end of the value before.
        None => match (members.get(index + 1), index.checked_sub(1)) {
            (Some(next), _) => (member.span.start..next.span.start, String::new()),
            (None, Some(before)) => (members[before].span.end..member.span.end, String::new()),
            (None, None) => (object + 1..close, String::new()),
        },
    };
    let mut edited = text.to_string();
    edited.replace_range(range, &insert);
    Some(edited)
}

/// The position of the one member called `key`.
fn only(members: &[Member], key: &str) -> Option<usize> {
    let mut matching = members.iter().enumerate().filter(|(_, member)| member.key == key);
    let (index, _) = matching.next()?;
    matching.next().is_none().then_some(index)
}

/// `value` as JSON that fits the indentation around `member`, which is
/// `depth` objects deep. On one line when the member shares its line.
fn render_member_value(text: &str, member: &Member, depth: usize, value: &Value) -> Option<String> {
    let line_start = text[..member.span.start].rfind('\n').map_or(0, |newline| newline + 1);
    let indent = &text[line_start..member.span.start];
    if indent.is_empty() || !indent.bytes().all(|b| b == b' ' || b == b'\t') {
        return serde_json::to_string(value).ok();
    }
    let step = if indent.len().is_multiple_of(depth) { &indent[..indent.len() / depth] } else { "  " };
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(step.as_bytes());
    value.serialize(&mut serde_json::Serializer::with_formatter(&mut out, formatter)).ok()?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // A line break inside a string is escaped, so every one here is layout.
    Some(String::from_utf8(out).ok()?.replace('\n', &format!("{newline}{indent}")))
}

/// The members of the object that opens at `open`, and the position of its
/// closing brace. `text` must be valid JSON. `None` when no object opens there.
fn members_of(text: &str, open: usize) -> Option<(Vec<Member>, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(open) != Some(&b'{') {
        return None;
    }
    let mut members = Vec::new();
    let mut at = skip_space(text, open + 1);
    while *bytes.get(at)? != b'}' {
        let key_end = value_end(text, at)?;
        let key = serde_json::from_str(&text[at..key_end]).ok()?;
        let colon = skip_space(text, key_end);
        let start = skip_space(text, colon + 1);
        let end = value_end(text, start)?;
        members.push(Member { key, span: at..end, value: start..end });
        at = skip_space(text, end);
        if *bytes.get(at)? == b',' {
            at = skip_space(text, at + 1);
        }
    }
    Some((members, at))
}

fn skip_space(text: &str, from: usize) -> usize {
    text.as_bytes()[from..].iter().position(|b| !b" \t\r\n".contains(b)).map_or(text.len(), |offset| from + offset)
}

/// Where the JSON value that starts at `start` ends.
fn value_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, byte) in text.as_bytes().get(start..)?.iter().enumerate() {
        let at = start + offset;
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => {
                    in_string = false;
                    if depth == 0 {
                        return Some(at + 1);
                    }
                }
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            // The end of a number, `true`, `false` or `null`.
            b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n' if depth == 0 => return Some(at),
            _ => {}
        }
    }
    (depth == 0 && !in_string).then_some(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn removed(text: &str, syntax: Syntax) -> Result<String, String> {
        edit_entry(text, syntax, "db", None)
    }

    #[test]
    fn removing_a_json_entry_leaves_every_other_byte() {
        let entry = r#""db": {"env": {"K": "SECRET } \" ,"}}"#;
        for (before, after) in [
            (format!("{{\n  \"z\": 1,\n  \"mcpServers\": {{\n    {entry},\n    \"b\":  {{}}\n  }},\n  \"a\": [1, 2]\n}}\n"),
             "{\n  \"z\": 1,\n  \"mcpServers\": {\n    \"b\":  {}\n  },\n  \"a\": [1, 2]\n}\n"),
            (format!("{{\"mcpServers\": {{\n\t\"b\": 1.50,\n\t{entry}\n}}, \"z\": null}}"),
             "{\"mcpServers\": {\n\t\"b\": 1.50\n}, \"z\": null}"),
            (format!("{{\"mcpServers\": {{ {entry} }}}}"), "{\"mcpServers\": {}}"),
        ] {
            assert_eq!(removed(&before, Syntax::Json).as_deref(), Ok(after));
        }
    }

    #[test]
    fn a_json_replacement_follows_the_files_indentation() {
        let before = "{\r\n\t\"mcp\": {\r\n\t\t\"servers\": {\r\n\t\t\t\"db\": {\"env\": {\"K\": \"SECRET\"}},\r\n\t\t\t\"b\": {}\r\n\t\t}\r\n\t}\r\n}";
        let stub = Entry::Json(json!({"args": ["mcp-run"], "command": "a"}));
        let after = edit_entry(before, Syntax::Json, "db", Some(&stub)).unwrap();
        assert_eq!(
            after,
            "{\r\n\t\"mcp\": {\r\n\t\t\"servers\": {\r\n\t\t\t\"db\": {\r\n\t\t\t\t\"args\": [\r\n\t\t\t\t\t\"mcp-run\"\r\n\t\t\t\t],\r\n\t\t\t\t\"command\": \"a\"\r\n\t\t\t},\r\n\t\t\t\"b\": {}\r\n\t\t}\r\n\t}\r\n}"
        );
    }

    #[test]
    fn a_server_listed_in_two_maps_leaves_both() {
        let before = r#"{"mcp":{"servers":{"db":{"env":{"K":"SECRET"}}}},"mcpServers":{"db":{"env":{"K":"SECRET"}}}}"#;
        assert_eq!(removed(before, Syntax::Json).as_deref(), Ok(r#"{"mcp":{"servers":{}},"mcpServers":{}}"#));
    }

    #[test]
    fn json_that_is_unclear_is_refused_without_quoting_it() {
        for text in [
            "{\n // SECRET\n \"mcpServers\": {\"db\": {\"env\": {\"K\": \"SECRET\"}}}}",
            r#"{"mcpServers": {"db": {"env": {"K": "SECRET"}}, "db": {"env": {"K": "SECRET"}}}}"#,
            r#"{"mcpServers": {"db": {"env": {"K": "SECRET"}}}, "mcpServers": {"db": {"env": {"K": "SECRET"}}}}"#,
            r#"{"mcpServers": {"db": {"env": {"K": "SECRET""#,
            r#"{"other": {"db": {"env": {"K": "SECRET"}}}}"#,
            "",
        ] {
            let error = removed(text, Syntax::Json).unwrap_err();
            assert!(!error.contains("SECRET"), "{error}");
        }
    }

    #[test]
    fn json_with_comments_and_trailing_commas_is_read_and_not_edited() {
        let text = "{ // one, }\n \"a\": [1, 2, /* , ] */ ], \"u\": \"http://x, }\",\n \"mcpServers\": {\"db\": {\"env\": {\"K\": \"SECRET\",},},}, }";
        let parsed = parse_config(text, Syntax::Json).expect("read");
        assert!(!parsed.strict);
        assert_eq!(parsed.root, json!({"a": [1, 2], "u": "http://x, }", "mcpServers": {"db": {"env": {"K": "SECRET"}}}}));
        let error = removed(text, Syntax::Json).unwrap_err();
        assert!(error.contains("comments") && !error.contains("SECRET"), "{error}");
        for broken in ["{ /* open", "{\"a\": \"", "{,}x", "//"] {
            assert!(parse_config(broken, Syntax::Json).is_none(), "{broken}");
        }
    }

    const TOML: &str = "# My settings\nmodel = \"o\"  # keep\n\n# Database\n[mcp_servers.db]\ncommand = \"npx\"\n\n[mcp_servers.db.env]\n\"K\" = \"SECRET\"\n\n# About b\n[mcp_servers.b]\ncommand = \"b\"\n\n[tui]\nx = 1";

    #[test]
    fn removing_a_toml_entry_keeps_comments_and_other_tables() {
        assert_eq!(
            removed(TOML, Syntax::Toml).as_deref(),
            Ok("# My settings\nmodel = \"o\"  # keep\n\n# Database\n# About b\n[mcp_servers.b]\ncommand = \"b\"\n\n[tui]\nx = 1")
        );
        let last = "a = 1\n[mcp_servers.db]\nenv = { K = \"SECRET\" }\n# end\n";
        assert_eq!(removed(last, Syntax::Toml).as_deref(), Ok("a = 1\n# end\n"));
    }

    #[test]
    fn a_toml_replacement_takes_the_entrys_place() {
        let stub = Entry::Toml("[mcp_servers.db]\ncommand = \"automatic\"\n".to_string());
        let after = edit_entry(TOML, Syntax::Toml, "db", Some(&stub)).unwrap();
        assert!(after.contains("# Database\n[mcp_servers.db]\ncommand = \"automatic\"\n\n# About b\n[mcp_servers.b]"), "{after}");
        assert!(!after.contains("SECRET"));
    }

    #[test]
    fn toml_that_is_unclear_is_refused_without_quoting_it() {
        for text in [
            "mcp_servers = { db = { env = { K = \"SECRET\" } } }\n",
            "[mcp_servers]\ndb.env.K = \"SECRET\"\n",
            // The text holds a line that looks like a header.
            "[mcp_servers.db]\nx = \"\"\"\n[other]\nSECRET\"\"\"\n",
            "[mcp_servers.db\nK = \"SECRET\"\n",
        ] {
            let error = removed(text, Syntax::Toml).unwrap_err();
            assert!(!error.contains("SECRET"), "{error}");
        }
    }
}
