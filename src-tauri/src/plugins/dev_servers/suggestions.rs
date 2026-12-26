//! Lists what each runner can start in a folder, for the New Server form.
//!
//! Repository files are untrusted, so this only reads them. It never runs a
//! tool to ask for its targets, it bounds how much it reads, and it drops
//! any name that a shell or a program could read as something else.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use yaml_rust2::parser::Parser;
use yaml_rust2::Event;

use super::detect::{first_file, DENO_FILES, JUST_FILES, MAKE_FILES, TASK_FILES};
use super::types::{PackageManager, ScriptSuggestion};
use crate::sync::{project_write_refusal, read_project_text};

/// The largest project file read for suggestions.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The most suggestions returned. The form draws a button for each.
const MAX_SUGGESTIONS: usize = 200;

/// The longest name offered, in characters.
const MAX_NAME_CHARS: usize = 100;

/// The most of a command shown, in characters. A longer one ends in `…`.
const MAX_COMMAND_CHARS: usize = 500;

/// Names mapped to what each one runs, where the file says so.
type Found = BTreeMap<String, Option<String>>;

/// What `package_manager` can run in `dir`, sorted by name, up to
/// `MAX_SUGGESTIONS`. Empty for a custom command. Errors when the runner's file is missing, too large or
/// malformed.
pub fn list_suggestions(dir: &Path, package_manager: PackageManager) -> Result<Vec<ScriptSuggestion>, String> {
    suggestions(dir, package_manager, Links::Follow)
}

/// [`list_suggestions`], refusing a file that a link takes outside `dir`. For
/// a list that agents read: a link must not show them another folder's text.
pub fn list_suggestions_inside(dir: &Path, package_manager: PackageManager) -> Result<Vec<ScriptSuggestion>, String> {
    suggestions(dir, package_manager, Links::StayInside)
}

/// What to do with a project file that is a link.
#[derive(Clone, Copy)]
enum Links {
    Follow,
    /// Refuse one that leads outside the folder, or into its `.git`.
    StayInside,
}

fn suggestions(dir: &Path, package_manager: PackageManager, links: Links) -> Result<Vec<ScriptSuggestion>, String> {
    let read_project_file = |dir: &Path, names: &[&str]| read_project_file(dir, names, links);
    let found = match package_manager {
        PackageManager::Npm | PackageManager::Pnpm | PackageManager::Yarn | PackageManager::Bun => {
            package_scripts(&read_project_file(dir, &["package.json"])?)?
        }
        PackageManager::Deno => deno_tasks(&read_project_file(dir, DENO_FILES)?)?,
        PackageManager::Make => make_targets(&read_project_file(dir, MAKE_FILES)?.text),
        PackageManager::Just => just_recipes(&read_project_file(dir, JUST_FILES)?.text),
        PackageManager::Task => taskfile_tasks(&read_project_file(dir, TASK_FILES)?)?,
        PackageManager::Composer => composer_scripts(&read_project_file(dir, &["composer.json"])?)?,
        PackageManager::Cargo => cargo_runs(&read_project_file(dir, &["Cargo.toml"])?)?,
        PackageManager::Uv => python_scripts(&read_project_file(dir, &["pyproject.toml"])?, &[&["project", "scripts"]])?,
        PackageManager::Poetry => python_scripts(
            &read_project_file(dir, &["pyproject.toml"])?,
            &[&["project", "scripts"], &["tool", "poetry", "scripts"]],
        )?,
        PackageManager::Command => return Ok(Vec::new()),
    };
    Ok(found
        .into_iter()
        .filter(|(name, _)| name.chars().count() <= MAX_NAME_CHARS)
        .take(MAX_SUGGESTIONS)
        .map(|(name, command)| ScriptSuggestion {
            command: shortened(&command.unwrap_or_else(|| package_manager.command_line(&name)), MAX_COMMAND_CHARS),
            name,
        })
        .collect())
}

/// `text`, cut to `max` characters. A cut text ends in `…`, so it does not
/// pass for the whole.
pub(crate) fn shortened(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max - 1).chain(['…']).collect()
}

/// Whether a name from a repository file is safe to offer. Windows runs the
/// result through `cmd`, a leading `-` would be read as an option, and
/// whitespace or quotes would split an argument line.
fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '\'' | '"' | '&' | '|' | '<' | '>' | '^' | '%' | ';' | '`' | '$')
        })
}

/// Whether a name can go in the argument line of cargo, uv or poetry.
/// Stricter than `is_safe_name`, because `uv run` also takes a URL or a path
/// and would download or run it.
fn is_entry_point_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A project file and its text.
struct ProjectFile {
    path: PathBuf,
    text: String,
    links: Links,
}

impl ProjectFile {
    fn invalid(&self, reason: impl std::fmt::Display) -> String {
        format!("Invalid {}: {}", self.path.display(), reason)
    }

    /// The file as TOML. A TOML error prints the line it failed on, which can
    /// hold anything, so only its reason and line number are passed on.
    fn toml(&self) -> Result<toml::Table, String> {
        toml::from_str(&self.text).map_err(|e: toml::de::Error| {
            let before = e.span().and_then(|span| self.text.get(..span.start));
            match before {
                Some(before) => self.invalid(format!("{} at line {}", e.message(), before.matches('\n').count() + 1)),
                None => self.invalid(e.message()),
            }
        })
    }
}

