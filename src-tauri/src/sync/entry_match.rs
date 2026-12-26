//! Tells whether an entry in an agent's config file is the library's server
//! of the same name, or another one the user made.
//!
//! Agents spell the same server differently, so only what says which server it
//! is counts: the command line, the URL, and the names of its values. The
//! values themselves do not. A key that was replaced in the library is the
//! usual reason an old file differs.
//!
//! Everything here is pure, and no answer holds text from the file.

use std::path::Path;

use serde_json::Value;

use crate::core::mcp_literals::remote_url;
use crate::core::mcp_value_fields::{misplaced_value_field, use_standard_value_fields};

/// The folders `${workspaceFolder}` can stand for in a file. A worktree's
/// file may be a copy of the project's, with the project's folder in it.
pub(super) struct Folders<'a>([&'a Path; 3]);

impl<'a> Folders<'a> {
    /// `dir` is where the agent's paths start, `folder` the checkout it is in
    /// and `project` the project's own folder.
    pub fn new(dir: &'a Path, folder: &'a Path, project: &'a Path) -> Self {
        Self([dir, folder, project])
    }
}

/// How `entry`, from an agent's config file, is another server than `stored`,
/// the library's config, or `None` when it is the same one.
pub(super) fn difference(entry: &Value, stored: &Value, folders: &Folders) -> Option<&'static str> {
    let mut entry = entry.clone();
    let mut stored = stored.clone();
    use_standard_value_fields(&mut entry);
    use_standard_value_fields(&mut stored);
    if misplaced_value_field(&entry).is_some() {
        return Some("it has values in a form Automatic does not know");
    }
    // Some writers render a server they cannot place this way. It starts
    // nothing, so it is nobody's own server.
    let is_empty = url(&entry).is_none() && command_line(&entry).is_empty();
    if is_empty && names(&entry, "env").is_empty() && names(&entry, "headers").is_empty() {
        return None;
    }

    let home = crate::agent::home_dir();
    let spellings: Vec<Value> = std::iter::once(None)
        .chain(folders.0.into_iter().map(Some))
        .map(|folder| {
            let mut spelled = stored.clone();
            crate::agent::expand_workspace_variables(&mut spelled, folder, folder.and(home.as_deref()));
            spelled
        })
        .collect();
    if spellings.iter().all(|stored| url(stored) != url(&entry)) {
        return Some("its URL is different");
    }
    if spellings.iter().all(|stored| command_line(stored) != command_line(&entry)) {
        return Some("its command or arguments are different");
    }
    let has_unknown_name = |field: &str| {
        names(&entry, field).iter().any(|name| {
            !names(&stored, field).iter().any(|known| known == name || (field == "headers" && known.eq_ignore_ascii_case(name)))
        })
    };
    if has_unknown_name("env") {
        return Some("it has an environment variable the library's does not have");
    }
    if has_unknown_name("headers") {
        return Some("it has a header the library's does not have");
    }
    None
}

fn url(config: &Value) -> Option<&str> {
    remote_url(config).map(str::trim)
}

/// The command and its arguments in one string. Agents keep them apart, in
/// one list, or in one string.
fn command_line(config: &Value) -> String {
    ["command", "args"]
        .into_iter()
        .filter_map(|field| config.get(field))
        .flat_map(|value| match value {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        })
        .filter_map(|word| word.as_str().map(str::to_string).or_else(|| (!word.is_null()).then(|| word.to_string())))
        .collect::<Vec<_>>()
        .join(" ")
}

fn names<'a>(config: &'a Value, field: &str) -> Vec<&'a str> {
    config.get(field).and_then(Value::as_object).into_iter().flatten().map(|(name, _)| name.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn compare(entry: Value, stored: Value) -> Option<&'static str> {
        let folder = Path::new("/work/app");
        difference(&entry, &stored, &Folders::new(folder, folder, folder))
    }

    #[test]
    fn the_same_server_in_another_spelling_or_with_another_key_is_the_same() {
        let stored = json!({"command": "npx", "args": ["-y", "db", "${workspaceFolder}"], "env": {"K": "new", "R": ""}});
        for entry in [
            json!({"command": "npx", "args": ["-y", "db", "/work/app"], "env": {"K": "old"}}),
            json!({"type": "local", "command": ["npx", "-y", "db", "${workspaceFolder}"], "environment": {"K": "old"}}),
            json!({"command": "npx -y db /work/app"}),
        ] {
            assert_eq!(compare(entry.clone(), stored.clone()), None, "{entry}");
        }
        let remote = json!({"type": "http", "url": "https://x/mcp", "headers": {"X-Key": "new"}});
        assert_eq!(compare(json!({"serverUrl": "https://x/mcp", "http_headers": {"x-key": "old"}}), remote), None);
    }

    #[test]
    fn another_server_under_the_same_name_is_told_apart_without_its_text() {
        let stored = json!({"command": "npx", "args": ["db"], "env": {"K": "v"}});
        for (entry, word) in [
            (json!({"command": "uvx", "args": ["db"], "env": {"K": "SECRET"}}), "command"),
            (json!({"command": "npx", "args": ["db", "--key=SECRET"]}), "arguments"),
            (json!({"command": "npx", "args": ["db"], "env": {"MINE": "SECRET"}}), "environment variable"),
            (json!({"url": "https://SECRET@x/mcp"}), "URL"),
            (json!({"command": "npx", "args": ["db"], "headers": {"MINE": "SECRET"}}), "header"),
        ] {
            let found = compare(entry.clone(), stored.clone()).unwrap_or_else(|| panic!("{entry} is the same"));
            assert!(found.contains(word) && !found.contains("SECRET") && !found.contains("MINE"), "{found}");
        }
    }
}
