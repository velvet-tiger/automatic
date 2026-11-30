use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

// ── Rules Injection ─────────────────────────────────────────────────────────

const RULES_START_MARKER: &str = "<!-- automatic:rules:start -->";
const RULES_END_MARKER: &str = "<!-- automatic:rules:end -->";

/// Public wrapper for `strip_rules_section` (used by sync).
pub fn strip_rules_section_pub(content: &str) -> String {
    strip_rules_section(content)
}

/// Strip the `<!-- automatic:rules:start -->...<!-- automatic:rules:end -->` section.
pub(crate) fn strip_rules_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(RULES_START_MARKER),
        content.find(RULES_END_MARKER),
    ) {
        let before = &content[..start];
        let after = &content[end + RULES_END_MARKER.len()..];
        let result = format!("{}{}", before.trim_end(), after.trim_start());
        if result.trim().is_empty() {
            String::new()
        } else {
            result
        }
    } else {
        content.to_string()
    }
}

/// Build the rules section content from a list of rule machine names plus any
/// inline custom rule content strings.  Both sources are combined in order:
/// global rules first, then custom rules.
pub fn build_rules_section(rule_names: &[String]) -> Result<String, String> {
    build_rules_section_with_custom(rule_names, &[])
}

/// Build the rules section from global rule machine names and inline custom
/// rule content strings.  Either slice may be empty.
pub fn build_rules_section_with_custom(
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<String, String> {
    let mut parts: Vec<String> = Vec::new();

    // Global rules resolved from the registry
    for machine_name in rule_names {
        match read_rule_content(machine_name) {
            Ok(content) if !content.trim().is_empty() => {
                parts.push(content);
            }
            _ => {
                // Skip missing or empty rules silently
            }
        }
    }

    // Inline custom rules stored directly in the project
    for content in custom_contents {
        if !content.trim().is_empty() {
            parts.push(content.clone());
        }
    }

    if parts.is_empty() {
        return Ok(String::new());
    }

    let mut section = String::new();
    section.push_str(RULES_START_MARKER);
    section.push('\n');
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            section.push('\n');
        }
        section.push_str(part.trim());
        section.push('\n');
    }
    section.push_str(RULES_END_MARKER);

    Ok(section)
}

/// Write a project file with rules appended.  The user content is written
/// first, then any rules configured for this file are appended inside markers.
pub fn save_project_file_with_rules(
    directory: &str,
    filename: &str,
    user_content: &str,
    rule_names: &[String],
) -> Result<(), String> {
    save_project_file_with_rules_and_custom(directory, filename, user_content, rule_names, &[])
}

/// Write a project file with both global and inline custom rules appended.
pub fn save_project_file_with_rules_and_custom(
    directory: &str,
    filename: &str,
    user_content: &str,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<(), String> {
    let rules_section = build_rules_section_with_custom(rule_names, custom_contents)?;

    let full_content = if rules_section.is_empty() {
        user_content.to_string()
    } else {
        format!("{}\n\n{}\n", user_content.trim_end(), rules_section)
    };

    save_project_file(directory, filename, &full_content)
}

/// Read-only check: returns `true` if the instruction file at `path` already
/// contains the exact inline rules section that sync would write for these
/// library rules and custom rule contents.  Only the rules section is
/// compared; user content and other managed sections are ignored.
///
/// The read is contained to `root`, so a link out of the project or a FIFO
/// is an error rather than a read or a hang.
pub fn is_file_rules_current_with_custom(
    root: &Path,
    path: &Path,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<bool, String> {
    let Some(raw) = crate::sync::read_project_text(root, path)? else {
        return Ok(false);
    };
    let expected_section = build_rules_section_with_custom(rule_names, custom_contents)?;

    if expected_section.is_empty() {
        // No rules expected — current if the file has no rules section.
        return Ok(!raw.contains(RULES_START_MARKER));
    }

    // Check if the file contains the exact expected rules section.
    Ok(raw.contains(&expected_section))
}

/// Write one Automatic-managed rule file when its content changed.  A file
/// the contained reader or writer refuses (a FIFO, a link out of the
/// project) is skipped with a log line.  Returns whether it was written.
fn write_managed_rule_file(
    root: &Path,
    file_path: &Path,
    file_content: &str,
) -> Result<bool, String> {
    let existing = match crate::sync::read_project_text(root, file_path) {
        Ok(existing) => existing.unwrap_or_default(),
        Err(reason) => {
            eprintln!("[automatic] sync: not writing {}: {reason}", file_path.display());
            return Ok(false);
        }
    };
    if existing == file_content {
        return Ok(false);
    }
    crate::sync::write_project_file_or_skip(root, file_path, file_content)
}

// ── .claude/rules/ directory-based rules ────────────────────────────────────

/// Write rules as individual Markdown files under `<project_dir>/.claude/rules/`.
///
/// This is the format recommended by the Claude Code documentation:
/// each rule becomes a file named `<machine_name>.md` inside `.claude/rules/`.
/// Files managed by Automatic are given a comment header; files that do not
/// belong to the current rule set (and were previously written by Automatic)
/// are deleted so the directory stays in sync with the project's rule list.
///
/// Returns the list of files written or removed.
pub fn sync_rules_to_dot_claude_rules(
    project_dir: &str,
    rule_names: &[String],
) -> Result<Vec<String>, String> {
    let rules_dir = PathBuf::from(project_dir).join(".claude").join("rules");
    let root = Path::new(project_dir);
    crate::sync::create_project_dir(root, &rules_dir)?;

    let mut touched: Vec<String> = Vec::new();

    // Build the set of filenames we intend to write so we can remove stale ones.
    let intended: HashSet<String> = rule_names.iter().map(|n| format!("{}.md", n)).collect();

    // Remove files that were previously managed by Automatic but are no
    // longer in the rule list.  We only remove files whose first line
    // carries the Automatic-managed marker so we never clobber user files.
    if let Ok(entries) = fs::read_dir(&rules_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let file_name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            if intended.contains(&file_name) {
                continue; // Will be (re-)written below — leave it for now.
            }
            // Only remove files that carry our managed header.
            if let Ok(Some(content)) = crate::sync::read_project_text(root, &path) {
                if content.starts_with(CLAUDE_RULES_MANAGED_HEADER) {
                    if fs::remove_file(&path).is_ok() {
                        touched.push(path.display().to_string());
                    }
                }
            }
        }
    }

    // Write each rule as `<machine_name>.md`.
    for machine_name in rule_names {
        let content = match read_rule_content(machine_name) {
            Ok(c) if !c.trim().is_empty() => c,
            _ => continue, // Skip missing or empty rules silently.
        };

        let file_path = rules_dir.join(format!("{}.md", machine_name));
        let file_content = format!("{}{}\n", CLAUDE_RULES_MANAGED_HEADER, content.trim_end());

        // Only write if different from what is already on disk.
        if write_managed_rule_file(root, &file_path, &file_content)? {
            touched.push(file_path.display().to_string());
        }
    }

    Ok(touched)
}

/// Marker placed at the very start of every rule file written by Automatic.
/// Used to identify files that are safe to delete on cleanup.
const CLAUDE_RULES_MANAGED_HEADER: &str = "<!-- managed by Automatic — do not edit by hand -->\n\n";

/// Read-only check: returns `true` if the on-disk `.claude/rules/` directory
/// already contains exactly the files that would be generated from `rule_names`
/// (same filenames, same content, no extra Automatic-managed files).
///
/// A rule that is missing from the library or empty is skipped, as the
/// writer skips it, so it never counts as an expected file.
pub fn is_dot_claude_rules_current(
    project_dir: &str,
    rule_names: &[String],
) -> Result<bool, String> {
    let root = Path::new(project_dir);
    let rules_dir = root.join(".claude").join("rules");
    let expected: Vec<(String, String)> = rule_names
        .iter()
        .filter_map(|name| match read_rule_content(name) {
            Ok(c) if !c.trim().is_empty() => Some((
                format!("{}.md", name),
                format!("{}{}\n", CLAUDE_RULES_MANAGED_HEADER, c.trim_end()),
            )),
            _ => None,
        })
        .collect();
    Ok(managed_rule_dir_matches(root, &rules_dir, "md", &expected, |content| {
        content.starts_with(CLAUDE_RULES_MANAGED_HEADER)
    }))
}

/// Compare an Automatic-managed rules directory with the files sync would
/// write there.  `expected` pairs each file name with its full content.
/// The directory matches when its managed files (those `is_managed` accepts)
/// are exactly the expected names, and each holds the expected content.
///
/// Reads are contained to `root`.  A file that cannot be read safely counts
/// as out of date, since sync would also refuse to write it.
fn managed_rule_dir_matches(
    root: &Path,
    rules_dir: &Path,
    extension: &str,
    expected: &[(String, String)],
    is_managed: impl Fn(&str) -> bool,
) -> bool {
    let mut managed_on_disk: HashSet<String> = HashSet::new();
    if let Ok(entries) = fs::read_dir(rules_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some(extension) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            match crate::sync::read_project_text(root, &path) {
                Ok(Some(content)) if is_managed(&content) => {
                    managed_on_disk.insert(name.to_string());
                }
                Ok(_) => {}
                // An unreadable file under an expected name is stale; any
                // other unreadable file is not ours to judge.
                Err(_) if expected.iter().any(|(n, _)| n == name) => return false,
                Err(_) => {}
            }
        }
    }

    let intended: HashSet<String> = expected.iter().map(|(n, _)| n.clone()).collect();
    if managed_on_disk != intended {
        return false;
    }

    expected.iter().all(|(name, content)| {
        matches!(
            crate::sync::read_project_text(root, &rules_dir.join(name)),
            Ok(Some(actual)) if actual == *content
        )
    })
}