/// Read the first of `names` found in `dir`, up to `MAX_FILE_BYTES`.
fn read_project_file(dir: &Path, names: &[&str], links: Links) -> Result<ProjectFile, String> {
    let missing = || format!("No {} in '{}'", names.join(" or "), dir.display());
    let path = first_file(dir, names).ok_or_else(missing)?;
    let text = match links {
        Links::Follow => read_linked_text(&path)?,
        Links::StayInside => read_project_text(dir, &path)?.ok_or_else(missing)?,
    };
    let text = text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text);
    Ok(ProjectFile { path, text, links })
}

/// The text at `path`, wherever a link takes it.
fn read_linked_text(path: &Path) -> Result<String, String> {
    let unreadable = |e: &dyn std::fmt::Display| format!("Could not read {}: {}", path.display(), e);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| unreadable(&e))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(unreadable(&format!("it is larger than {MAX_FILE_BYTES} bytes")));
    }
    String::from_utf8(bytes).map_err(|e| unreadable(&e))
}

// ── JSON files ───────────────────────────────────────────────────────────────

/// The object under `key`, with each value turned into its command by
/// `command`. An entry whose value gives none is left out.
fn json_entries(
    file: &ProjectFile,
    json: serde_json::Result<Value>,
    key: &str,
    command: impl Fn(&Value) -> Option<String>,
) -> Result<Found, String> {
    let json = json.map_err(|e| file.invalid(e))?;
    let root = json.as_object().ok_or_else(|| file.invalid("it is not a JSON object"))?;
    let entries = match root.get(key) {
        None | Some(Value::Null) => return Ok(Found::new()),
        Some(entries) => entries.as_object().ok_or_else(|| file.invalid(format!("'{key}' is not an object")))?,
    };
    Ok(entries
        .iter()
        .filter(|(name, _)| is_safe_name(name))
        .filter_map(|(name, value)| Some((name.clone(), Some(command(value)?))))
        .collect())
}

fn package_scripts(file: &ProjectFile) -> Result<Found, String> {
    json_entries(file, serde_json::from_str(&file.text), "scripts", |script| script.as_str().map(str::to_string))
}

/// Deno reads comments and trailing commas in both `deno.json` and
/// `deno.jsonc`. A task is a command, or an object that may only group
/// dependencies and have no command. Its description is then shown, marked as
/// one so it does not read as the command.
fn deno_tasks(file: &ProjectFile) -> Result<Found, String> {
    json_entries(file, crate::core::commented_json::parse(&file.text), "tasks", |task| match task {
        Value::String(command) => Some(command.clone()),
        Value::Object(task) => {
            let text = |key: &str| task.get(key).and_then(Value::as_str);
            let description = || text("description").map(|description| format!("Description: {description}"));
            Some(text("command").map(str::to_string).or_else(description).unwrap_or_default())
        }
        _ => None,
    })
}

/// Composer runs these itself at set moments. They are not scripts a user
/// would start.
const COMPOSER_EVENTS: &[&str] = &[
    "pre-install-cmd",
    "post-install-cmd",
    "pre-update-cmd",
    "post-update-cmd",
    "pre-status-cmd",
    "post-status-cmd",
    "pre-archive-cmd",
    "post-archive-cmd",
    "pre-autoload-dump",
    "post-autoload-dump",
    "post-root-package-install",
    "post-create-project-cmd",
    "pre-dependencies-solving",
    "post-dependencies-solving",
    "pre-operations-exec",
    "pre-package-install",
    "post-package-install",
    "pre-package-update",
    "post-package-update",
    "pre-package-uninstall",
    "post-package-uninstall",
    "pre-file-download",
    "post-file-download",
    "pre-command-run",
    "pre-pool-create",
];

fn composer_scripts(file: &ProjectFile) -> Result<Found, String> {
    let mut found = json_entries(file, serde_json::from_str(&file.text), "scripts", |script| match script {
        Value::String(command) => Some(command.clone()),
        Value::Array(steps) => Some(steps.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" && ")),
        _ => None,
    })?;
    found.retain(|name, _| !COMPOSER_EVENTS.contains(&name.as_str()));
    Ok(found)
}

// ── TOML files ───────────────────────────────────────────────────────────────

/// How to run each binary of a package: `run` when that is enough for cargo
/// to pick one, and `run --bin <name>` for each when there are several.
/// Empty when the manifest has no package or the package has no binary,
/// because `cargo run` would fail.
fn cargo_runs(file: &ProjectFile) -> Result<Found, String> {
    let manifest = file.toml()?;
    let bins = cargo_binaries(file, &manifest)?;
    let has_default = manifest.get("package").and_then(|package| package.get("default-run")).is_some();
    let mut found = Found::new();
    if bins.len() == 1 || (bins.len() > 1 && has_default) {
        found.insert("run".to_string(), None);
    }
    if bins.len() > 1 {
        found.extend(bins.iter().filter(|name| is_entry_point_name(name)).map(|name| (format!("run --bin {name}"), None)));
    }
    Ok(found)
}