// ── .cursor/rules/ MDC-based rules ──────────────────────────────────────────

/// Frontmatter key marking an `.mdc` rule file as Automatic-managed.
///
/// Unlike `.claude/rules/*.md`, an HTML comment before the `---` frontmatter
/// would break Cursor's MDC parsing, so ownership is declared *inside* the
/// frontmatter — consistent with the `automatic-managed: true` convention used
/// for command files.
const CURSOR_MDC_MANAGED_KEY: &str = "automatic-managed: true";

/// Returns `true` if `.mdc` content carries the Automatic-managed frontmatter key.
pub(crate) fn is_managed_mdc_content(content: &str) -> bool {
    let Some(rest) = content.strip_prefix("---\n") else {
        return false;
    };
    let Some(end) = rest.find("\n---") else {
        return false;
    };
    rest[..end]
        .lines()
        .any(|line| line.trim() == CURSOR_MDC_MANAGED_KEY)
}

/// Render a library rule as a Cursor MDC file.
///
/// `alwaysApply: true` matches the semantics of inline injection (rules are
/// unconditionally part of the context).  The rule's display name becomes the
/// `description` so the file is self-describing in Cursor's rules UI.
fn render_cursor_mdc_rule(display_name: &str, content: &str) -> String {
    // Minimal YAML string escaping for the description value.
    let escaped = display_name.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "---\ndescription: \"{}\"\nalwaysApply: true\n{}\n---\n\n{}\n",
        escaped,
        CURSOR_MDC_MANAGED_KEY,
        content.trim_end()
    )
}

/// Read a rule's display name + content from the library.
/// Falls back to the machine name when the display name is empty.
fn read_rule_for_mdc(machine_name: &str) -> Option<(String, String)> {
    let raw = read_rule(machine_name).ok()?;
    let rule: Rule = serde_json::from_str(&raw).ok()?;
    if rule.content.trim().is_empty() {
        return None;
    }
    let display = if rule.name.trim().is_empty() {
        machine_name.to_string()
    } else {
        rule.name.clone()
    };
    Some((display, rule.content))
}

/// Write rules as individual MDC files under `<project_dir>/.cursor/rules/`.
///
/// Cursor's native project-rule format: each rule becomes
/// `.cursor/rules/<machine_name>.mdc` with YAML frontmatter.  Files managed by
/// Automatic carry an `automatic-managed: true` frontmatter key; previously
/// managed files no longer in the rule list are deleted, user-authored `.mdc`
/// files are never touched.
///
/// Returns the list of files written or removed.
pub fn sync_rules_to_cursor_mdc_rules(
    project_dir: &str,
    rule_names: &[String],
) -> Result<Vec<String>, String> {
    let rules_dir = PathBuf::from(project_dir).join(".cursor").join("rules");
    let root = Path::new(project_dir);
    crate::sync::create_project_dir(root, &rules_dir)?;

    let mut touched: Vec<String> = Vec::new();
    let intended: HashSet<String> = rule_names.iter().map(|n| format!("{}.mdc", n)).collect();

    // Remove stale Automatic-managed files.
    if let Ok(entries) = fs::read_dir(&rules_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("mdc") {
                continue;
            }
            let file_name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            if intended.contains(&file_name) {
                continue; // Will be (re-)written below.
            }
            if let Ok(Some(content)) = crate::sync::read_project_text(root, &path) {
                if is_managed_mdc_content(&content) && fs::remove_file(&path).is_ok() {
                    touched.push(path.display().to_string());
                }
            }
        }
    }

    // Write each rule as `<machine_name>.mdc` (write-if-different).
    for machine_name in rule_names {
        let Some((display, content)) = read_rule_for_mdc(machine_name) else {
            continue; // Skip missing or empty rules silently.
        };

        let file_path = rules_dir.join(format!("{}.mdc", machine_name));
        let file_content = render_cursor_mdc_rule(&display, &content);

        if write_managed_rule_file(root, &file_path, &file_content)? {
            touched.push(file_path.display().to_string());
        }
    }

    Ok(touched)
}

/// Read-only check: returns `true` if the on-disk `.cursor/rules/` directory
/// already contains exactly the MDC files that would be generated from
/// `rule_names` (same filenames, same content, no extra managed files).
pub fn is_cursor_mdc_rules_current(
    project_dir: &str,
    rule_names: &[String],
) -> Result<bool, String> {
    let root = Path::new(project_dir);
    let rules_dir = root.join(".cursor").join("rules");
    let expected: Vec<(String, String)> = rule_names
        .iter()
        .filter_map(|name| {
            read_rule_for_mdc(name).map(|(display, content)| {
                (format!("{}.mdc", name), render_cursor_mdc_rule(&display, &content))
            })
        })
        .collect();
    Ok(managed_rule_dir_matches(root, &rules_dir, "mdc", &expected, is_managed_mdc_content))
}

// ── Instructions Index Mode ──────────────────────────────────────────────────
//
// When a project has `instructions_index_mode: true`, rules are written as
// individual files under `.automatic/instructions/` rather than being injected
// inline.  The main instruction file (CLAUDE.md, AGENTS.md, etc.) receives a
// short index section listing those files.

const INDEX_START_MARKER: &str = "<!-- automatic:index:start -->";
const INDEX_END_MARKER: &str = "<!-- automatic:index:end -->";
const AUTOMATIC_INSTRUCTIONS_DIR: &str = ".automatic/instructions";

/// Marker placed at the start of every rule file written by Automatic under
/// `.automatic/instructions/`.
const AUTOMATIC_INSTRUCTIONS_MANAGED_HEADER: &str =
    "<!-- managed by Automatic — do not edit by hand -->\n\n";