/// The binaries cargo would build for the package: each `[[bin]]`, plus the
/// ones it finds by file name in `src/`. As in cargo, a found file is left
/// out when a `[[bin]]` has its name or its path.
fn cargo_binaries(file: &ProjectFile, manifest: &toml::Table) -> Result<BTreeSet<String>, String> {
    let Some(package) = manifest.get("package") else { return Ok(BTreeSet::new()) };
    let listed = match manifest.get("bin") {
        None => &[][..],
        Some(bins) => bins.as_array().ok_or_else(|| file.invalid("'bin' is not a list of tables"))?,
    };
    let text = |value: &toml::Value, key: &str| value.get(key).and_then(toml::Value::as_str).map(str::to_string);
    let mut bins: BTreeSet<String> = listed.iter().filter_map(|bin| text(bin, "name")).collect();
    // Compared from the package folder, as cargo does, so `./src/main.rs`
    // and `src/main.rs` are the same file.
    let root = file.path.parent().unwrap_or(Path::new(""));
    let paths: Vec<PathBuf> = listed.iter().filter_map(|bin| text(bin, "path")).map(|path| root.join(path)).collect();

    // In the 2015 edition, the default, listing any binary turns the search off.
    let is_2015 = package.get("edition").is_none_or(|edition| edition.as_str() == Some("2015"));
    let searches = package
        .get("autobins")
        .and_then(toml::Value::as_bool)
        .unwrap_or(!(is_2015 && !listed.is_empty()));
    if searches {
        let found = found_binaries(root, text(package, "name"), file.links);
        bins.extend(found.into_iter().filter(|(_, path)| !paths.contains(&root.join(path))).map(|(name, _)| name));
    }
    Ok(bins)
}

/// The binaries in cargo's standard places, each with its path from `root`:
/// `src/main.rs`, `src/bin/<name>.rs` and `src/bin/<name>/main.rs`. With
/// [`Links::StayInside`], a `src/bin` that leads out of `root` is not listed.
fn found_binaries(root: &Path, package_name: Option<String>, links: Links) -> Vec<(String, PathBuf)> {
    let main = PathBuf::from("src/main.rs");
    let mut found: Vec<_> =
        package_name.filter(|_| root.join(&main).is_file()).map(|name| (name, main)).into_iter().collect();
    let bin_dir = root.join("src/bin");
    if matches!(links, Links::StayInside) && project_write_refusal(root, &bin_dir).is_some() {
        return found;
    }
    // Most packages have no `src/bin`, so a folder that cannot be listed holds none.
    let entries = std::fs::read_dir(bin_dir).into_iter().flatten().flatten();
    found.extend(entries.take(MAX_SUGGESTIONS).filter_map(|entry| {
        let file_name = entry.file_name().into_string().ok().filter(|name| !name.starts_with('.'))?;
        let path = Path::new("src/bin").join(&file_name);
        if let Some(name) = file_name.strip_suffix(".rs").filter(|_| root.join(&path).is_file()) {
            return Some((name.to_string(), path));
        }
        let main = path.join("main.rs");
        root.join(&main).is_file().then_some((file_name, main))
    }));
    found
}

/// The script names in each of `tables`, given as key paths in
/// `pyproject.toml`.
fn python_scripts(file: &ProjectFile, tables: &[&[&str]]) -> Result<Found, String> {
    let manifest = file.toml()?;
    let mut found = Found::new();
    for path in tables {
        let mut table = Some(&manifest);
        for key in *path {
            table = match table.and_then(|table| table.get(*key)) {
                None => None,
                Some(value) => {
                    Some(value.as_table().ok_or_else(|| file.invalid(format!("'{}' is not a table", path.join("."))))?)
                }
            };
        }
        found.extend(
            table
                .into_iter()
                .flatten()
                .filter(|(name, _)| is_entry_point_name(name))
                .map(|(name, entry)| (name.clone(), entry.as_str().map(str::to_string))),
        );
    }
    Ok(found)
}

// ── Taskfile ─────────────────────────────────────────────────────────────────

/// An open collection on the way down to the current YAML node.
enum YamlLevel {
    List,
    /// Holds the key whose value comes next. The inner `None` is a key that
    /// is not plain text.
    Map(Option<Option<String>>),
}