/// Write rules as individual Markdown files under
/// `<project_dir>/.automatic/instructions/`.
///
/// Global rules are written as `<machine_name>.md`; custom rules are written
/// as `custom-<slug>.md` where `slug` is the lowercased, hyphenated rule name.
/// Custom rules whose names appear in `skip_custom_names` are left on disk
/// (conflict: favour on-disk until the user resolves it) but remain in the
/// intended set so cleanup does not delete them.
/// Returns the list of files written or removed.
pub fn sync_rules_to_automatic_instructions(
    project_dir: &str,
    rule_names: &[String],
    custom_rules: &[crate::core::CustomRule],
    skip_custom_names: &std::collections::HashSet<String>,
) -> Result<Vec<String>, String> {
    for cr in custom_rules {
        crate::core::ensure_valid_custom_rule_name(&cr.name)?;
    }
    let instructions_dir = PathBuf::from(project_dir).join(AUTOMATIC_INSTRUCTIONS_DIR);
    let root = Path::new(project_dir);
    crate::sync::create_project_dir(root, &instructions_dir)?;

    let mut touched: Vec<String> = Vec::new();

    // Build the set of filenames we intend to write.
    let mut intended: HashSet<String> = rule_names.iter().map(|n| format!("{}.md", n)).collect();
    for cr in custom_rules {
        intended.insert(format!("custom-{}.md", custom_rule_slug(&cr.name)));
    }

    // Remove stale Automatic-managed files no longer in the intended set.
    if let Ok(entries) = fs::read_dir(&instructions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let file_name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            if intended.contains(&file_name) {
                continue;
            }
            if let Ok(Some(content)) = crate::sync::read_project_text(root, &path) {
                if content.starts_with(AUTOMATIC_INSTRUCTIONS_MANAGED_HEADER) {
                    if fs::remove_file(&path).is_ok() {
                        touched.push(path.display().to_string());
                    }
                }
            }
        }
    }

    // Write global rule files.
    for machine_name in rule_names {
        let content = match read_rule_content(machine_name) {
            Ok(c) if !c.trim().is_empty() => c,
            _ => continue,
        };

        let file_path = instructions_dir.join(format!("{}.md", machine_name));
        let file_content = format!(
            "{}{}\n",
            AUTOMATIC_INSTRUCTIONS_MANAGED_HEADER,
            content.trim_end()
        );

        if write_managed_rule_file(root, &file_path, &file_content)? {
            touched.push(file_path.display().to_string());
        }
    }

    // Write custom rule files (skip conflicting — favour on-disk).
    for cr in custom_rules {
        if cr.content.trim().is_empty() {
            continue;
        }
        if skip_custom_names.contains(&cr.name) {
            continue;
        }
        let slug = custom_rule_slug(&cr.name);
        let file_path = instructions_dir.join(format!("custom-{}.md", slug));
        let file_content = format!(
            "{}{}\n",
            AUTOMATIC_INSTRUCTIONS_MANAGED_HEADER,
            cr.content.trim_end()
        );

        if write_managed_rule_file(root, &file_path, &file_content)? {
            touched.push(file_path.display().to_string());
        }
    }

    Ok(touched)
}

/// Read-only check for index mode: returns `true` when each library rule's
/// file under `<project_dir>/.automatic/instructions/` holds its current
/// content, and the instruction file at `instruction_path` carries the index
/// section sync would write and no inline rules section.
///
/// Custom rule files are not compared here.  Sync keeps an on-disk custom
/// rule file while its conflict is open, and drift reports those conflicts.
/// `instruction_root` contains the read of the instruction file; it differs
/// from `project_dir` in Silent mode.
pub fn is_index_rules_current(
    project_dir: &str,
    instruction_root: &Path,
    instruction_path: &Path,
    rule_names: &[String],
    custom_rules: &[crate::core::CustomRule],
) -> Result<bool, String> {
    let root = Path::new(project_dir);
    let instructions_dir = root.join(AUTOMATIC_INSTRUCTIONS_DIR);
    for machine_name in rule_names {
        let content = match read_rule_content(machine_name) {
            Ok(c) if !c.trim().is_empty() => c,
            _ => continue,
        };
        let expected = format!(
            "{}{}\n",
            AUTOMATIC_INSTRUCTIONS_MANAGED_HEADER,
            content.trim_end()
        );
        let path = instructions_dir.join(format!("{}.md", machine_name));
        match crate::sync::read_project_text(root, &path) {
            Ok(Some(actual)) if actual == expected => {}
            _ => return Ok(false),
        }
    }

    let Some(raw) = crate::sync::read_project_text(instruction_root, instruction_path)? else {
        return Ok(false);
    };
    if raw.contains(RULES_START_MARKER) {
        return Ok(false);
    }
    let index_section = build_index_section(rule_names, custom_rules);
    if index_section.is_empty() {
        return Ok(!raw.contains(INDEX_START_MARKER));
    }
    Ok(raw.contains(&index_section))
}

/// Build the index section that is injected into the main instruction file when
/// `instructions_index_mode` is enabled.  Lists all rule files with their
/// relative path from the project root.
///
/// Duplicate rule machine names are collapsed to a single entry (preserving
/// first occurrence).  This is a defensive layer: `ensure_automatic_rules` is
/// the primary dedup site, but pinning the contract here protects against any
/// future caller that bypasses it.
pub fn build_index_section(
    rule_names: &[String],
    custom_rules: &[crate::core::CustomRule],
) -> String {
    let mut entries: Vec<String> = Vec::new();
    let mut seen_rule_names: HashSet<&str> = HashSet::new();

    for machine_name in rule_names {
        if !seen_rule_names.insert(machine_name.as_str()) {
            continue;
        }
        entries.push(format!(
            "- [{}]({}/{}.md)",
            machine_name_to_display(machine_name),
            AUTOMATIC_INSTRUCTIONS_DIR,
            machine_name
        ));
    }

    for cr in custom_rules {
        if cr.content.trim().is_empty() {
            continue;
        }
        entries.push(format!(
            "- [{}]({}/custom-{}.md)",
            cr.name,
            AUTOMATIC_INSTRUCTIONS_DIR,
            custom_rule_slug(&cr.name)
        ));
    }

    if entries.is_empty() {
        return String::new();
    }

    format!(
        "{}\n## Agent Instructions\n\nThe following instruction files are loaded by Automatic. \
         Refer to them for project-specific rules and context.\n\n{}\n{}",
        INDEX_START_MARKER,
        entries.join("\n"),
        INDEX_END_MARKER
    )
}

/// Strip the `<!-- automatic:index:start -->...<!-- automatic:index:end -->`
/// section from file content.
pub fn strip_index_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(INDEX_START_MARKER),
        content.find(INDEX_END_MARKER),
    ) {
        let before = &content[..start];
        let after = &content[end + INDEX_END_MARKER.len()..];
        let result = format!("{}{}", before.trim_end(), after.trim_start());
        if result.trim().is_empty() {
            String::new()
        } else {
            result
        }
    } else {
        content.to_string()
    }
}