/// The keys under `tasks`, except tasks marked `internal: true`.
///
/// Reads parser events and builds no tree. A tree would copy each YAML alias
/// in full, and a small file can nest aliases until that fills memory.
fn taskfile_tasks(file: &ProjectFile) -> Result<Found, String> {
    let mut tasks: BTreeMap<String, bool> = BTreeMap::new();
    let mut levels: Vec<YamlLevel> = Vec::new();
    let mut parser = Parser::new_from_str(&file.text);
    loop {
        let (event, _) = parser.next_token().map_err(|e| file.invalid(e))?;
        match event {
            Event::DocumentEnd | Event::StreamEnd => break,
            Event::Nothing | Event::StreamStart | Event::DocumentStart => continue,
            Event::SequenceEnd | Event::MappingEnd => {
                levels.pop();
                end_yaml_node(&mut levels, None);
                continue;
            }
            _ => {}
        }
        let text = match &event {
            Event::Scalar(text, ..) => Some(text.as_str()),
            _ => None,
        };
        // `None` when the node is a key, sits inside a list, or is deeper
        // than anything read here. The depth check keeps a deeply nested
        // file from costing its depth again for every node.
        let path: Option<Vec<&str>> = if levels.len() > 3 {
            None
        } else {
            levels
                .iter()
                .map(|level| match level {
                    YamlLevel::Map(Some(Some(key))) => Some(key.as_str()),
                    _ => None,
                })
                .collect()
        };
        let is_map = matches!(event, Event::MappingStart(..));
        // An empty value, `~` and an alias hold no tasks to read.
        let is_empty = matches!(text, Some("" | "~" | "null")) || matches!(event, Event::Alias(_));
        match path.as_deref() {
            Some([]) if !is_map && !is_empty => return Err(file.invalid("it is not a mapping")),
            Some(["tasks"]) if !is_map && !is_empty => return Err(file.invalid("'tasks' is not a mapping")),
            Some(["tasks", name]) => {
                tasks.entry(name.to_string()).or_default();
            }
            Some(["tasks", name, "internal"]) => {
                let internal = text.is_some_and(|text| text.eq_ignore_ascii_case("true"));
                tasks.insert(name.to_string(), internal);
            }
            _ => {}
        }
        match event {
            Event::SequenceStart(..) => levels.push(YamlLevel::List),
            Event::MappingStart(..) => levels.push(YamlLevel::Map(None)),
            Event::Scalar(text, ..) => end_yaml_node(&mut levels, Some(text)),
            _ => end_yaml_node(&mut levels, None),
        }
    }
    Ok(tasks
        .into_iter()
        // A `*` is a wildcard that the caller of the task must fill in, and
        // `task A=b` sets a variable and runs the default task.
        .filter(|(name, internal)| !internal && is_safe_name(name) && !name.contains(['*', '=']))
        .map(|(name, _)| (name, None))
        .collect())
}

/// Note in the enclosing map that a node has ended: a key now waits for its
/// value, or a value is done and the next key follows.
fn end_yaml_node(levels: &mut [YamlLevel], text: Option<String>) {
    if let Some(YamlLevel::Map(key)) = levels.last_mut() {
        *key = match key {
            None => Some(text),
            Some(_) => None,
        };
    }
}

// ── Makefile ─────────────────────────────────────────────────────────────────

/// Words that open a makefile line which is not a rule, even with a `:` in it.
const MAKE_DIRECTIVES: &[&str] = &[
    "include", "-include", "sinclude", "ifeq", "ifneq", "ifdef", "ifndef", "else", "vpath", "export", "unexport",
    "override", "private", "undefine", "load", "-load",
];

/// The explicit targets of a makefile. Leaves out assignments, pattern rules,
/// special targets such as `.PHONY`, file paths and computed names.
fn make_targets(text: &str) -> Found {
    let mut found = Found::new();
    let mut define_depth = 0usize;
    let mut lines = text.lines();
    while let Some(first) = lines.next() {
        let mut line = first.to_string();
        while line.ends_with('\\') {
            line.pop();
            let Some(next) = lines.next() else { break };
            line.push(' ');
            line.push_str(next);
        }
        // `override define` and `export define` open a block too.
        match line.split_whitespace().find(|word| !matches!(*word, "override" | "export")) {
            Some("define") => define_depth += 1,
            Some("endef") => define_depth = define_depth.saturating_sub(1),
            // A tab starts a recipe line.
            _ if define_depth == 0 && !line.starts_with('\t') => {
                found.extend(rule_targets(&line).into_iter().filter(|name| is_make_goal(name)).map(|name| (name, None)));
            }
            _ => {}
        }
    }
    found
}

fn is_make_goal(name: &str) -> bool {
    is_safe_name(name) && !name.starts_with('.') && !name.contains(['/', '\\', '*', '?', '[', '(', '{', '='])
}

/// The words before the `:` of a makefile rule. Empty for any other line.
/// Text inside `$(...)` or `${...}` is not split.
fn rule_targets(line: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut depth = 0usize;
    let mut rest = None;
    for (at, c) in line.char_indices() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            '#' | '=' if depth == 0 => return Vec::new(),
            ':' if depth == 0 => {
                rest = Some(&line[at + 1..]);
                break;
            }
            _ if depth == 0 && c.is_whitespace() => {
                words.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(word) = words.last_mut() {
            word.push(c);
        }
    }
    words.retain(|word| !word.is_empty());
    // `x := y`, or a variable set for one target: `dev: PORT = 3000`.
    // An `=` inside `$(...)` belongs to a function or a substitution.
    let is_assignment = |rest: &str| {
        let mut depth = 0usize;
        rest.chars()
            .map(|c| {
                match c {
                    '(' | '{' => depth += 1,
                    ')' | '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                (c, depth)
            })
            .filter(|(_, depth)| *depth == 0)
            .map(|(c, _)| c)
            .take_while(|c| !matches!(c, ';' | '#'))
            .any(|c| c == '=')
    };
    let is_directive = words.len() > 1 && MAKE_DIRECTIVES.contains(&words[0].as_str());
    match rest {
        Some(rest) if !is_assignment(rest) && !is_directive => words,
        _ => Vec::new(),
    }
}

// ── Justfile ─────────────────────────────────────────────────────────────────

const JUST_QUOTES: &[&str] = &["'''", "\"\"\"", "```", "'", "\"", "`"];

/// The public recipes of a justfile. Leaves out names that start with `_`,
/// recipes marked `[private]`, assignments, aliases and settings.
fn just_recipes(text: &str) -> Found {
    let mut found = Found::new();
    let mut is_private = false;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        // Indented lines are recipe bodies.
        if line.trim().is_empty() || line.starts_with([' ', '\t', '#']) {
            continue;
        }
        let (code, open_quote) = unquoted_just_code(line);
        if line.starts_with('[') {
            is_private |= has_private_attribute(line, &code);
        } else {
            let colon = code.iter().find(|(_, c)| *c == ':');
            if let Some(name) = colon.and_then(|(at, _)| just_recipe_name(line, *at)) {
                if !is_private && !name.starts_with('_') {
                    found.insert(name.to_string(), None);
                }
            }
            is_private = false;
        }
        // The rest of a string that runs over several lines is not code.
        if let Some(quote) = open_quote {
            lines.find(|line| line.contains(quote));
        }
    }
    found
}

/// Whether a line such as `[doc('text'), private]` holds `private`. `code`
/// is the line's text outside quotes.
fn has_private_attribute(line: &str, code: &[(usize, char)]) -> bool {
    let mut start = 1;
    for (at, c) in code.iter().skip(1) {
        if matches!(c, ',' | ']') {
            if line[start..*at].trim() == "private" {
                return true;
            }
            start = at + 1;
        }
        if *c == ']' {
            break;
        }
    }
    false
}

/// The recipe that a line with its first `:` at `colon` starts, if any.
fn just_recipe_name(line: &str, colon: usize) -> Option<&str> {
    if line[colon + 1..].starts_with('=') {
        return None;
    }
    let name = line[..colon].split_whitespace().next()?;
    let name = name.strip_prefix('@').unwrap_or(name);
    let is_name = is_safe_name(name) && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    is_name.then_some(name)
}

/// The characters of a line outside quotes, each with its position, and the
/// quote still open at the end of the line. A comment ends the line.
fn unquoted_just_code(line: &str) -> (Vec<(usize, char)>, Option<&'static str>) {
    let mut code = Vec::new();
    let mut open: Option<&'static str> = None;
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        let mut step = c.len_utf8();
        match open {
            Some(quote) if rest.starts_with(quote) => {
                open = None;
                step = quote.len();
            }
            // Only double quotes have escapes.
            Some(quote) if c == '\\' && quote.starts_with('"') => {
                step += rest[1..].chars().next().map_or(0, char::len_utf8);
            }
            Some(_) => {}
            None if c == '#' => break,
            None => {
                if let Some(quote) = JUST_QUOTES.iter().find(|quote| rest.starts_with(**quote)) {
                    open = Some(quote);
                    step = quote.len();
                } else {
                    code.push((at, c));
                }
            }
        }
        at += step;
    }
    (code, open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn list(pm: PackageManager, file: &str, content: &str) -> Result<Vec<ScriptSuggestion>, String> {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join(file), content).unwrap();
        list_suggestions(tmp.path(), pm)
    }

    fn names(pm: PackageManager, file: &str, content: &str) -> Vec<String> {
        list(pm, file, content).unwrap().into_iter().map(|s| s.name).collect()
    }

    const NODE_RUNNERS: [PackageManager; 4] =
        [PackageManager::Npm, PackageManager::Pnpm, PackageManager::Yarn, PackageManager::Bun];

    #[test]
    fn lists_package_scripts_by_name() {
        for pm in NODE_RUNNERS {
            let scripts =
                list(pm, "package.json", r#"{"scripts": {"dev": "vite", "build": "vite build", "bad": 3}}"#).unwrap();
            assert_eq!(scripts.len(), 2);
            assert_eq!((scripts[0].name.as_str(), scripts[0].command.as_str()), ("build", "vite build"));
            assert_eq!((scripts[1].name.as_str(), scripts[1].command.as_str()), ("dev", "vite"));
        }
    }

    #[test]
    fn a_file_without_entries_gives_an_empty_list() {
        assert!(names(PackageManager::Npm, "package.json", "{}").is_empty());
        assert!(names(PackageManager::Deno, "deno.json", "{}").is_empty());
        assert!(names(PackageManager::Composer, "composer.json", "{}").is_empty());
        assert!(names(PackageManager::Uv, "pyproject.toml", "").is_empty());
        assert!(names(PackageManager::Task, "Taskfile.yml", "").is_empty());
        assert!(names(PackageManager::Task, "Taskfile.yml", "version: '3'\ntasks:\n").is_empty());
        assert!(names(PackageManager::Make, "Makefile", "").is_empty());
        assert!(names(PackageManager::Just, "justfile", "").is_empty());
    }

    #[test]
    fn a_missing_file_is_an_error_except_for_a_custom_command() {
        let tmp = TempDir::new().unwrap();
        for pm in [
            PackageManager::Npm,
            PackageManager::Deno,
            PackageManager::Make,
            PackageManager::Just,
            PackageManager::Task,
            PackageManager::Composer,
            PackageManager::Cargo,
            PackageManager::Uv,
            PackageManager::Poetry,
        ] {
            assert!(list_suggestions(tmp.path(), pm).unwrap_err().starts_with("No "), "{pm:?}");
        }
        std::fs::write(tmp.path().join("package.json"), r#"{"scripts": {"dev": "vite"}}"#).unwrap();
        assert!(list_suggestions(tmp.path(), PackageManager::Command).unwrap().is_empty());
    }

    #[test]
    fn a_malformed_file_is_an_error() {
        for (pm, file, content) in [
            (PackageManager::Npm, "package.json", "{"),
            (PackageManager::Npm, "package.json", "[]"),
            (PackageManager::Npm, "package.json", r#"{"scripts": []}"#),
            (PackageManager::Deno, "deno.jsonc", "{ /* open"),
            (PackageManager::Composer, "composer.json", "{,}"),
            (PackageManager::Task, "Taskfile.yml", "tasks: {dev: [}"),
            (PackageManager::Task, "Taskfile.yml", "- dev"),
            (PackageManager::Task, "Taskfile.yml", "tasks: [dev]"),
            (PackageManager::Cargo, "Cargo.toml", "[package"),
            (PackageManager::Cargo, "Cargo.toml", "bin = 1\n[package]\nname = 'a'"),
            (PackageManager::Uv, "pyproject.toml", "project = 1"),
            (PackageManager::Poetry, "pyproject.toml", "[tool.poetry]\nscripts = []"),
        ] {
            let err = list(pm, file, content).unwrap_err();
            assert!(err.starts_with("Invalid ") && err.contains(file), "{content}: {err}");
        }
    }

    /// The line may come from a linked file, or be written to be read by an agent.
    #[test]
    fn a_toml_error_names_the_line_but_does_not_quote_it() {
        for (pm, file) in [(PackageManager::Cargo, "Cargo.toml"), (PackageManager::Uv, "pyproject.toml")] {
            let err = list(pm, file, "[package]\n//host/:_authToken=hunter2\n").unwrap_err();
            assert!(err.ends_with("at line 2"), "{err}");
            assert!(!err.contains("hunter2") && !err.contains("authToken"), "{err}");
        }
    }

    #[test]
    fn a_file_over_the_size_limit_or_not_text_is_an_error() {
        let big = "#".repeat(MAX_FILE_BYTES as usize + 1);
        assert!(list(PackageManager::Make, "Makefile", &big).unwrap_err().contains("larger than"));
        assert!(list(PackageManager::Make, "Makefile", &big[1..]).unwrap().is_empty());

        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("justfile"), [b'a', 0xff, b':']).unwrap();
        assert!(list_suggestions(tmp.path(), PackageManager::Just).is_err());
    }

    #[test]
    fn unsafe_names_are_never_offered() {
        for name in [
            "", "-rf", "a b", "a\tb", "a\nb", "a\u{7}b", "a'b", "a\"b", "a&b", "a|b", "a<b", "a>b", "a^b", "a%b", "a;b",
            "a`b", "a$b",
        ] {
            assert!(!is_safe_name(name), "{name:?}");
            let key = serde_json::to_string(name).unwrap();
            for (pm, file, content) in [
                (PackageManager::Npm, "package.json", format!(r#"{{"scripts": {{{key}: "x", "ok": "x"}}}}"#)),
                (PackageManager::Deno, "deno.json", format!(r#"{{"tasks": {{{key}: "x", "ok": "x"}}}}"#)),
                (PackageManager::Composer, "composer.json", format!(r#"{{"scripts": {{{key}: "x", "ok": "x"}}}}"#)),
                (PackageManager::Task, "Taskfile.yml", format!("tasks:\n  {key}: x\n  ok: x\n")),
                (PackageManager::Uv, "pyproject.toml", format!("[project.scripts]\n{key} = 'x'\nok = 'x'\n")),
                (PackageManager::Poetry, "pyproject.toml", format!("[tool.poetry.scripts]\n{key} = 'x'\nok = 'x'\n")),
            ] {
                assert_eq!(names(pm, file, &content), ["ok"], "{pm:?} {content}");
            }
            let manifest = format!("[package]\nname = 'p'\n[[bin]]\nname = {key}\n[[bin]]\nname = 'ok'\n");
            assert_eq!(names(PackageManager::Cargo, "Cargo.toml", &manifest), ["run --bin ok"], "{manifest}");
        }
        for name in ["web:dev", "a.b", "a_b", "a-b", "a/b", "@scope", "c++"] {
            assert!(is_safe_name(name), "{name}");
        }
        assert_eq!(names(PackageManager::Task, "Taskfile.yml", "tasks:\n  A=b: x\n  ok: x\n"), ["ok"]);
        assert_eq!(names(PackageManager::Make, "Makefile", "a&b c|d e;f ok 'g h':\n-x:\n"), ["ok"]);
        assert_eq!(names(PackageManager::Just, "justfile", "a&b:\n-x:\nok:\n"), ["ok"]);
    }

    /// `uv run` downloads and runs a URL, and runs a path.
    #[test]
    fn argument_runners_offer_only_plain_entry_point_names() {
        for name in ["https://e.example/x.py", "./x.py", "bin/x", ".hidden", "a:b", "a=b", "a\\b", "@a"] {
            let key = serde_json::to_string(name).unwrap();
            let scripts = format!("{key} = 'app:main'\n'ok-1.2_3' = 'app:main'\n");
            let project = format!("[project.scripts]\n{scripts}");
            assert_eq!(names(PackageManager::Uv, "pyproject.toml", &project), ["ok-1.2_3"], "{name}");
            let poetry = format!("[tool.poetry.scripts]\n{scripts}");
            assert_eq!(names(PackageManager::Poetry, "pyproject.toml", &poetry), ["ok-1.2_3"], "{name}");
            let bins = format!("[package]\nname = 'p'\n[[bin]]\nname = {key}\n[[bin]]\nname = 'ok'\n");
            assert_eq!(names(PackageManager::Cargo, "Cargo.toml", &bins), ["run --bin ok"], "{name}");
        }
    }

    #[test]
    fn the_list_its_names_and_its_commands_are_bounded() {
        let makefile: String = (0..5000).map(|i| format!("t{i}:\n")).collect();
        assert_eq!(names(PackageManager::Make, "Makefile", &makefile).len(), MAX_SUGGESTIONS);

        let longest = "n".repeat(MAX_NAME_CHARS);
        let scripts = serde_json::json!({ "scripts": { &longest: "c".repeat(9000), format!("{longest}n"): "x" } });
        let listed = list(PackageManager::Npm, "package.json", &scripts.to_string()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, longest);
        assert_eq!(listed[0].command.chars().count(), MAX_COMMAND_CHARS);
        assert!(listed[0].command.ends_with("c…"), "a cut command says so");
    }

    #[test]
    fn lists_deno_tasks_with_comments_and_objects() {
        let config = r#"{
            // "old": "x"
            "tasks": {
                "dev": "deno run http://x/y.ts", /* note */
                "all": { "dependencies": ["dev"], "description": "Everything" },
                "serve": { "command": "deno serve" },
            },
        }"#;
        let tasks = list(PackageManager::Deno, "deno.jsonc", config).unwrap();
        let shown: Vec<_> = tasks.iter().map(|t| (t.name.as_str(), t.command.as_str())).collect();
        assert_eq!(shown, [("all", "Description: Everything"), ("dev", "deno run http://x/y.ts"), ("serve", "deno serve")]);
    }

    #[test]
    fn lists_only_explicit_make_targets() {
        let makefile = "\
.PHONY: dev build
.DEFAULT_GOAL := help
PORT := 3000
HOST ::= localhost
MODE ?= dev
FLAGS += a:b
PLAIN = x:y
URL=http://localhost
export TOKEN := a
include config:local.mk
ifeq \"a:b\" \"c\"
endif
$(BIN): main.c
$(addprefix x-,a b): dep
${OUT}/app other: dep
%.o: %.c
build/out: x
dev: PORT = 4000
dev: build ## Run it = now
\tnpm run dev: not a target
\techo a \\
continued: also recipe
build test:
one \\
two: x
double::
grouped solo &: x
inline: ; echo a=b
# comment: here
define BLOCK
hidden: x
endef
override define OTHER
hidden-too: y
endef
export define THIRD =
hidden-three: z
endef
objects: $(SRCS:.c=.o)
found: $(shell find . -name=x) ${A:b=c}
found: MODE = $(X)
help:
";
        assert_eq!(
            names(PackageManager::Make, "Makefile", makefile),
            [
                "build", "dev", "double", "found", "grouped", "help", "inline", "objects", "one", "other", "solo", "test",
                "two"
            ]
        );
    }

    #[test]
    fn a_suggestion_without_its_own_text_shows_its_command_line() {
        assert_eq!(list(PackageManager::Make, "GNUmakefile", "dev:\n").unwrap()[0].command, "make dev");
    }

    #[test]
    fn lists_only_public_just_recipes() {
        let justfile = "\
set shell := ['bash', '-c']
set dotenv-load
export TOKEN := 'x'
alias b := build
mod tools 'a:b'
import 'other:just'
port := \"3000\"
text := '''
fake: recipe
'''
note := 'a' # don't stop here
# comment: here
default:
    just --list
    nested: not
@quiet:
serve port='a:b' *args: build
  echo
[private]
secret:
[no-cd, private]
[group('x')]
hidden-too:
[doc('a]b, c'), private]
hidden-by-last-attribute:
[doc('private, ]')]
shown:
_internal:
@_also:
build target=(\"a:\" + port): (serve 'x')
";
        assert_eq!(
            names(PackageManager::Just, "justfile", justfile),
            ["build", "default", "quiet", "serve", "shown"]
        );
    }

    #[test]
    fn lists_public_tasks() {
        let taskfile = "\
version: '3'
vars: {tasks: {fake: x}}
includes:
  tasks: ./other
tasks:
  dev:
    cmds: [{task: build, internal: true}]
  web:dev: npm run dev
  build:
    internal: false
  setup:
    internal: true
    cmds: [echo]
  start:*: echo
  list:
    - echo
  bare:
";
        assert_eq!(names(PackageManager::Task, "Taskfile.yaml", taskfile), ["bare", "build", "dev", "list", "web:dev"]);
    }

    /// Each alias doubles the one before it. Expanding them would need far
    /// more memory than any machine has.
    #[test]
    fn nested_yaml_aliases_and_deep_nesting_are_harmless() {
        let mut taskfile = String::from("a0: &a0 [x]\n");
        for i in 1..80 {
            taskfile.push_str(&format!("a{i}: &a{i} [*a{0}, *a{0}]\n", i - 1));
        }
        taskfile.push_str("tasks:\n  dev: *a79\n");
        assert_eq!(names(PackageManager::Task, "Taskfile.yml", &taskfile), ["dev"]);

        // May parse or fail, but must not overflow the stack.
        let _ = list(PackageManager::Task, "Taskfile.yml", &format!("tasks: {}", "[".repeat(200_000)));
        let _ = list(PackageManager::Task, "Taskfile.yml", &format!("tasks:\n  a: {}", "- ".repeat(200_000)));
        let _ = list(PackageManager::Task, "Taskfile.yml", &"{a: ".repeat(200_000));
    }

    #[test]
    fn lists_composer_scripts_without_its_events() {
        let composer = r#"{"scripts": {
            "dev": ["Composer\\Config::disableProcessTimeout", "php artisan serve"],
            "test": "phpunit",
            "post-deploy": "echo",
            "post-install-cmd": "x",
            "post-autoload-dump": ["x"],
            "pre-package-uninstall": ["x"]
        }}"#;
        assert_eq!(names(PackageManager::Composer, "composer.json", composer), ["dev", "post-deploy", "test"]);
    }

    #[test]
    fn lists_each_cargo_binary_only_when_there_are_several() {
        let one = "[package]\nname = 'app'\n[[bin]]\nname = 'app'\n";
        assert_eq!(names(PackageManager::Cargo, "Cargo.toml", one), ["run"]);
        let two = format!("{one}[[bin]]\nname = 'api'\n");
        assert_eq!(names(PackageManager::Cargo, "Cargo.toml", &two), ["run --bin api", "run --bin app"]);
        let default = two.replace("[package]", "[package]\ndefault-run = 'api'");
        assert_eq!(names(PackageManager::Cargo, "Cargo.toml", &default), ["run", "run --bin api", "run --bin app"]);
        // `cargo run` fails for a library and may for a workspace.
        assert!(names(PackageManager::Cargo, "Cargo.toml", "[package]\nname = 'lib'\n").is_empty());
        assert!(names(PackageManager::Cargo, "Cargo.toml", "[workspace]\nmembers = ['a']\n").is_empty());
    }

    #[test]
    fn finds_cargo_binaries_by_file_name_as_cargo_does() {
        let tmp = TempDir::new().unwrap();
        let bin = tmp.path().join("src/bin");
        std::fs::create_dir_all(bin.join("worker")).unwrap();
        let runs = |manifest: &str| -> Vec<String> {
            std::fs::write(tmp.path().join("Cargo.toml"), manifest).unwrap();
            let listed = list_suggestions(tmp.path(), PackageManager::Cargo).unwrap();
            listed.into_iter().map(|s| s.name).collect()
        };
        let package = "[package]\nname = 'app'\nedition = '2021'\n";
        assert!(runs(package).is_empty(), "a folder without a main.rs is no binary");
        std::fs::write(tmp.path().join("src/main.rs"), "").unwrap();
        assert_eq!(runs(package), ["run"]);
        std::fs::write(bin.join("api.rs"), "").unwrap();
        std::fs::write(bin.join("worker/main.rs"), "").unwrap();
        assert_eq!(runs(package), ["run --bin api", "run --bin app", "run --bin worker"]);

        // A listed binary replaces the found one with the same path.
        let renamed = format!("{package}[[bin]]\nname = 'main'\npath = 'src/main.rs'\n");
        assert_eq!(runs(&renamed), ["run --bin api", "run --bin main", "run --bin worker"]);
        for path in ["./src/main.rs", "src//main.rs", "src/./main.rs"] {
            let respelled = renamed.replace("src/main.rs", path);
            assert_eq!(runs(&respelled), ["run --bin api", "run --bin main", "run --bin worker"], "{path}");
        }
        // The search is off when asked, and in 2015 once a binary is listed.
        assert_eq!(runs(&renamed.replace("edition = '2021'", "autobins = false")), ["run"]);
        assert_eq!(runs(&renamed.replace("edition = '2021'\n", "")), ["run"]);
    }

    #[test]
    fn lists_python_scripts_for_uv_and_poetry() {
        let pyproject = "\
[project.scripts]
api = 'app.main:run'
[tool.poetry.scripts]
worker = { reference = 'bin/worker', type = 'file' }
";
        assert_eq!(names(PackageManager::Uv, "pyproject.toml", pyproject), ["api"]);
        let poetry = list(PackageManager::Poetry, "pyproject.toml", pyproject).unwrap();
        let shown: Vec<_> = poetry.iter().map(|s| (s.name.as_str(), s.command.as_str())).collect();
        assert_eq!(shown, [("api", "app.main:run"), ("worker", "poetry run worker")]);
    }
}