/// Inject or update the index section in a project instruction file when
/// `instructions_index_mode` is enabled.  Returns `true` if the file was written.
pub fn inject_index_into_project_file(
    directory: &str,
    filename: &str,
    rule_names: &[String],
    custom_rules: &[crate::core::CustomRule],
) -> Result<bool, String> {
    if directory.is_empty() {
        return Ok(false);
    }

    let path = PathBuf::from(directory).join(filename);
    if !path.exists() {
        return Ok(false);
    }

    let Some(raw) = crate::sync::read_project_text(Path::new(directory), &path)? else {
        return Ok(false);
    };

    let full_content = compose_with_index(&raw, rule_names, custom_rules);

    if full_content != raw {
        crate::sync::write_project_file(Path::new(directory), &path, full_content)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// The text [`inject_index_into_project_file`] writes over `raw`: the user
/// content of `raw` followed by the index section.  Pure, so the
/// instruction preview shows exactly what sync writes.
pub fn compose_with_index(
    raw: &str,
    rule_names: &[String],
    custom_rules: &[crate::core::CustomRule],
) -> String {
    // Strip all managed sections to isolate user content.
    let user_content = user_content_of(raw);
    // The groups section is no longer written into instruction files;
    // related-project context is exposed via the
    // `automatic_get_related_projects` MCP tool instead. Any pre-existing
    // groups block is dropped on the next sync.
    let groups_section = String::new();
    let index_section = build_index_section(rule_names, custom_rules);
    assemble_file_with_index(&user_content, &groups_section, &index_section)
}

/// The user-authored part of an instruction file: every Automatic-managed
/// section (skills, rules, groups, index) removed.
fn user_content_of(raw: &str) -> String {
    strip_rules_folder_section(&strip_index_section(&strip_groups_section(
        &strip_rules_section(&strip_managed_section(raw)),
    )))
}

/// Assemble a file with an index section instead of an inline rules section.
fn assemble_file_with_index(
    user_content: &str,
    groups_section: &str,
    index_section: &str,
) -> String {
    let mut parts: Vec<&str> = vec![user_content.trim_end()];

    if !groups_section.is_empty() {
        parts.push(groups_section.trim());
    }
    if !index_section.is_empty() {
        parts.push(index_section.trim());
    }

    if parts.len() == 1 && parts[0].is_empty() {
        return String::new();
    }

    format!("{}\n", parts.join("\n\n"))
}

// ── Rules folder mode (experimental) ─────────────────────────────────────────
//
// When a project's rules folder mode is on (see `rules_folder_enabled`), each
// library rule is written to `.automatic/rules/<machine_name>.md`.  Every
// instruction file without an agent rules folder of its own lists those
// files in a short block that tells the agent to load them.  Custom rules
// have no machine name, so they stay inline, as with `.claude/rules/`.
//
// Index mode differs in three ways: it writes to `.automatic/instructions/`,
// it moves custom rules out as well, and its index only suggests the files
// ("refer to them").  This block tells the agent to always load them.

const RULES_FOLDER_START_MARKER: &str = "<!-- automatic:rules-folder:start -->";
const RULES_FOLDER_END_MARKER: &str = "<!-- automatic:rules-folder:end -->";

/// The folder, relative to the project root, that rules folder mode writes.
pub const AUTOMATIC_RULES_DIR: &str = ".automatic/rules";

/// First bytes of every file sync writes under `.automatic/rules/`.  Sync
/// removes only files that start with it, so a file the user adds there is
/// never touched.
const AUTOMATIC_RULES_MANAGED_HEADER: &str =
    "<!-- managed by Automatic — do not edit by hand -->\n\n";

/// The library rules among `rule_names` that rules folder mode writes, as
/// `(machine_name, file content)`, without duplicates.  A rule missing from
/// the library or empty is skipped: it gets no file and no entry in the
/// block, so the block never names a file that does not exist.
fn rules_folder_files(rule_names: &[String]) -> Vec<(String, String)> {
    let mut seen: HashSet<&str> = HashSet::new();
    rule_names
        .iter()
        .filter(|name| seen.insert(name.as_str()))
        .filter_map(|name| match read_rule_content(name) {
            Ok(c) if !c.trim().is_empty() => Some((
                name.clone(),
                format!("{}{}\n", AUTOMATIC_RULES_MANAGED_HEADER, c.trim_end()),
            )),
            _ => None,
        })
        .collect()
}

/// Write each library rule in `rule_names` to
/// `<project_dir>/.automatic/rules/<machine_name>.md`.
///
/// With `prune`, managed files whose rule is no longer in `rule_names` are
/// removed, and so is the folder once it is empty.  Sync prunes with the full
/// set of rules every instruction file needs.  A save of one instruction
/// file does not know that set, so it only adds.  Files without the managed
/// header are never removed.
///
/// Returns the files written or removed.
pub fn sync_rules_to_rules_folder(
    project_dir: &str,
    rule_names: &[String],
    prune: bool,
) -> Result<Vec<String>, String> {
    let root = Path::new(project_dir);
    let rules_dir = root.join(AUTOMATIC_RULES_DIR);
    let files = rules_folder_files(rule_names);
    let mut touched: Vec<String> = Vec::new();

    if prune && rules_dir.is_dir() {
        let intended: HashSet<String> = files.iter().map(|(n, _)| format!("{}.md", n)).collect();
        let entries = fs::read_dir(&rules_dir)
            .map_err(|e| format!("Could not read {}: {}", rules_dir.display(), e))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if intended.contains(file_name) {
                continue;
            }
            match crate::sync::read_project_text(root, &path) {
                Ok(Some(content)) if content.starts_with(AUTOMATIC_RULES_MANAGED_HEADER) => {
                    fs::remove_file(&path)
                        .map_err(|e| format!("Could not remove {}: {}", path.display(), e))?;
                    touched.push(path.display().to_string());
                }
                Ok(_) => {}
                // Not ours to judge: leave a file the contained reader refuses.
                Err(reason) => eprintln!("[automatic] sync: leaving {}: {reason}", path.display()),
            }
        }
        if files.is_empty() {
            // Fails, and is meant to, while the user's own files remain.
            let _ = fs::remove_dir(&rules_dir);
        }
    }

    if files.is_empty() {
        return Ok(touched);
    }
    crate::sync::create_project_dir(root, &rules_dir)?;
    for (machine_name, content) in &files {
        let file_path = rules_dir.join(format!("{}.md", machine_name));
        if write_managed_rule_file(root, &file_path, content)? {
            touched.push(file_path.display().to_string());
        }
    }
    Ok(touched)
}

/// Read-only check: `true` when the managed files under
/// `<project_dir>/.automatic/rules/` are exactly the ones a pruning
/// [`sync_rules_to_rules_folder`] writes for `rule_names`, with the same
/// content.  With no rules, `true` only when no managed file is left.
pub fn is_rules_folder_current(project_dir: &str, rule_names: &[String]) -> bool {
    let root = Path::new(project_dir);
    let expected: Vec<(String, String)> = rules_folder_files(rule_names)
        .into_iter()
        .map(|(name, content)| (format!("{}.md", name), content))
        .collect();
    managed_rule_dir_matches(
        root,
        &root.join(AUTOMATIC_RULES_DIR),
        "md",
        &expected,
        |content| content.starts_with(AUTOMATIC_RULES_MANAGED_HEADER),
    )
}

/// The block that lists the rule files in an instruction file.  Empty when
/// no rule has a file.
pub fn build_rules_folder_section(rule_names: &[String]) -> String {
    let entries: Vec<String> = rules_folder_files(rule_names)
        .iter()
        .map(|(name, _)| format!("* {}/{}.md", AUTOMATIC_RULES_DIR, name))
        .collect();
    if entries.is_empty() {
        return String::new();
    }
    format!(
        "{}\n## Rules\n\nAlways include the following files. They hold this project's rules. \
         Read each one before you start work, and follow it:\n\n{}\n{}",
        RULES_FOLDER_START_MARKER,
        entries.join("\n"),
        RULES_FOLDER_END_MARKER
    )
}

/// Strip the rules folder block from file content.
pub fn strip_rules_folder_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(RULES_FOLDER_START_MARKER),
        content.find(RULES_FOLDER_END_MARKER),
    ) {
        let before = &content[..start];
        let after = &content[end + RULES_FOLDER_END_MARKER.len()..];
        let result = format!("{}{}", before.trim_end(), after.trim_start());
        if result.trim().is_empty() {
            String::new()
        } else {
            result
        }
    } else {
        content.to_string()
    }
}

/// The raw rules folder block (markers included), or an empty string.
fn extract_rules_folder_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(RULES_FOLDER_START_MARKER),
        content.find(RULES_FOLDER_END_MARKER),
    ) {
        content[start..end + RULES_FOLDER_END_MARKER.len()].to_string()
    } else {
        String::new()
    }
}

/// Join the managed sections that follow user content, skipping empty ones.
fn join_sections(sections: &[&str]) -> String {
    sections
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The text [`inject_rules_folder_into_project_file`] writes over `raw`: the
/// user content of `raw`, then the rules folder block, then the inline
/// section holding the custom rules.  Pure, so the instruction preview shows
/// exactly what sync writes.
pub fn compose_with_rules_folder(
    raw: &str,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<String, String> {
    let user_content = user_content_of(raw);
    let folder_section = build_rules_folder_section(rule_names);
    let custom_section = build_rules_section_with_custom(&[], custom_contents)?;
    Ok(assemble_file(
        &user_content,
        "",
        &join_sections(&[&folder_section, &custom_section]),
    ))
}

/// Rewrite an instruction file for rules folder mode.  Returns `true` when
/// the file was written.  A missing file is left missing.
pub fn inject_rules_folder_into_project_file(
    directory: &str,
    filename: &str,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<bool, String> {
    if directory.is_empty() {
        return Ok(false);
    }
    let root = Path::new(directory);
    let path = root.join(filename);
    if !path.exists() {
        return Ok(false);
    }
    let Some(raw) = crate::sync::read_project_text(root, &path)? else {
        return Ok(false);
    };
    let full_content = compose_with_rules_folder(&raw, rule_names, custom_contents)?;
    if full_content != raw {
        crate::sync::write_project_file(root, &path, full_content)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Read-only check: `true` when the instruction file at `path` holds the
/// rules folder block and the inline custom rules section sync writes, and
/// no index section.  The rule files are checked by
/// [`is_rules_folder_current`].
pub fn is_rules_folder_file_current(
    root: &Path,
    path: &Path,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<bool, String> {
    let Some(raw) = crate::sync::read_project_text(root, path)? else {
        return Ok(false);
    };
    if raw.contains(INDEX_START_MARKER) {
        return Ok(false);
    }
    let folder_section = build_rules_folder_section(rule_names);
    let folder_current = if folder_section.is_empty() {
        !raw.contains(RULES_FOLDER_START_MARKER)
    } else {
        raw.contains(&folder_section)
    };
    let custom_section = build_rules_section_with_custom(&[], custom_contents)?;
    let custom_current = if custom_section.is_empty() {
        !raw.contains(RULES_START_MARKER)
    } else {
        raw.contains(&custom_section)
    };
    Ok(folder_current && custom_current)
}

/// Convert a rule machine name (e.g. `automatic-service`) to a display label
/// (e.g. `Automatic Service`).
fn machine_name_to_display(name: &str) -> String {
    name.split('-')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Convert a display name to a URL-safe slug (lowercase, hyphens).
/// Re-inject rules into an existing project file.  Reads the file, strips
/// any existing rules section, rebuilds it from the provided rule names,
/// and writes back.  Used during sync to keep rules current.
pub fn inject_rules_into_project_file(
    directory: &str,
    filename: &str,
    rule_names: &[String],
) -> Result<bool, String> {
    inject_rules_into_project_file_with_custom(directory, filename, rule_names, &[])
}

/// Re-inject rules (global + custom) into an existing project file.
pub fn inject_rules_into_project_file_with_custom(
    directory: &str,
    filename: &str,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<bool, String> {
    if directory.is_empty() {
        return Ok(false);
    }

    let path = PathBuf::from(directory).join(filename);
    if !path.exists() {
        return Ok(false);
    }

    let Some(raw) = crate::sync::read_project_text(Path::new(directory), &path)? else {
        return Ok(false);
    };
    let full_content = compose_with_rules(&raw, rule_names, custom_contents)?;

    // Only write if content actually changed
    if full_content != raw {
        crate::sync::write_project_file(Path::new(directory), &path, full_content)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// The text [`inject_rules_into_project_file_with_custom`] writes over
/// `raw`: the user content of `raw` followed by the inline rules section.
/// Pure, so the instruction preview shows exactly what sync writes.
pub fn compose_with_rules(
    raw: &str,
    rule_names: &[String],
    custom_contents: &[String],
) -> Result<String, String> {
    // Strip all managed sections so we start from pure user content.
    // Also strip the index section so switching from index mode to inline mode
    // cleanly removes the old index block.
    let user_content = user_content_of(raw);

    let rules_section = build_rules_section_with_custom(rule_names, custom_contents)?;

    // The groups section is no longer written into instruction files;
    // related-project context is exposed via the
    // `automatic_get_related_projects` MCP tool instead. Any pre-existing
    // groups block is dropped on the next sync.
    let groups_section = String::new();

    Ok(assemble_file(&user_content, &groups_section, &rules_section))
}

// ── Project Group Context Injection ──────────────────────────────────────────

const GROUPS_START_MARKER: &str = "<!-- automatic:groups:start -->";
const GROUPS_END_MARKER: &str = "<!-- automatic:groups:end -->";

/// Strip the `<!-- automatic:groups:start -->...<!-- automatic:groups:end -->` section.
pub fn strip_groups_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(GROUPS_START_MARKER),
        content.find(GROUPS_END_MARKER),
    ) {
        let before = &content[..start];
        let after = &content[end + GROUPS_END_MARKER.len()..];
        let result = format!("{}{}", before.trim_end(), after.trim_start());
        if result.trim().is_empty() {
            String::new()
        } else {
            result
        }
    } else {
        content.to_string()
    }
}

/// Build the groups context section for injection into an instruction file.
///
/// Always returns an empty string. Project group membership is no longer
/// written into instruction files because (a) every member-project file would
/// have to be rewritten on every membership change, creating churn on tracked
/// files, and (b) the peer project names risk leaking into public repos when
/// instruction files are committed.
///
/// Agents that need related-project context should call the
/// `automatic_get_related_projects` MCP tool instead, which returns the same
/// information on demand.
pub fn build_groups_section(
    _this_project_name: &str,
    _this_project_dir: &str,
    _groups: &[crate::core::ProjectGroup],
) -> String {
    String::new()
}

/// Compute a relative path from `from_dir` to `to_dir`.
///
/// Returns the `to_dir` path as-is if either argument is empty or the paths
/// share no common prefix (e.g. on different drives on Windows).
pub fn compute_relative_path(from_dir: &str, to_dir: &str) -> String {
    if from_dir.is_empty() || to_dir.is_empty() {
        return to_dir.to_string();
    }

    let from = PathBuf::from(from_dir);
    let to = PathBuf::from(to_dir);

    // Collect path components.
    let from_components: Vec<_> = from.components().collect();
    let to_components: Vec<_> = to.components().collect();

    // Find the length of the common prefix.
    let common_len = from_components
        .iter()
        .zip(to_components.iter())
        .take_while(|(a, b)| a == b)
        .count();

    // If nothing is shared (e.g. different drive letters on Windows), fall back.
    if common_len == 0 {
        return to_dir.to_string();
    }

    let up_count = from_components.len() - common_len;
    let mut rel = PathBuf::new();

    for _ in 0..up_count {
        rel.push("..");
    }
    for comp in &to_components[common_len..] {
        rel.push(comp);
    }

    if rel.as_os_str().is_empty() {
        ".".to_string()
    } else {
        rel.display().to_string()
    }
}

/// Assemble the full file content from user content, groups section, and rules
/// section.  Any combination of empty sections is handled gracefully.
fn assemble_file(user_content: &str, groups_section: &str, rules_section: &str) -> String {
    let mut parts: Vec<&str> = vec![user_content.trim_end()];

    if !groups_section.is_empty() {
        parts.push(groups_section.trim());
    }
    if !rules_section.is_empty() {
        parts.push(rules_section.trim());
    }

    if parts.len() == 1 && parts[0].is_empty() {
        return String::new();
    }

    format!("{}\n", parts.join("\n\n"))
}

/// Inject or update the groups context section in a project instruction file.
///
/// This is called by the sync engine after `clean_project_file` and before
/// rules injection.  It reads the on-disk file, strips any existing groups
/// section, rebuilds it from the provided `groups` slice, and writes back only
/// if the content actually changed.
///
/// Returns `true` if the file was written, `false` if it was already current
/// or the file does not exist.
pub fn inject_groups_into_project_file(
    directory: &str,
    filename: &str,
    this_project_name: &str,
    groups: &[crate::core::ProjectGroup],
) -> Result<bool, String> {
    if directory.is_empty() {
        return Ok(false);
    }

    let path = PathBuf::from(directory).join(filename);
    if !path.exists() {
        return Ok(false);
    }

    let Some(raw) = crate::sync::read_project_text(Path::new(directory), &path)? else {
        return Ok(false);
    };

    let full_content = compose_with_groups(&raw, this_project_name, directory, groups);

    if full_content != raw {
        crate::sync::write_project_file(Path::new(directory), &path, full_content)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// The text [`inject_groups_into_project_file`] writes over `raw`.  Pure, so
/// the instruction preview shows exactly what sync writes.
pub fn compose_with_groups(
    raw: &str,
    this_project_name: &str,
    directory: &str,
    groups: &[crate::core::ProjectGroup],
) -> String {
    // Decompose the current file into its three layers, stripping the index
    // section from user content so it doesn't accumulate if the mode changes.
    let user_content = user_content_of(raw);
    let rules_section = extract_rules_section(raw);
    let index_section = extract_index_section(raw);
    let folder_section = extract_rules_folder_section(raw);
    let new_groups_section = build_groups_section(this_project_name, directory, groups);

    // Preserve whichever trailing sections the file has: an index section
    // (index mode), or a rules folder block and an inline rules section.
    if !index_section.is_empty() {
        assemble_file_with_index(&user_content, &new_groups_section, &index_section)
    } else {
        assemble_file(
            &user_content,
            &new_groups_section,
            &join_sections(&[&folder_section, &rules_section]),
        )
    }
}

/// Extract the raw `<!-- automatic:rules:start -->...<!-- automatic:rules:end -->` block
/// (including markers) from a file, or return an empty string if absent.
fn extract_rules_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(RULES_START_MARKER),
        content.find(RULES_END_MARKER),
    ) {
        content[start..end + RULES_END_MARKER.len()].to_string()
    } else {
        String::new()
    }
}

/// Extract the raw `<!-- automatic:index:start -->...<!-- automatic:index:end -->` block
/// (including markers) from a file, or return an empty string if absent.
fn extract_index_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (
        content.find(INDEX_START_MARKER),
        content.find(INDEX_END_MARKER),
    ) {
        content[start..end + INDEX_END_MARKER.len()].to_string()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    // ── Helpers ──────────────────────────────────────────────────────────────

    fn tmp() -> TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    fn custom(s: &str) -> Vec<String> {
        vec![s.to_string()]
    }

    fn customs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn no_rules() -> Vec<String> {
        vec![]
    }

    // ── strip_rules_section ──────────────────────────────────────────────────

    #[test]
    fn strip_leaves_content_without_markers_unchanged() {
        let content = "# My file\n\nSome content here.";
        assert_eq!(strip_rules_section(content), content);
    }

    #[test]
    fn strip_removes_rules_section_between_markers() {
        let content = "# Header\n\n<!-- automatic:rules:start -->\nrule content\n<!-- automatic:rules:end -->\n\nTrailing.";
        let result = strip_rules_section(content);
        assert!(!result.contains("<!-- automatic:rules:start -->"));
        assert!(!result.contains("rule content"));
        assert!(result.contains("# Header"));
        assert!(result.contains("Trailing."));
    }

    #[test]
    fn strip_returns_empty_string_when_only_rules_section() {
        let content = "<!-- automatic:rules:start -->\nsome rule\n<!-- automatic:rules:end -->";
        let result = strip_rules_section(content);
        assert_eq!(result, "");
    }

    #[test]
    fn strip_is_idempotent() {
        let content =
            "# File\n\n<!-- automatic:rules:start -->\nrule\n<!-- automatic:rules:end -->";
        let once = strip_rules_section(content);
        let twice = strip_rules_section(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn strip_handles_missing_end_marker_by_leaving_content() {
        let content = "# File\n\n<!-- automatic:rules:start -->\nrule content";
        let result = strip_rules_section(content);
        // Only one marker present — content is returned as-is.
        assert_eq!(result, content);
    }

    // ── build_rules_section_with_custom ──────────────────────────────────────

    #[test]
    fn build_returns_empty_when_no_rules_and_no_custom() {
        let result = build_rules_section_with_custom(&[], &[]).expect("build");
        assert_eq!(result, "");
    }

    #[test]
    fn build_wraps_custom_content_in_markers() {
        let result = build_rules_section_with_custom(&[], &custom("Do the thing.")).expect("build");
        assert!(result.starts_with("<!-- automatic:rules:start -->"));
        assert!(result.ends_with("<!-- automatic:rules:end -->"));
        assert!(result.contains("Do the thing."));
    }

    #[test]
    fn build_skips_empty_custom_content() {
        let result = build_rules_section_with_custom(&[], &customs(&["", "  ", "real rule"]))
            .expect("build");
        // Only the non-empty entry should appear.
        assert!(result.contains("real rule"));
        // Blank entries produce no extra separating newlines between markers and content.
        assert!(!result.contains("  \n"));
    }

    #[test]
    fn build_joins_multiple_custom_rules_with_newline() {
        let result =
            build_rules_section_with_custom(&[], &customs(&["Rule A.", "Rule B."])).expect("build");
        assert!(result.contains("Rule A."));
        assert!(result.contains("Rule B."));
    }

    #[test]
    fn build_trims_custom_content_whitespace() {
        let result =
            build_rules_section_with_custom(&[], &custom("  trimmed content  ")).expect("build");
        // The trimmed version should appear; leading/trailing spaces should not.
        assert!(result.contains("trimmed content"));
    }

    // ── inject_rules_into_project_file_with_custom ───────────────────────────

    #[test]
    fn inject_returns_false_when_directory_is_empty() {
        let result = inject_rules_into_project_file_with_custom(
            "",
            "AGENTS.md",
            &no_rules(),
            &custom("A rule."),
        );
        assert_eq!(result, Ok(false));
    }

    #[test]
    fn inject_returns_false_when_file_does_not_exist() {
        let dir = tmp();
        let result = inject_rules_into_project_file_with_custom(
            dir.path().to_str().unwrap(),
            "MISSING.md",
            &no_rules(),
            &custom("A rule."),
        );
        assert_eq!(result, Ok(false));
    }

    #[test]
    fn inject_appends_rules_to_existing_file() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");
        fs::write(&file, "# My File\n\nUser content.").expect("write");

        let changed = inject_rules_into_project_file_with_custom(
            dir.path().to_str().unwrap(),
            "AGENTS.md",
            &no_rules(),
            &custom("Always be kind."),
        )
        .expect("inject");

        assert!(changed);
        let on_disk = fs::read_to_string(&file).expect("read");
        assert!(on_disk.contains("User content."));
        assert!(on_disk.contains("Always be kind."));
        assert!(on_disk.contains("<!-- automatic:rules:start -->"));
        assert!(on_disk.contains("<!-- automatic:rules:end -->"));
    }

    #[test]
    fn inject_replaces_existing_rules_section() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");

        // Write initial file with a rules section.
        let initial =
            "# File\n\n<!-- automatic:rules:start -->\nOld rule.\n<!-- automatic:rules:end -->\n";
        fs::write(&file, initial).expect("write");

        inject_rules_into_project_file_with_custom(
            dir.path().to_str().unwrap(),
            "AGENTS.md",
            &no_rules(),
            &custom("New rule."),
        )
        .expect("inject");

        let on_disk = fs::read_to_string(&file).expect("read");
        assert!(on_disk.contains("New rule."));
        assert!(!on_disk.contains("Old rule."));
        // No duplicate markers.
        assert_eq!(on_disk.matches("<!-- automatic:rules:start -->").count(), 1);
    }

    #[test]
    fn inject_returns_false_when_content_unchanged() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");

        // Create the file with user content first.
        fs::write(&file, "# My File\n\nUser content.").expect("write initial");

        // First inject to establish the rules section.
        inject_rules_into_project_file_with_custom(
            dir.path().to_str().unwrap(),
            "AGENTS.md",
            &no_rules(),
            &custom("Stable rule."),
        )
        .expect("first inject");

        let before = fs::read_to_string(&file).expect("read after first inject");

        // Second inject with the same rule — content is already current, should not change.
        let changed = inject_rules_into_project_file_with_custom(
            dir.path().to_str().unwrap(),
            "AGENTS.md",
            &no_rules(),
            &custom("Stable rule."),
        )
        .expect("second inject");

        let after = fs::read_to_string(&file).expect("read after second inject");
        assert!(!changed, "content should not have changed on second inject");
        assert_eq!(before, after);
    }

    #[test]
    fn inject_removes_rules_section_when_no_rules_given() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");

        let initial =
            "# File\n\n<!-- automatic:rules:start -->\nSome rule.\n<!-- automatic:rules:end -->\n";
        fs::write(&file, initial).expect("write");

        inject_rules_into_project_file_with_custom(
            dir.path().to_str().unwrap(),
            "AGENTS.md",
            &no_rules(),
            &[],
        )
        .expect("inject");

        let on_disk = fs::read_to_string(&file).expect("read");
        assert!(!on_disk.contains("<!-- automatic:rules:start -->"));
        assert!(!on_disk.contains("Some rule."));
    }

    // ── is_file_rules_current_with_custom ────────────────────────────────────

    #[test]
    fn file_with_correct_rules_is_reported_as_current() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");

        // Build and write the section we will then check against.
        let section =
            build_rules_section_with_custom(&[], &custom("My rule.")).expect("build section");
        let content = format!("# File\n\n{}\n", section);
        fs::write(&file, &content).expect("write");

        let is_current = is_file_rules_current_with_custom(dir.path(), &file, &no_rules(), &custom("My rule."))
            .expect("check");
        assert!(is_current);
    }

    #[test]
    fn file_with_stale_rules_is_reported_as_not_current() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");
        fs::write(
            &file,
            "# File\n\n<!-- automatic:rules:start -->\nOld rule.\n<!-- automatic:rules:end -->\n",
        )
        .expect("write");

        let is_current =
            is_file_rules_current_with_custom(dir.path(), &file, &no_rules(), &custom("New rule."))
                .expect("check");
        assert!(!is_current);
    }

    #[test]
    fn missing_file_is_reported_as_not_current() {
        let dir = tmp();
        let file = dir.path().join("NONEXISTENT.md");

        let is_current = is_file_rules_current_with_custom(dir.path(), &file, &no_rules(), &custom("A rule."))
            .expect("check");
        assert!(!is_current);
    }

    // ── sync_rules_to_dot_claude_rules ───────────────────────────────────────

    #[test]
    fn sync_creates_dot_claude_rules_directory() {
        let dir = tmp();
        let rules_dir = dir.path().join(".claude").join("rules");
        assert!(!rules_dir.exists());

        // No rule names → nothing to write, but dir should be created.
        sync_rules_to_dot_claude_rules(dir.path().to_str().unwrap(), &no_rules()).expect("sync");

        assert!(rules_dir.exists());
    }

    #[test]
    fn sync_with_no_rules_removes_managed_files() {
        let dir = tmp();
        let rules_dir = dir.path().join(".claude").join("rules");
        fs::create_dir_all(&rules_dir).expect("create dir");

        // Write a managed file manually.
        let managed_content =
            "<!-- managed by Automatic — do not edit by hand -->\n\nSome content.\n";
        fs::write(rules_dir.join("old-rule.md"), managed_content).expect("write managed");

        sync_rules_to_dot_claude_rules(dir.path().to_str().unwrap(), &no_rules()).expect("sync");

        // Managed file should have been removed.
        assert!(!rules_dir.join("old-rule.md").exists());
    }

    #[test]
    fn sync_does_not_remove_unmanaged_user_files() {
        let dir = tmp();
        let rules_dir = dir.path().join(".claude").join("rules");
        fs::create_dir_all(&rules_dir).expect("create dir");

        // Write a file WITHOUT the managed header.
        fs::write(rules_dir.join("user-file.md"), "# User wrote this").expect("write user file");

        sync_rules_to_dot_claude_rules(dir.path().to_str().unwrap(), &no_rules()).expect("sync");

        // User file should be untouched.
        assert!(rules_dir.join("user-file.md").exists());
    }

    // ── sync_rules_to_cursor_mdc_rules ───────────────────────────────────────

    #[test]
    fn mdc_sync_creates_cursor_rules_directory() {
        let dir = tmp();
        let rules_dir = dir.path().join(".cursor").join("rules");
        assert!(!rules_dir.exists());

        sync_rules_to_cursor_mdc_rules(dir.path().to_str().unwrap(), &no_rules()).expect("sync");

        assert!(rules_dir.exists());
    }

    #[test]
    fn mdc_sync_with_no_rules_removes_managed_files() {
        let dir = tmp();
        let rules_dir = dir.path().join(".cursor").join("rules");
        fs::create_dir_all(&rules_dir).expect("create dir");

        let managed = "---\ndescription: \"Old\"\nalwaysApply: true\nautomatic-managed: true\n---\n\nOld content.\n";
        fs::write(rules_dir.join("old-rule.mdc"), managed).expect("write managed");

        sync_rules_to_cursor_mdc_rules(dir.path().to_str().unwrap(), &no_rules()).expect("sync");

        assert!(!rules_dir.join("old-rule.mdc").exists());
    }

    #[test]
    fn mdc_sync_does_not_remove_unmanaged_user_files() {
        let dir = tmp();
        let rules_dir = dir.path().join(".cursor").join("rules");
        fs::create_dir_all(&rules_dir).expect("create dir");

        // User .mdc without the managed frontmatter key, and one with
        // frontmatter but no managed key.
        fs::write(rules_dir.join("user-plain.mdc"), "# User wrote this").expect("write");
        fs::write(
            rules_dir.join("user-fm.mdc"),
            "---\ndescription: \"Mine\"\nglobs: \"src/**\"\n---\n\nUser rule.\n",
        )
        .expect("write");

        sync_rules_to_cursor_mdc_rules(dir.path().to_str().unwrap(), &no_rules()).expect("sync");

        assert!(rules_dir.join("user-plain.mdc").exists());
        assert!(rules_dir.join("user-fm.mdc").exists());
    }

    #[test]
    fn mdc_managed_detection() {
        assert!(is_managed_mdc_content(
            "---\ndescription: \"X\"\nautomatic-managed: true\n---\n\nBody"
        ));
        assert!(!is_managed_mdc_content("# Plain markdown"));
        assert!(!is_managed_mdc_content(
            "---\ndescription: \"X\"\n---\n\nautomatic-managed: true"
        ));
    }

    #[test]
    fn mdc_render_includes_frontmatter_and_escapes_description() {
        let rendered = render_cursor_mdc_rule("My \"quoted\" rule", "Body content.");
        assert!(rendered.starts_with("---\n"));
        assert!(rendered.contains("description: \"My \\\"quoted\\\" rule\""));
        assert!(rendered.contains("alwaysApply: true"));
        assert!(rendered.contains("automatic-managed: true"));
        assert!(rendered.ends_with("Body content.\n"));
        assert!(is_managed_mdc_content(&rendered));
    }

    #[test]
    fn mdc_sync_writes_library_rule_and_reports_current() {
        let home = tempfile::tempdir().expect("home tempdir");
        crate::core::paths::with_test_home(home.path().to_path_buf(), || {
            let rules_lib = crate::core::rules::get_rules_dir().expect("rules dir");
            fs::create_dir_all(&rules_lib).expect("create library rules dir");
            fs::write(
                rules_lib.join("my-rule.json"),
                r#"{"name":"My Rule","content":"Always be testing."}"#,
            )
            .expect("write library rule");

            let dir = tempfile::tempdir().expect("tempdir");
            let project_dir = dir.path().to_str().unwrap();
            let rule_names = vec!["my-rule".to_string()];

            let touched = sync_rules_to_cursor_mdc_rules(project_dir, &rule_names).expect("sync");
            assert_eq!(touched.len(), 1);

            let on_disk =
                fs::read_to_string(dir.path().join(".cursor/rules/my-rule.mdc")).expect("read");
            assert!(on_disk.contains("description: \"My Rule\""));
            assert!(on_disk.contains("Always be testing."));

            // Reported current after sync, and idempotent.
            assert!(is_cursor_mdc_rules_current(project_dir, &rule_names).expect("check"));
            let touched2 =
                sync_rules_to_cursor_mdc_rules(project_dir, &rule_names).expect("re-sync");
            assert!(touched2.is_empty());

            // Modifying the managed file flips the check.
            fs::write(
                dir.path().join(".cursor/rules/my-rule.mdc"),
                "---\nautomatic-managed: true\n---\ntampered",
            )
            .expect("tamper");
            assert!(!is_cursor_mdc_rules_current(project_dir, &rule_names).expect("check"));
        });
    }

    // ── strip_index_section ──────────────────────────────────────────────────

    #[test]
    fn strip_index_removes_markers_and_content() {
        let content = "# Header\n\n<!-- automatic:index:start -->\n## Agent Instructions\n\nSome index.\n<!-- automatic:index:end -->\n\nTrailing.";
        let result = strip_index_section(content);
        assert!(!result.contains("<!-- automatic:index:start -->"));
        assert!(!result.contains("Some index."));
        assert!(result.contains("# Header"));
        assert!(result.contains("Trailing."));
    }

    #[test]
    fn strip_index_leaves_content_without_markers_unchanged() {
        let content = "# My file\n\nNo index here.";
        assert_eq!(strip_index_section(content), content);
    }

    #[test]
    fn strip_index_is_idempotent() {
        let content =
            "# File\n\n<!-- automatic:index:start -->\nindex\n<!-- automatic:index:end -->";
        let once = strip_index_section(content);
        let twice = strip_index_section(&once);
        assert_eq!(once, twice);
    }

    // ── build_index_section ──────────────────────────────────────────────────

    #[test]
    fn build_index_returns_empty_when_no_rules_and_no_custom() {
        let result = build_index_section(&[], &[]);
        assert_eq!(result, "");
    }

    #[test]
    fn build_index_wraps_rule_names_in_markers() {
        let rules = vec!["my-rule".to_string()];
        let result = build_index_section(&rules, &[]);
        assert!(result.starts_with("<!-- automatic:index:start -->"));
        assert!(result.ends_with("<!-- automatic:index:end -->"));
        assert!(result.contains(".automatic/instructions/my-rule.md"));
        assert!(result.contains("My Rule"));
    }

    #[test]
    fn build_index_includes_custom_rules() {
        use crate::core::CustomRule;
        let custom = vec![CustomRule {
            name: "My Custom Rule".to_string(),
            content: "Some rule content.".to_string(),
        }];
        let result = build_index_section(&[], &custom);
        assert!(result.contains(".automatic/instructions/custom-my-custom-rule.md"));
        assert!(result.contains("My Custom Rule"));
    }

    #[test]
    fn build_index_skips_empty_custom_rules() {
        use crate::core::CustomRule;
        let custom = vec![CustomRule {
            name: "Empty Rule".to_string(),
            content: "".to_string(),
        }];
        let result = build_index_section(&[], &custom);
        assert_eq!(result, "");
    }

    #[test]
    fn build_index_collapses_duplicate_rule_names() {
        // Pins the defensive contract: even if a caller hands us a list
        // with duplicates (bypassing `ensure_automatic_rules`), the rendered
        // index must list each rule once.
        let rules = vec![
            "automatic-process".to_string(),
            "automatic-process".to_string(),
        ];
        let result = build_index_section(&rules, &[]);
        let occurrences = result.matches("automatic-process.md").count();
        assert_eq!(
            occurrences, 1,
            "duplicate rule names must collapse to a single index entry; got: {}",
            result
        );
    }

    // ── sync_rules_to_automatic_instructions ────────────────────────────────

    #[test]
    fn sync_creates_automatic_instructions_directory() {
        let dir = tmp();
        sync_rules_to_automatic_instructions(dir.path().to_str().unwrap(), &no_rules(), &[], &HashSet::new())
            .expect("sync");
        assert!(dir.path().join(".automatic").join("instructions").exists());
    }

    #[test]
    fn sync_instructions_removes_stale_managed_files() {
        let dir = tmp();
        let instructions_dir = dir.path().join(".automatic").join("instructions");
        fs::create_dir_all(&instructions_dir).expect("create dir");

        // Write a managed file that won't be in the new rule set.
        let managed_content =
            "<!-- managed by Automatic — do not edit by hand -->\n\nOld content.\n";
        fs::write(instructions_dir.join("old-rule.md"), managed_content).expect("write");

        sync_rules_to_automatic_instructions(dir.path().to_str().unwrap(), &no_rules(), &[], &HashSet::new())
            .expect("sync");

        assert!(!instructions_dir.join("old-rule.md").exists());
    }

    #[test]
    fn sync_instructions_does_not_remove_unmanaged_user_files() {
        let dir = tmp();
        let instructions_dir = dir.path().join(".automatic").join("instructions");
        fs::create_dir_all(&instructions_dir).expect("create dir");

        // Write a file WITHOUT the managed header.
        fs::write(instructions_dir.join("user-file.md"), "# User wrote this").expect("write");

        sync_rules_to_automatic_instructions(dir.path().to_str().unwrap(), &no_rules(), &[], &HashSet::new())
            .expect("sync");

        assert!(instructions_dir.join("user-file.md").exists());
    }

    #[test]
    fn sync_instructions_keeps_a_traversal_rule_name_inside_the_directory() {
        let dir = tmp();
        let project = dir.path().join("project");
        fs::create_dir_all(&project).expect("create project");
        let rules = vec![crate::core::CustomRule {
            name: "../../evil".into(),
            content: "Rule body".into(),
        }];

        sync_rules_to_automatic_instructions(
            project.to_str().unwrap(),
            &no_rules(),
            &rules,
            &HashSet::new(),
        )
        .expect("sync");

        let instructions_dir = project.join(".automatic").join("instructions");
        assert!(instructions_dir.join("custom-evil.md").is_file());
        assert!(!dir.path().join("evil.md").exists());
        assert!(!project.join("evil.md").exists());
    }

    #[test]
    fn sync_instructions_refuses_a_rule_name_with_no_slug() {
        let dir = tmp();
        let rules = vec![crate::core::CustomRule {
            name: "../..".into(),
            content: "Rule body".into(),
        }];

        let err = sync_rules_to_automatic_instructions(
            dir.path().to_str().unwrap(),
            &no_rules(),
            &rules,
            &HashSet::new(),
        )
        .expect_err("a rule with an empty slug must be refused");

        assert!(err.contains("Custom rule"), "{err}");
        assert!(!dir.path().join(".automatic").exists(), "nothing is written");
    }

    // ── inject_index_into_project_file ──────────────────────────────────────

    #[test]
    fn inject_index_appends_index_to_existing_file() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");
        fs::write(&file, "# My File\n\nUser content.").expect("write");

        inject_index_into_project_file(dir.path().to_str().unwrap(), "AGENTS.md", &no_rules(), &[])
            .expect("inject");

        // No rules and no custom → index section should not be present.
        let on_disk = fs::read_to_string(&file).expect("read");
        assert!(!on_disk.contains("<!-- automatic:index:start -->"));
        assert!(on_disk.contains("User content."));
    }

    #[test]
    fn inject_index_replaces_existing_index_section() {
        let dir = tmp();
        let file = dir.path().join("AGENTS.md");
        let initial = "# File\n\n<!-- automatic:index:start -->\n## Agent Instructions\n\nOld index.\n<!-- automatic:index:end -->\n";
        fs::write(&file, initial).expect("write");

        // No rules in this call → index section is removed.
        inject_index_into_project_file(dir.path().to_str().unwrap(), "AGENTS.md", &no_rules(), &[])
            .expect("inject");

        let on_disk = fs::read_to_string(&file).expect("read");
        assert!(!on_disk.contains("<!-- automatic:index:start -->"));
        assert!(!on_disk.contains("Old index."));
        assert!(on_disk.contains("# File"));
    }

    // ── custom_rule_slug ─────────────────────────────────────────────────────

    #[test]
    fn slugify_lowercases_and_replaces_spaces() {
        assert_eq!(custom_rule_slug("My Custom Rule"), "my-custom-rule");
    }

    #[test]
    fn slugify_removes_consecutive_separators() {
        assert_eq!(custom_rule_slug("foo  bar"), "foo-bar");
    }

    // ── machine_name_to_display ──────────────────────────────────────────────

    #[test]
    fn machine_name_to_display_capitalises_words() {
        assert_eq!(
            machine_name_to_display("automatic-service"),
            "Automatic Service"
        );
    }

    #[test]
    fn machine_name_to_display_handles_single_word() {
        assert_eq!(machine_name_to_display("coding"), "Coding");
    }

    // ── Rules folder mode ─────────────────────────────────────────

    #[test]
    fn rules_folder_block_round_trips_through_groups_and_strip() {
        let _home = crate::core::temp_test_home();
        crate::core::save_rule("team-style", "Team style", "Use short names.").unwrap();
        let rules = vec!["team-style".to_string(), "missing-rule".to_string()];
        let composed =
            compose_with_rules_folder("# Mine\n", &rules, &custom("Be kind.")).unwrap();

        assert!(composed.starts_with("# Mine\n\n<!-- automatic:rules-folder:start -->"));
        assert!(composed.contains("* .automatic/rules/team-style.md"));
        assert!(
            !composed.contains("missing-rule"),
            "a rule with no file is not listed"
        );
        assert!(composed.contains("<!-- automatic:rules:start -->\nBe kind.\n"));
        assert_eq!(user_content_of(&composed).trim(), "# Mine");
        // The groups step keeps the block, so sync settles in one pass.
        assert_eq!(compose_with_groups(&composed, "p", "/tmp", &[]), composed);
        assert_eq!(
            compose_with_rules_folder(&composed, &rules, &custom("Be kind.")).unwrap(),
            composed
        );
        // Inline mode removes the block.
        let inline = compose_with_rules(&composed, &rules, &[]).unwrap();
        assert!(!inline.contains("automatic:rules-folder"));
        assert!(inline.contains("Use short names."));
    }

    #[test]
    fn rules_folder_with_no_rule_files_writes_no_block_or_folder() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        let rules = vec!["missing-rule".to_string()];
        assert_eq!(build_rules_folder_section(&rules), "");
        let touched =
            sync_rules_to_rules_folder(dir.path().to_str().unwrap(), &rules, true).unwrap();
        assert!(touched.is_empty());
        assert!(!dir.path().join(".automatic").exists());
        assert!(is_rules_folder_current(dir.path().to_str().unwrap(), &rules));
    }
}
