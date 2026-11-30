use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::*;

// ── Contexts ─────────────────────────────────────────────────────────────────
//
// A context is a named collection of sources that agents read on demand
// through the MCP server. Nothing from a context is written into a project.
//
// Storage:
//   ~/.automatic/library/contexts/{slug}.json                    the context
//   ~/.automatic/library/contexts/{slug}/sources/{id}/{path}.md  documentation pages
//
// A context is either local (its sources are defined here) or cloud (a
// pointer to a webapp context, read through the webapp API). The source
// shape (`id`, `kind`, `config`) matches the webapp's so sources can later
// become separate, reusable entities without a data migration.
//
// Projects attach contexts by slug in `Project::contexts`. Groups attach them
// in `ProjectGroup::contexts`, and `reconcile_group_contexts` copies a
// group's contexts into each member project with provenance, the same way
// profiles materialise their entries. Profiles list contexts too, and
// `reconcile_project_profiles` records them in `Project::profile_contributions`.
// Neither kind of provider removes a slug the other still holds.

/// Slug grammar shared with the webapp's library and context slugs.
pub const CONTEXT_SLUG_MAX_LENGTH: usize = 128;
pub const CONTEXT_DISPLAY_NAME_MAX_LENGTH: usize = 128;
pub const CONTEXT_DESCRIPTION_MAX_LENGTH: usize = 2000;

/// Documentation page limits, matching the webapp's OKF document limits so a
/// local documentation source can later be pushed to the cloud unchanged.
pub const DOCUMENT_PATH_MAX_LENGTH: usize = 512;
pub const DOCUMENT_PATH_MAX_SEGMENTS: usize = 10;
pub const DOCUMENT_MAX_BYTES: usize = 512_000;
pub const DOCUMENTS_PER_SOURCE_MAX: usize = 2000;

const CLOUD_CONTEXT_ID_PREFIX: &str = "ctx_";
const CLOUD_SOURCE_ID_PREFIX: &str = "src_";

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct Context {
    pub slug: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(flatten)]
    pub body: ContextBody,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

/// Where a context's sources are defined.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "location", rename_all = "snake_case")]
pub enum ContextBody {
    Local {
        #[serde(default)]
        sources: Vec<ContextSource>,
    },
    /// A webapp context. Its sources live in the cloud and are listed and
    /// read through the webapp API with the signed-in account.
    Cloud { context_id: String },
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct ContextSource {
    /// Unique within the context. Uses the slug grammar.
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(flatten)]
    pub spec: SourceSpec,
    /// Set when an agent linked this source over MCP, until the user keeps
    /// or edits it in the app. Agent-added web pages may only reach public
    /// addresses while this is set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added_by_agent: bool,
}

/// A source's kind and its kind-specific configuration. Serialised as
/// `{"kind": "...", "config": {...}}`, the webapp's source shape.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "kind", content = "config", rename_all = "snake_case")]
pub enum SourceSpec {
    /// Markdown pages stored by Automatic under the context's directory.
    Documentation,
    /// A file or directory on this machine, read when an agent asks for it.
    Local(LocalSourceConfig),
    /// An HTTP(S) resource fetched on demand and cached for `ttl_secs`.
    Url(UrlSourceConfig),
    /// A webapp source, read through the webapp API.
    Cloud(CloudSourceConfig),
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct LocalSourceConfig {
    /// Absolute path to a file or directory.
    pub path: String,
    /// Glob patterns, relative to `path`, selecting which files in a
    /// directory are exposed. Empty means the default text-document set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct UrlSourceConfig {
    pub url: String,
    /// Seconds a fetched copy stays fresh. `0` fetches on every read.
    #[serde(default = "default_url_ttl_secs")]
    pub ttl_secs: u64,
}

pub const DEFAULT_URL_TTL_SECS: u64 = 3600;

fn default_url_ttl_secs() -> u64 {
    DEFAULT_URL_TTL_SECS
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct CloudSourceConfig {
    /// Webapp source id (`src_...`).
    pub source_id: String,
}

impl Context {
    /// The context's sources, or `None` for a cloud context, whose sources
    /// are only known to the webapp.
    pub fn local_sources(&self) -> Option<&[ContextSource]> {
        match &self.body {
            ContextBody::Local { sources } => Some(sources),
            ContextBody::Cloud { .. } => None,
        }
    }

    pub fn find_source(&self, source_id: &str) -> Option<&ContextSource> {
        self.local_sources()?.iter().find(|s| s.id == source_id)
    }
}

// ── Validation ───────────────────────────────────────────────────────────────

/// `^[a-z0-9][a-z0-9._-]*$`, at most 128 characters. The leading
/// alphanumeric rules out `.` and `..`, so a valid slug is always a safe
/// file-name component.
pub fn is_valid_context_slug(slug: &str) -> bool {
    let mut chars = slug.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    slug.len() <= CONTEXT_SLUG_MAX_LENGTH
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars.all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_' || c == '-'
        })
}

fn is_valid_cloud_id(id: &str, prefix: &str) -> bool {
    id.len() > prefix.len()
        && id.len() <= 128
        && id.starts_with(prefix)
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn validate_context(context: &Context) -> Result<(), String> {
    if !is_valid_context_slug(&context.slug) {
        return Err(format!(
            "Invalid context slug '{}': use lowercase letters, digits, '.', '_' and '-', \
             starting with a letter or digit, at most {} characters",
            context.slug, CONTEXT_SLUG_MAX_LENGTH
        ));
    }
    if context.display_name.chars().count() > CONTEXT_DISPLAY_NAME_MAX_LENGTH {
        return Err(format!(
            "Context '{}': display name is longer than {} characters",
            context.slug, CONTEXT_DISPLAY_NAME_MAX_LENGTH
        ));
    }
    if context.description.chars().count() > CONTEXT_DESCRIPTION_MAX_LENGTH {
        return Err(format!(
            "Context '{}': description is longer than {} characters",
            context.slug, CONTEXT_DESCRIPTION_MAX_LENGTH
        ));
    }
    match &context.body {
        ContextBody::Cloud { context_id } => {
            if !is_valid_cloud_id(context_id, CLOUD_CONTEXT_ID_PREFIX) {
                return Err(format!(
                    "Context '{}': cloud context id '{}' must look like 'ctx_...'",
                    context.slug, context_id
                ));
            }
        }
        ContextBody::Local { sources } => {
            let mut seen = std::collections::HashSet::new();
            for source in sources {
                if !seen.insert(source.id.as_str()) {
                    return Err(format!(
                        "Context '{}': duplicate source id '{}'",
                        context.slug, source.id
                    ));
                }
                validate_source(source)
                    .map_err(|e| format!("Context '{}': {}", context.slug, e))?;
            }
        }
    }
    Ok(())
}

fn validate_source(source: &ContextSource) -> Result<(), String> {
    if !is_valid_context_slug(&source.id) {
        return Err(format!(
            "invalid source id '{}': use the same rules as a context slug",
            source.id
        ));
    }
    if source.display_name.chars().count() > CONTEXT_DISPLAY_NAME_MAX_LENGTH {
        return Err(format!(
            "source '{}': display name is longer than {} characters",
            source.id, CONTEXT_DISPLAY_NAME_MAX_LENGTH
        ));
    }
    match &source.spec {
        SourceSpec::Documentation => Ok(()),
        SourceSpec::Local(config) => validate_local_config(&source.id, config),
        SourceSpec::Url(config) => validate_url_config(&source.id, config),
        SourceSpec::Cloud(config) => {
            if is_valid_cloud_id(&config.source_id, CLOUD_SOURCE_ID_PREFIX) {
                Ok(())
            } else {
                Err(format!(
                    "source '{}': cloud source id '{}' must look like 'src_...'",
                    source.id, config.source_id
                ))
            }
        }
    }
}

fn validate_local_config(source_id: &str, config: &LocalSourceConfig) -> Result<(), String> {
    if !Path::new(&config.path).is_absolute() {
        return Err(format!(
            "source '{}': local path '{}' must be absolute",
            source_id, config.path
        ));
    }
    for pattern in &config.include {
        glob::Pattern::new(pattern).map_err(|e| {
            format!(
                "source '{}': invalid include pattern '{}': {}",
                source_id, pattern, e
            )
        })?;
    }
    Ok(())
}

fn validate_url_config(source_id: &str, config: &UrlSourceConfig) -> Result<(), String> {
    let parsed = url::Url::parse(&config.url)
        .map_err(|e| format!("source '{}': invalid URL '{}': {}", source_id, config.url, e))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(format!(
            "source '{}': URL must use http or https, not '{}'",
            source_id,
            parsed.scheme()
        ));
    }
    // Context files are plain JSON in the library, so a credential in the
    // URL would sit on disk in clear text. Authenticated URLs need a
    // keychain-backed design first.
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(format!(
            "source '{}': URLs with embedded credentials are not supported",
            source_id
        ));
    }
    Ok(())
}

/// Check a documentation page path against the webapp's OKF path rules:
/// relative, `/`-separated, ending in `.md`, each segment starting with an
/// alphanumeric and using only alphanumerics, `.`, `_` and `-`.
pub fn validate_document_path(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > DOCUMENT_PATH_MAX_LENGTH {
        return Err(format!(
            "Document path must be 1 to {} characters",
            DOCUMENT_PATH_MAX_LENGTH
        ));
    }
    if !path.ends_with(".md") {
        return Err(format!("Document path '{}' must end in .md", path));
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > DOCUMENT_PATH_MAX_SEGMENTS {
        return Err(format!(
            "Document path '{}' has more than {} segments",
            path, DOCUMENT_PATH_MAX_SEGMENTS
        ));
    }
    for segment in segments {
        let mut chars = segment.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-');
        if !valid || segment.contains("..") {
            return Err(format!(
                "Document path '{}' has an invalid segment '{}'",
                path, segment
            ));
        }
    }
    Ok(())
}

// ── Storage ──────────────────────────────────────────────────────────────────

pub fn get_contexts_dir() -> Result<PathBuf, String> {
    Ok(get_library_dir()?.join("contexts"))
}

fn context_file(dir: &Path, slug: &str) -> PathBuf {
    dir.join(format!("{}.json", slug))
}

/// Directory holding everything a context stores besides its JSON file.
fn context_data_dir(dir: &Path, slug: &str) -> PathBuf {
    dir.join(slug)
}

fn documentation_dir(dir: &Path, slug: &str, source_id: &str) -> PathBuf {
    context_data_dir(dir, slug).join("sources").join(source_id)
}

pub fn list_contexts() -> Result<Vec<String>, String> {
    let dir = get_contexts_dir()?;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&dir)
        .map_err(|e| format!("Failed to read contexts dir {}: {}", dir.display(), e))?;
    let mut slugs: Vec<String> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| path.file_stem().and_then(|s| s.to_str()).map(String::from))
        .filter(|stem| is_valid_context_slug(stem))
        .collect();
    slugs.sort();
    Ok(slugs)
}

pub fn context_exists(slug: &str) -> Result<bool, String> {
    if !is_valid_context_slug(slug) {
        return Ok(false);
    }
    Ok(context_file(&get_contexts_dir()?, slug).is_file())
}

pub fn read_context(slug: &str) -> Result<Context, String> {
    if !is_valid_context_slug(slug) {
        return Err(format!("Invalid context slug '{}'", slug));
    }
    let path = context_file(&get_contexts_dir()?, slug);
    if !path.is_file() {
        return Err(format!("Context '{}' not found", slug));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read context '{}': {}", slug, e))?;
    let context: Context = serde_json::from_str(&raw)
        .map_err(|e| format!("Context '{}' is not valid: {}", slug, e))?;
    if context.slug != slug {
        return Err(format!(
            "Context file '{}.json' declares slug '{}'",
            slug, context.slug
        ));
    }
    Ok(context)
}

/// Validate and write a context. Sets `updated_at`, and `created_at` when it
/// is empty. Documentation pages for sources the context no longer lists
/// are left on disk; `delete_context` removes them with the context.
pub fn save_context(context: Context) -> Result<Context, String> {
    validate_context(&context)?;
    // A slug going live must not inherit a decision made about an earlier
    // context, such as one a read-only project kept through a rename.
    if !context_file(&get_contexts_dir()?, &context.slug).exists() {
        decisions_updated(forget_context_everywhere(&context.slug))?;
    }
    write_context(context)
}

fn write_context(mut context: Context) -> Result<Context, String> {
    validate_context(&context)?;
    let now = chrono::Utc::now().to_rfc3339();
    if context.created_at.is_empty() {
        context.created_at = now.clone();
    }
    context.updated_at = now;

    let dir = get_contexts_dir()?;
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create contexts dir {}: {}", dir.display(), e))?;
    let pretty = serde_json::to_string_pretty(&context).map_err(|e| e.to_string())?;
    fs::write(context_file(&dir, &context.slug), pretty)
        .map_err(|e| format!("Failed to write context '{}': {}", context.slug, e))?;
    Ok(context)
}

/// Delete a context, its stored documentation pages, and every reference to
/// it from projects and groups. Returns the projects and groups that
/// changed.
pub fn delete_context(slug: &str) -> Result<ContextReferences, String> {
    if !is_valid_context_slug(slug) {
        return Err(format!("Invalid context slug '{}'", slug));
    }
    // First, and fatal: a later context on this slug must not inherit a
    // decision. The pending list must be read before that decision goes.
    let pending = projects_with_pending_context(slug)?;
    decisions_updated(forget_context_everywhere(slug))?;
    let dir = get_contexts_dir()?;
    let file = context_file(&dir, slug);
    if file.exists() {
        fs::remove_file(&file)
            .map_err(|e| format!("Failed to delete context '{}': {}", slug, e))?;
    }
    let data = context_data_dir(&dir, slug);
    if data.exists() {
        fs::remove_dir_all(&data)
            .map_err(|e| format!("Failed to delete stored pages for '{}': {}", slug, e))?;
    }
    rewrite_context_references(slug, None, &pending)
}

/// Rename a context's slug, move its stored pages, and update every project
/// and group that references it.
pub fn rename_context(old_slug: &str, new_slug: &str) -> Result<ContextReferences, String> {
    if old_slug == new_slug {
        return Ok(ContextReferences::default());
    }
    if !is_valid_context_slug(new_slug) {
        return Err(format!("Invalid context slug '{}'", new_slug));
    }
    let mut context = read_context(old_slug)?;
    let dir = get_contexts_dir()?;
    if context_file(&dir, new_slug).exists() || context_data_dir(&dir, new_slug).exists() {
        return Err(format!("A context named '{}' already exists", new_slug));
    }

    let pending = projects_with_pending_context(old_slug)?;
    decisions_updated(forget_context_everywhere(new_slug))?;
    rename_decisions_first(old_slug, new_slug, rename_context_decisions)?;

    context.slug = new_slug.to_string();
    if let Err(e) = move_context_files(&dir, old_slug, new_slug, context) {
        restore_context_decisions(old_slug, new_slug);
        return Err(e);
    }
    rewrite_context_references(old_slug, Some(new_slug), &pending)
}

/// Run the decision sweep of a rename. A partial failure undoes the pointers
/// that did change, so no project holds a decision for a context that never
/// took the new slug.
fn rename_decisions_first(
    old_slug: &str,
    new_slug: &str,
    sweep: impl Fn(&str, &str) -> Vec<(String, String)>,
) -> Result<(), String> {
    let failures = sweep(old_slug, new_slug);
    if !failures.is_empty() {
        restore_context_decisions(old_slug, new_slug);
    }
    decisions_updated(failures)
}

fn move_context_files(
    dir: &Path,
    old_slug: &str,
    new_slug: &str,
    context: Context,
) -> Result<(), String> {
    let old_data = context_data_dir(dir, old_slug);
    if old_data.exists() {
        fs::rename(&old_data, context_data_dir(dir, new_slug))
            .map_err(|e| format!("Failed to move stored pages for '{}': {}", old_slug, e))?;
    }
    // Not `save_context`: the decisions already moved to this slug.
    write_context(context)?;
    fs::remove_file(context_file(dir, old_slug))
        .map_err(|e| format!("Failed to remove old context file '{}': {}", old_slug, e))
}

/// Checkouts where `slug` is pending. They never took it, so a delete or rename
/// leaves their committed config alone, as for a pending profile.
fn projects_with_pending_context(slug: &str) -> Result<Vec<String>, String> {
    let mut pending = Vec::new();
    for ident in list_project_idents()? {
        if read_project_parsed(&ident).is_ok_and(|p| p.pending_contexts.iter().any(|s| s == slug)) {
            pending.push(ident);
        }
    }
    Ok(pending)
}

/// Turn the failures of a decision sweep into an error.
fn decisions_updated(failures: Vec<(String, String)>) -> Result<(), String> {
    if failures.is_empty() {
        return Ok(());
    }
    let failed: Vec<String> =
        failures.iter().map(|(project, error)| format!("'{}': {}", project, error)).collect();
    Err(format!("Could not update the context decisions of {}", failed.join("; ")))
}

// ── Documentation pages ──────────────────────────────────────────────────────

fn documentation_source_dir(slug: &str, source_id: &str) -> Result<PathBuf, String> {
    let context = read_context(slug)?;
    match context.find_source(source_id).map(|s| &s.spec) {
        Some(SourceSpec::Documentation) => {
            Ok(documentation_dir(&get_contexts_dir()?, slug, source_id))
        }
        Some(_) => Err(format!(
            "Source '{}' in context '{}' is not a documentation source",
            source_id, slug
        )),
        None => Err(format!(
            "Context '{}' has no source '{}'",
            slug, source_id
        )),
    }
}

/// Every page path in a documentation source, sorted.
pub fn list_documentation_pages(slug: &str, source_id: &str) -> Result<Vec<String>, String> {
    let root = documentation_source_dir(slug, source_id)?;
    list_pages_in(&root)
}

fn list_pages_in(root: &Path) -> Result<Vec<String>, String> {
    let mut pages = Vec::new();
    if root.is_dir() {
        collect_pages(root, root, 0, &mut pages)?;
    }
    pages.sort();
    Ok(pages)
}

fn collect_pages(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) -> Result<(), String> {
    if depth >= DOCUMENT_PATH_MAX_SEGMENTS {
        return Ok(());
    }
    let entries =
        fs::read_dir(dir).map_err(|e| format!("Failed to read {}: {}", dir.display(), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_pages(root, &path, depth + 1, out)?;
        } else if file_type.is_file() {
            let Some(relative) = relative_slash_path(root, &path) else {
                continue;
            };
            // Files dropped in by hand that break the path rules are not
            // pages; listing them would offer paths that reads then refuse.
            if validate_document_path(&relative).is_ok() {
                out.push(relative);
            }
        }
    }
    Ok(())
}

fn relative_slash_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = relative
        .components()
        .map(|c| match c {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    Some(parts?.join("/"))
}

pub fn read_documentation_page(slug: &str, source_id: &str, path: &str) -> Result<String, String> {
    validate_document_path(path)?;
    let file = documentation_source_dir(slug, source_id)?.join(path);
    if !file.is_file() {
        return Err(format!(
            "Page '{}' not found in source '{}' of context '{}'",
            path, source_id, slug
        ));
    }
    fs::read_to_string(&file).map_err(|e| format!("Failed to read page '{}': {}", path, e))
}

pub fn write_documentation_page(
    slug: &str,
    source_id: &str,
    path: &str,
    content: &str,
) -> Result<(), String> {
    validate_document_path(path)?;
    if content.len() > DOCUMENT_MAX_BYTES {
        return Err(format!(
            "Page '{}' is {} bytes; the limit is {}",
            path,
            content.len(),
            DOCUMENT_MAX_BYTES
        ));
    }
    let root = documentation_source_dir(slug, source_id)?;
    let file = root.join(path);
    if !file.exists() && list_pages_in(&root)?.len() >= DOCUMENTS_PER_SOURCE_MAX {
        return Err(format!(
            "Source '{}' already holds the maximum of {} pages",
            source_id, DOCUMENTS_PER_SOURCE_MAX
        ));
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
    }
    fs::write(&file, content).map_err(|e| format!("Failed to write page '{}': {}", path, e))
}

pub fn delete_documentation_page(slug: &str, source_id: &str, path: &str) -> Result<(), String> {
    validate_document_path(path)?;
    let root = documentation_source_dir(slug, source_id)?;
    let file = root.join(path);
    if file.exists() {
        fs::remove_file(&file).map_err(|e| format!("Failed to delete page '{}': {}", path, e))?;
    }
    remove_empty_folders(&root, &file);
    Ok(())
}

/// Move or rename a page within one documentation source. Folders exist
/// only while they hold a page, so missing folders at `to` are created and
/// folders left empty at `from` are removed. Refuses to overwrite a page.
pub fn move_documentation_page(slug: &str, source_id: &str, from: &str, to: &str) -> Result<(), String> {
    validate_document_path(from)?;
    validate_document_path(to)?;
    if from == to {
        return Ok(());
    }
    let root = documentation_source_dir(slug, source_id)?;
    let source = root.join(from);
    let target = root.join(to);
    if !source.is_file() {
        return Err(format!("Page '{}' not found in source '{}'", from, source_id));
    }
    if target.exists() {
        return Err(format!("A page already exists at '{}'", to));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
    }
    fs::rename(&source, &target)
        .map_err(|e| format!("Failed to move page '{}' to '{}': {}", from, to, e))?;
    remove_empty_folders(&root, &source);
    Ok(())
}

/// Remove the now-empty folders between `removed`'s parent and `root`.
/// Best effort: a folder that still holds anything, or cannot be removed,
/// stops the walk and is left in place.
fn remove_empty_folders(root: &Path, removed: &Path) {
    let mut dir = removed.parent();
    while let Some(current) = dir {
        if current == root || !current.starts_with(root) {
            break;
        }
        if fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
}

// ── Agent-facing writes ──────────────────────────────────────────────────────
//
// Agents create contexts and write pages through MCP by title and folder,
// the way the app's UI does. They never add linked material (folders,
// files, URLs, cloud sources): which paths and addresses get read stays the
// user's choice.

/// The id of the pages source a new context gets.
pub const PAGES_SOURCE_ID: &str = "pages";

/// Turn a title into a page path segment (`Setup guide` → `setup-guide`).
/// Mirrors `segmentFromTitle` in the frontend's `pageTree.ts`.
pub fn segment_from_title(title: &str) -> String {
    let lower = title.to_lowercase();
    let mut out = String::new();
    let mut in_gap = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_' || c == '-' {
            if in_gap && !out.is_empty() {
                out.push('-');
            }
            in_gap = false;
            out.push(c);
        } else {
            in_gap = true;
        }
    }
    let trimmed = out.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    let mut segment = trimmed.trim_end_matches('-').to_string();
    while segment.contains("..") {
        segment = segment.replace("..", ".");
    }
    let segment: String = segment.chars().take(64).collect();
    let segment = segment.trim_end_matches('-').to_string();
    if segment.is_empty() {
        "untitled".to_string()
    } else {
        segment
    }
}

/// `folder/segment.md` for a title. `folder` may use display names
/// ("Guides/Troubleshooting"); each part becomes a segment.
pub fn page_path_for(folder: Option<&str>, title: &str) -> String {
    let mut parts: Vec<String> = folder
        .unwrap_or("")
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(segment_from_title)
        .collect();
    parts.push(format!("{}.md", segment_from_title(title)));
    parts.join("/")
}

/// Frontmatter the webapp expects, plus a body, for a new page.
pub fn new_page_content(title: &str, body: &str) -> String {
    let title = title.replace(['\r', '\n'], " ");
    let title = title.trim();
    let quoted = serde_json::to_string(if title.is_empty() { "Untitled" } else { title })
        .unwrap_or_else(|_| "\"Untitled\"".to_string());
    format!("---\ntype: page\ntitle: {}\n---\n\n{}", quoted, body)
}

/// Split `---\n...\n---\n` frontmatter from the rest of a page.
fn split_frontmatter(content: &str) -> (&str, &str) {
    if let Some(rest) = content.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---\n") {
            let split = 4 + end + 5;
            return (&content[..split], &content[split..]);
        }
    }
    ("", content)
}

/// Create a local context from a name, with a pages source ready. The slug
/// is derived from the name and made unique.
pub fn create_local_context(name: &str, description: &str) -> Result<Context, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the context a name".to_string());
    }
    let existing = list_contexts()?;
    let derived = segment_from_title(name).replace('.', "-");
    let base = if is_valid_context_slug(&derived) && derived != "untitled" {
        derived
    } else {
        "context".to_string()
    };
    let mut slug = base.clone();
    let mut i = 2;
    while existing.contains(&slug) {
        slug = format!("{}-{}", base, i);
        i += 1;
    }
    save_context(Context {
        slug,
        display_name: name.to_string(),
        description: description.trim().to_string(),
        body: ContextBody::Local {
            sources: vec![ContextSource {
                id: PAGES_SOURCE_ID.to_string(),
                display_name: String::new(),
                description: String::new(),
                spec: SourceSpec::Documentation,
                added_by_agent: false,
            }],
        },
        created_at: String::new(),
        updated_at: String::new(),
    })
}

/// The context's pages source, adding one when it has none. Cloud contexts
/// have no local pages.
pub fn ensure_pages_source(slug: &str) -> Result<String, String> {
    let mut context = read_context(slug)?;
    let ContextBody::Local { sources } = &mut context.body else {
        return Err(format!(
            "Context '{}' lives in the Automatic cloud; edit its pages in the web app",
            slug
        ));
    };
    if let Some(existing) = sources.iter().find(|s| s.spec == SourceSpec::Documentation) {
        return Ok(existing.id.clone());
    }
    let mut id = PAGES_SOURCE_ID.to_string();
    let mut i = 2;
    while sources.iter().any(|s| s.id == id) {
        id = format!("{}-{}", PAGES_SOURCE_ID, i);
        i += 1;
    }
    sources.push(ContextSource {
        id: id.clone(),
        display_name: String::new(),
        description: String::new(),
        spec: SourceSpec::Documentation,
        added_by_agent: false,
    });
    save_context(context)?;
    Ok(id)
}

/// Where a page write goes: an existing path, or a title in a folder.
pub enum PageTarget<'a> {
    Path(&'a str),
    Title { folder: Option<&'a str>, title: &'a str },
}

/// Create or replace a page and return its path. `body` is Markdown; the
/// webapp frontmatter is added for new pages and kept for existing ones,
/// unless `body` brings its own.
pub fn write_context_page(slug: &str, target: PageTarget, body: &str) -> Result<String, String> {
    let source_id = ensure_pages_source(slug)?;
    let (path, title) = match target {
        PageTarget::Path(path) => {
            let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".md");
            (path.to_string(), stem.replace(['-', '_'], " "))
        }
        PageTarget::Title { folder, title } => (page_path_for(folder, title), title.to_string()),
    };
    validate_document_path(&path)?;
    let content = if body.starts_with("---\n") {
        body.to_string()
    } else {
        match read_documentation_page(slug, &source_id, &path) {
            Ok(existing) => {
                let (frontmatter, _) = split_frontmatter(&existing);
                if frontmatter.is_empty() {
                    body.to_string()
                } else {
                    format!("{}\n{}", frontmatter, body)
                }
            }
            Err(_) => new_page_content(&title, body),
        }
    };
    write_documentation_page(slug, &source_id, &path, &content)?;
    Ok(path)
}

/// Move or rename a page within the context's pages. Returns the new path.
pub fn move_context_page(
    slug: &str,
    from: &str,
    to_folder: Option<&str>,
    to_title: Option<&str>,
) -> Result<String, String> {
    let source_id = ensure_pages_source(slug)?;
    let stem = from.rsplit('/').next().unwrap_or(from).trim_end_matches(".md");
    let current_folder = from.rsplit_once('/').map(|(f, _)| f).unwrap_or("");
    let folder = to_folder.unwrap_or(current_folder);
    let to = page_path_for(Some(folder), to_title.unwrap_or(stem));
    move_documentation_page(slug, &source_id, from, &to)?;
    Ok(to)
}

pub fn delete_context_page(slug: &str, path: &str) -> Result<(), String> {
    let source_id = ensure_pages_source(slug)?;
    if read_documentation_page(slug, &source_id, path).is_err() {
        return Err(format!("Context '{}' has no page '{}'", slug, path));
    }
    delete_documentation_page(slug, &source_id, path)
}

// ── Linked sources added by agents ───────────────────────────────────────────
//
// Agents may link folders, files and web pages over MCP. Anything linked is
// readable by every agent the context reaches, so agent-added sources are
// bounded more tightly than the user's own:
//   - folders follow the `agent_folder_links` setting and never cover hidden,
//     credential or system folders, and use only the default text patterns;
//   - web pages may only reach public addresses until the user keeps them.
// Each carries `added_by_agent` so the app can show it for review.

/// Add a linked source to a local context and return its new id, derived
/// from `name` and unique within the context.
pub fn add_linked_source(
    slug: &str,
    name: &str,
    description: &str,
    spec: SourceSpec,
    added_by_agent: bool,
) -> Result<String, String> {
    if spec == SourceSpec::Documentation {
        return Err("Pages are added with automatic_write_context_page".to_string());
    }
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the linked material a name".to_string());
    }
    let mut context = read_context(slug)?;
    let ContextBody::Local { sources } = &mut context.body else {
        return Err(format!(
            "Context '{}' lives in the Automatic cloud; add sources in the web app",
            slug
        ));
    };
    let derived = segment_from_title(name).replace('.', "-");
    let base = if is_valid_context_slug(&derived) && derived != "untitled" {
        derived
    } else {
        "source".to_string()
    };
    let mut id = base.clone();
    let mut i = 2;
    while sources.iter().any(|s| s.id == id) {
        id = format!("{}-{}", base, i);
        i += 1;
    }
    sources.push(ContextSource {
        id: id.clone(),
        display_name: name.to_string(),
        description: description.trim().to_string(),
        spec,
        added_by_agent,
    });
    save_context(context)?;
    Ok(id)
}

/// Remove a linked source from a local context. The pages source cannot be
/// removed this way, and the linked material itself is never touched.
pub fn remove_linked_source(slug: &str, source_id: &str) -> Result<(), String> {
    let mut context = read_context(slug)?;
    let ContextBody::Local { sources } = &mut context.body else {
        return Err(format!(
            "Context '{}' lives in the Automatic cloud; remove sources in the web app",
            slug
        ));
    };
    let index = sources
        .iter()
        .position(|s| s.id == source_id)
        .ok_or_else(|| format!("Context '{}' has no source '{}'", slug, source_id))?;
    if sources[index].spec == SourceSpec::Documentation {
        return Err(format!(
            "Source '{}' holds the context's pages and cannot be removed",
            source_id
        ));
    }
    sources.remove(index);
    save_context(context)?;
    Ok(())
}

/// Folders an agent may never link, even under `Anywhere`: system folders,
/// and per-user folders holding app data, browser profiles and keychains
/// (`~/Library` on macOS, `AppData` on Windows).
fn protected_folders(home: &Path) -> Vec<PathBuf> {
    let mut folders = vec![home.join("Library"), home.join("AppData")];
    #[cfg(unix)]
    folders.extend(
        [
            "/System", "/Library", "/private", "/etc", "/var", "/usr", "/bin", "/sbin", "/lib",
            "/lib64", "/dev", "/proc", "/sys", "/run", "/boot", "/root", "/opt", "/snap",
        ]
        .iter()
        .map(PathBuf::from),
    );
    #[cfg(windows)]
    folders.extend(windows_system_folders());
    folders
        .into_iter()
        .map(|p| fs::canonicalize(&p).unwrap_or(p))
        // A user whose home sits under one of these (root's `/root`) can
        // still link inside their home.
        .filter(|p| !home.starts_with(p))
        .collect()
}

/// Windows system folders, from the environment so a system installed on
/// another drive is covered, with the usual `C:` locations as a fallback.
#[cfg(windows)]
fn windows_system_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
    ]
    .iter()
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .collect();
    folders.extend(
        [
            "C:\\Windows",
            "C:\\Program Files",
            "C:\\Program Files (x86)",
            "C:\\ProgramData",
        ]
        .iter()
        .map(PathBuf::from),
    );
    folders
}

/// The first folder on `path` (or `path` itself) that Windows marks hidden.
/// Windows hides with a file attribute, not a leading dot. Drive roots are
/// skipped because Windows reports them as hidden system folders.
#[cfg(windows)]
fn windows_hidden_ancestor(path: &Path) -> Option<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    path.ancestors()
        .filter(|a| a.parent().is_some())
        .find(|a| {
            fs::metadata(a)
                .map(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
                .unwrap_or(false)
        })
        .map(Path::to_path_buf)
}

/// Why an agent may not link `path`, or `None` when it may. `path` must be
/// canonical so symlinks cannot step around the checks; `project_dirs` and
/// `protected` should be canonical too.
pub fn agent_folder_problem(
    path: &Path,
    policy: AgentFolderLinks,
    home: &Path,
    protected: &[PathBuf],
    project_dirs: &[PathBuf],
) -> Option<String> {
    const SETTING: &str = "The user can change this in Settings > App.";
    if policy == AgentFolderLinks::None {
        return Some(format!("Agents may not link folders or files. {}", SETTING));
    }
    let hidden = path.components().any(|c| match c {
        Component::Normal(part) => part.to_string_lossy().starts_with('.'),
        _ => false,
    });
    if hidden {
        return Some(format!(
            "'{}' is or sits inside a hidden folder. Agents may not link hidden folders.",
            path.display()
        ));
    }
    if home.starts_with(path) {
        return Some(format!(
            "'{}' is the home folder or contains it. Link a more specific folder.",
            path.display()
        ));
    }
    if let Some(p) = protected.iter().find(|p| path.starts_with(p)) {
        return Some(format!(
            "'{}' is inside '{}', which agents may not link.",
            path.display(),
            p.display()
        ));
    }
    if policy == AgentFolderLinks::InsideProjects && !project_dirs.iter().any(|d| path.starts_with(d)) {
        return Some(format!(
            "'{}' is not inside a registered project's folder. Agents may only link folders \
             inside registered projects. {}",
            path.display(),
            SETTING
        ));
    }
    None
}

/// Canonical directories of every registered project. Projects that fail to
/// load or whose folder is missing are skipped: they cannot contain a path
/// that exists.
fn registered_project_dirs() -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    for ident in list_project_idents()? {
        let Ok(raw) = read_project(&ident) else { continue };
        let Ok(project) = serde_json::from_str::<Project>(&raw) else { continue };
        if project.directory.trim().is_empty() {
            continue;
        }
        if let Ok(dir) = fs::canonicalize(&project.directory) {
            dirs.push(dir);
        }
    }
    Ok(dirs)
}

/// Link a local folder or file into a context on an agent's behalf, within
/// the user's `agent_folder_links` setting. Only the default text patterns
/// apply; the user can widen them in the app. Returns the new source id.
pub fn link_folder_for_agent(
    slug: &str,
    path: &str,
    name: &str,
    description: &str,
) -> Result<String, String> {
    let policy = read_settings()?.agent_folder_links;
    if !Path::new(path).is_absolute() {
        return Err(format!("'{}' must be an absolute path", path));
    }
    let canonical = fs::canonicalize(path)
        .map_err(|e| format!("'{}' is not readable: {}", path, e))?;
    let home = home_dir()?;
    let home = fs::canonicalize(&home).unwrap_or(home);
    let project_dirs = match policy {
        AgentFolderLinks::InsideProjects => registered_project_dirs()?,
        _ => Vec::new(),
    };
    if let Some(problem) =
        agent_folder_problem(&canonical, policy, &home, &protected_folders(&home), &project_dirs)
    {
        return Err(problem);
    }
    #[cfg(windows)]
    if let Some(hidden) = windows_hidden_ancestor(&canonical) {
        return Err(format!(
            "'{}' is or sits inside the hidden folder '{}'. Agents may not link hidden folders.",
            canonical.display(),
            hidden.display()
        ));
    }
    let spec = SourceSpec::Local(LocalSourceConfig {
        path: canonical.to_string_lossy().into_owned(),
        include: Vec::new(),
    });
    add_linked_source(slug, name, description, spec, true)
}

/// Link a web page into a context on an agent's behalf. Until the user keeps
/// it, every read refuses private and local addresses. Returns the new
/// source id.
pub fn link_web_page_for_agent(
    slug: &str,
    url: &str,
    name: &str,
    description: &str,
    ttl_secs: Option<u64>,
) -> Result<String, String> {
    let spec = SourceSpec::Url(UrlSourceConfig {
        url: url.trim().to_string(),
        ttl_secs: ttl_secs.unwrap_or(DEFAULT_URL_TTL_SECS),
    });
    add_linked_source(slug, name, description, spec, true)
}

// ── Attachment ───────────────────────────────────────────────────────────────

/// Attach a context to a project's own list. Returns `true` when the list
/// changed.
pub fn attach_context_to_project(project: &mut Project, slug: &str) -> bool {
    if project.contexts.iter().any(|c| c == slug) {
        return false;
    }
    project.contexts.push(slug.to_string());
    true
}

/// Detach a context from a project. Refused while a group or an applied
/// profile provides it, because the next reconcile would put it back.
/// Returns `true` when the list changed.
pub fn detach_context_from_project(project: &mut Project, slug: &str) -> Result<bool, String> {
    if let Some(group) = group_providing(project, slug) {
        return Err(format!(
            "Context '{}' is provided by group '{}'. Detach it from the group instead.",
            slug, group
        ));
    }
    if let Some(profile) = profile_providing_context(project, slug) {
        return Err(format!(
            "Context '{}' is provided by profile '{}'. Remove it from the profile or detach the profile instead.",
            slug, profile
        ));
    }
    let before = project.contexts.len();
    project.contexts.retain(|c| c != slug);
    Ok(project.contexts.len() != before)
}

pub fn group_providing(project: &Project, slug: &str) -> Option<String> {
    let mut groups: Vec<&String> = project
        .group_context_contributions
        .iter()
        .filter(|(_, slugs)| slugs.iter().any(|s| s == slug))
        .map(|(group, _)| group)
        .collect();
    groups.sort();
    groups.first().map(|g| g.to_string())
}

pub fn attach_context_to_group(group: &mut ProjectGroup, slug: &str) -> bool {
    if group.contexts.iter().any(|c| c == slug) {
        return false;
    }
    group.contexts.push(slug.to_string());
    true
}

pub fn detach_context_from_group(group: &mut ProjectGroup, slug: &str) -> bool {
    let before = group.contexts.len();
    group.contexts.retain(|c| c != slug);
    group.contexts.len() != before
}

/// What a context is attached to or detached from.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "type", content = "name", rename_all = "snake_case")]
pub enum ContextTarget {
    Project(String),
    Group(String),
}

/// [`attach_context`] for a choice the user made: a project target also
/// confirms the slug on that checkout. A slug the project already lists only
/// needs the confirmation, which writes the pointer, so this works on a
/// read-only project. Otherwise confirmed last, so a failure leaves it pending.
/// An agent's attach does not come through here.
pub fn attach_context_for_user(target: &ContextTarget, slug: &str) -> Result<bool, String> {
    let ContextTarget::Project(ident) = target else {
        return attach_context(target, slug);
    };
    let ident = &canonical_project_ident(ident)?;
    if read_project_parsed(ident)?.contexts.iter().any(|c| c == slug) {
        if !context_exists(slug)? {
            return Err(format!("Context '{}' does not exist", slug));
        }
        confirm_project_context(ident, slug)?;
        return Ok(false);
    }
    let changed = attach_context(target, slug)?;
    confirm_project_context(ident, slug)?;
    Ok(changed)
}

/// Attach an existing context to a project or group and persist the change.
/// Attaching to a group also brings every member project in step. Returns
/// `false` when the context was already attached.
pub fn attach_context(target: &ContextTarget, slug: &str) -> Result<bool, String> {
    if !context_exists(slug)? {
        return Err(format!("Context '{}' does not exist", slug));
    }
    match target {
        ContextTarget::Project(ident) => {
            // One unique identifier for every call below: a name may be
            // shared by another project.
            let ident = &canonical_project_ident(ident)?;
            let mut project = read_project_parsed(ident)?;
            reconcile_group_contexts(&mut project, &groups_listing(ident)?);
            let changed = attach_context_to_project(&mut project, slug);
            write_project(ident, &project)?;
            Ok(changed)
        }
        ContextTarget::Group(name) => update_group(name, |group| attach_context_to_group(group, slug)),
    }
}

/// Detach a context from a project or group and persist the change.
/// Detaching from a group removes it from member projects unless another of
/// their groups still provides it. Returns `false` when it was not attached.
pub fn detach_context(target: &ContextTarget, slug: &str) -> Result<bool, String> {
    match target {
        ContextTarget::Project(ident) => {
            let ident = &canonical_project_ident(ident)?;
            let mut project = read_project_parsed(ident)?;
            reconcile_group_contexts(&mut project, &groups_listing(ident)?);
            if group_providing(&project, slug).is_none()
                && profile_providing_context(&project, slug).is_none()
            {
                // First, so a failure after this leaves the slug not trusted.
                ensure_project_writable(&project)?;
                forget_project_context(ident, slug)?;
            }
            let changed = detach_context_from_project(&mut project, slug)?;
            if changed {
                write_project(ident, &project)?;
            }
            Ok(changed)
        }
        ContextTarget::Group(name) => update_group(name, |group| detach_context_from_group(group, slug)),
    }
}

fn update_group(name: &str, apply: impl FnOnce(&mut ProjectGroup) -> bool) -> Result<bool, String> {
    let raw = read_group(name)?;
    let mut group: ProjectGroup =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid group '{}': {}", name, e))?;
    if !apply(&mut group) {
        return Ok(false);
    }
    group.updated_at = chrono::Utc::now().to_rfc3339();
    let data = serde_json::to_string_pretty(&group).map_err(|e| e.to_string())?;
    save_group(name, &data)?;
    reconcile_group_contexts_for_projects(&group.projects)?;
    Ok(true)
}

/// Save a group, then reconcile the contexts of every project that was a
/// member before or is a member after. Returns the projects that changed.
pub fn save_group_reconciling_contexts(name: &str, data: &str) -> Result<Vec<String>, String> {
    let mut affected = group_member_idents(name);
    save_group(name, data)?;
    affected.extend(group_member_idents(name));
    reconcile_group_contexts_for_projects(&affected)
}

/// Delete a group, then release the contexts it provided to its members.
/// Returns the projects that changed.
pub fn delete_group_reconciling_contexts(name: &str) -> Result<Vec<String>, String> {
    let members = group_member_idents(name);
    delete_group(name)?;
    reconcile_group_contexts_for_projects(&members)
}

// ── Group reconcile ──────────────────────────────────────────────────────────

/// Bring a project's contexts in step with the groups it belongs to.
///
/// `member_groups` must be exactly the groups that list the project. The
/// rules mirror `reconcile_project_profiles`:
/// - A recorded group that is no longer in `member_groups` releases every
///   context it provided.
/// - A member group releases contexts it no longer lists, and records every
///   context it lists: added when missing, adopted when the project already
///   had it.
/// - A context another member group already records stays with that group.
///   A released context that another member group still lists is kept, and
///   its record moves to that group.
///
/// A group this checkout has not joined provides nothing: `member_groups`
/// matches by project `id`, which a repository chooses. A record under such a
/// group is released like a departed group's. The worst a forged record can do
/// is remove a slug from that project's own list.
///
/// A slug an attached profile records stays when a group releases it: the
/// profile reconcile decides about it.
///
/// Only touches the in-memory project. Returns `true` when anything changed.
pub fn reconcile_group_contexts(project: &mut Project, member_groups: &[ProjectGroup]) -> bool {
    let joined: Vec<ProjectGroup> = member_groups
        .iter()
        .filter(|group| project.local_confirmed_groups.contains(&group.name))
        .cloned()
        .collect();
    let held = profile_recorded_contexts(project);
    reconcile_group_provided(
        &mut project.contexts,
        &mut project.group_context_contributions,
        &joined,
        group_contexts,
        &held,
    )
}

fn group_contexts(group: &ProjectGroup) -> &[String] {
    &group.contexts
}

/// Re-read each named project, reconcile its group contexts against the
/// groups on disk, and save the ones that changed. Call after a group is
/// saved, deleted or renamed, with its members from before and after the
/// change. Returns the projects that were saved.
///
/// Per-project failures are logged and skipped so one unreadable project
/// does not leave the rest out of step. A project whose group membership
/// cannot be read is skipped the same way, because a group left out would
/// release its contexts.
pub fn reconcile_group_contexts_for_projects(project_idents: &[String]) -> Result<Vec<String>, String> {
    let mut saved = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for ident in project_idents {
        if !seen.insert(ident.as_str()) {
            continue;
        }
        let mut project = match read_project_parsed(ident) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("contexts reconcile: skipping project '{}': {}", ident, e);
                continue;
            }
        };
        let groups = match groups_listing(ident) {
            Ok(groups) => groups,
            Err(e) => {
                eprintln!("contexts reconcile: skipping project '{}': {}", ident, e);
                continue;
            }
        };
        if !reconcile_group_contexts(&mut project, &groups) {
            continue;
        }
        if let Err(e) = write_project(ident, &project) {
            eprintln!("contexts reconcile: failed to save project '{}': {}", ident, e);
            continue;
        }
        saved.push(ident.clone());
    }
    Ok(saved)
}

// ── Reference maintenance ────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ContextReferences {
    /// Display names of the projects, sorted. Names can repeat (stage 6).
    pub projects: Vec<String>,
    pub groups: Vec<String>,
    /// The same projects with their folder and `local_key`, in the same
    /// order, so a list can address and label each one even when two share
    /// a name.
    #[serde(default)]
    pub project_refs: Vec<ProjectRef>,
    /// Profiles that list the context, sorted. Every project that applies
    /// one of them offers the context to its agents.
    #[serde(default)]
    pub profiles: Vec<String>,
}

impl ContextReferences {
    fn push_project(&mut self, project: &Project) {
        self.project_refs.push(ProjectRef {
            name: project.name.clone(),
            directory: project.directory.clone(),
            local_key: local_key_of(project),
        });
    }

    /// Sort projects by name (then folder) and groups by name, and fill
    /// `projects` from `project_refs`.
    fn finish(mut self) -> Self {
        self.project_refs
            .sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.directory.cmp(&b.directory)));
        self.projects = self.project_refs.iter().map(|p| p.name.clone()).collect();
        self.groups.sort();
        self.profiles.sort();
        self
    }
}

/// Remove (`new_slug = None`) or rename every reference to `old_slug` in
/// projects and groups. Failures on individual files are logged and skipped:
/// the context itself has already been deleted or renamed, so stopping
/// half-way would leave more dangling references, not fewer.
fn rewrite_context_references(
    old_slug: &str,
    new_slug: Option<&str>,
    pending: &[String],
) -> Result<ContextReferences, String> {
    let mut changes = ContextReferences::default();

    // Profiles first, so a project saved below is not handed the old slug
    // back by its profile's reconcile.
    changes.profiles = match new_slug {
        Some(new_slug) => rename_asset_in_profiles(ProfileResourceKind::Context, old_slug, new_slug),
        None => prune_asset_from_profiles(ProfileResourceKind::Context, old_slug),
    };

    for name in list_groups()? {
        let mut group = match read_group(&name)
            .and_then(|raw| serde_json::from_str::<ProjectGroup>(&raw).map_err(|e| e.to_string()))
        {
            Ok(g) => g,
            Err(e) => {
                eprintln!("contexts: skipping unreadable group '{}': {}", name, e);
                continue;
            }
        };
        if !rewrite_slug_list(&mut group.contexts, old_slug, new_slug) {
            continue;
        }
        group.updated_at = chrono::Utc::now().to_rfc3339();
        let saved = serde_json::to_string_pretty(&group)
            .map_err(|e| e.to_string())
            .and_then(|data| save_group(&name, &data));
        match saved {
            Ok(()) => changes.groups.push(name),
            Err(e) => eprintln!("contexts: failed to save group '{}': {}", name, e),
        }
    }

    for ident in list_project_idents()? {
        if pending.contains(&ident) {
            continue;
        }
        let mut project = match read_project_parsed(&ident) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("contexts: skipping unreadable project '{}': {}", ident, e);
                continue;
            }
        };
        let mut changed = rewrite_slug_list(&mut project.contexts, old_slug, new_slug);
        for slugs in project.group_context_contributions.values_mut() {
            changed |= rewrite_slug_list(slugs, old_slug, new_slug);
        }
        project
            .group_context_contributions
            .retain(|_, slugs| !slugs.is_empty());
        changed |= match new_slug {
            Some(new_slug) => rename_contribution(&mut project, ProfileResourceKind::Context, old_slug, new_slug),
            None => strip_contribution(&mut project, ProfileResourceKind::Context, old_slug),
        };
        if !changed {
            continue;
        }
        match write_project(&ident, &project) {
            Ok(()) => changes.push_project(&project),
            Err(e) => {
                eprintln!("contexts: failed to save project '{}': {}", ident, e);
                // A read-only project keeps the old slug in its list, so the
                // decision stays with it. Agents then see a slug that no longer
                // exists reported, not a context that quietly went away.
                if let Some(new_slug) = new_slug {
                    if let Err(e) = keep_context_decision(&ident, old_slug, new_slug) {
                        eprintln!("contexts: failed to keep the decision of '{}': {}", ident, e);
                    }
                }
            }
        }
    }

    Ok(changes.finish())
}

/// Replace or remove `old` in `list`, dropping a duplicate when `new` is
/// already present. Returns `true` when the list changed.
fn rewrite_slug_list(list: &mut Vec<String>, old: &str, new: Option<&str>) -> bool {
    if !list.iter().any(|s| s == old) {
        return false;
    }
    match new {
        Some(new) if !list.iter().any(|s| s == new) => {
            for slug in list.iter_mut() {
                if slug == old {
                    *slug = new.to_string();
                }
            }
        }
        _ => list.retain(|s| s != old),
    }
    true
}

/// Every project, group and profile that lists `slug`. Read-only;
/// unreadable files are skipped.
pub fn find_context_references(slug: &str) -> Result<ContextReferences, String> {
    let mut refs = ContextReferences::default();
    for name in list_project_profiles()? {
        let listed = read_project_profile_parsed(&name)
            .is_ok_and(|profile| profile.contexts.iter().any(|c| c == slug));
        if listed {
            refs.profiles.push(name);
        }
    }
    for name in list_groups()? {
        let listed = read_group(&name)
            .ok()
            .and_then(|raw| serde_json::from_str::<ProjectGroup>(&raw).ok())
            .is_some_and(|g| g.contexts.iter().any(|c| c == slug));
        if listed {
            refs.groups.push(name);
        }
    }
    for ident in list_project_idents()? {
        if let Ok(project) = read_project_parsed(&ident) {
            if project.contexts.iter().any(|c| c == slug) {
                refs.push_project(&project);
            }
        }
    }
    Ok(refs.finish())
}

/// The member projects of a group as identifiers (`local_key`s; see
/// `read_group`), or an empty list when the group does not exist yet. Used
/// to reconcile members before and after a group changes.
pub fn group_member_idents(name: &str) -> Vec<String> {
    read_group(name)
        .ok()
        .and_then(|raw| serde_json::from_str::<ProjectGroup>(&raw).ok())
        .map(|g| g.projects)
        .unwrap_or_default()
}

fn read_project_parsed(ident: &str) -> Result<Project, String> {
    let raw = read_project(ident)?;
    serde_json::from_str::<Project>(&raw).map_err(|e| format!("Invalid project '{}': {}", ident, e))
}

fn write_project(name: &str, project: &Project) -> Result<(), String> {
    let data = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
    save_project(name, &data)
}

/// Contexts attached to a project, split by where they came from. Used by
/// MCP and the editor to show provenance.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct ProjectContextEntry {
    pub slug: String,
    /// Group that provides the context, or `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Applied profile that provides the context, or `None`. Both `None`
    /// means the project's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// The contexts offered to this checkout's agents. `contexts` is committed, so
/// holding a slug grants nothing. A slug is offered only if a group this
/// checkout joined lists it, a profile this checkout applies lists it, or this
/// checkout confirmed it. A record is not enough, because a stale one can
/// outlive the group's or profile's listing, and a repository can commit one.
/// Anything else is pending, and the committed list is left as it is.
///
/// A profile is applied once this checkout confirmed it or a joined group
/// provides it (see `core::profile_confirmation`). Its file lives in this
/// machine's library, so its list is the user's choice, like a group's.
///
/// An unreadable group is an error, because it might decide what is offered.
/// An unreadable profile grants nothing.
pub fn project_context_entries(project: &Project) -> Result<Vec<ProjectContextEntry>, String> {
    let joined: Vec<ProjectGroup> = groups_listing(project_ident(project))?
        .into_iter()
        .filter(|group| project.local_confirmed_groups.contains(&group.name))
        .collect();
    let profiles = applied_profiles(project);
    let group_grants =
        |slug: &String| joined.iter().any(|group| group.contexts.contains(slug));
    let profile_grant = |slug: &String| {
        profiles
            .iter()
            .find(|profile| profile.contexts.contains(slug))
            .map(|profile| profile.name.clone())
    };
    Ok(project
        .contexts
        .iter()
        .filter(|slug| {
            project.local_confirmed_contexts.contains(slug)
                || group_grants(slug)
                || profile_grant(slug).is_some()
        })
        .map(|slug| ProjectContextEntry {
            slug: slug.clone(),
            group: group_providing(project, slug),
            profile: profile_grant(slug),
        })
        .collect())
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn local_context(slug: &str, sources: Vec<ContextSource>) -> Context {
        Context {
            slug: slug.to_string(),
            display_name: String::new(),
            description: String::new(),
            body: ContextBody::Local { sources },
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn doc_source(id: &str) -> ContextSource {
        ContextSource {
            id: id.to_string(),
            display_name: String::new(),
            description: String::new(),
            spec: SourceSpec::Documentation,
            added_by_agent: false,
        }
    }

    fn group(name: &str, projects: &[&str], contexts: &[&str]) -> ProjectGroup {
        ProjectGroup {
            name: name.to_string(),
            projects: projects.iter().map(|p| p.to_string()).collect(),
            contexts: contexts.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        }
    }

    fn project(name: &str, contexts: &[&str]) -> Project {
        Project {
            name: name.to_string(),
            contexts: contexts.iter().map(|c| c.to_string()).collect(),
            local_confirmed_groups: vec!["team".into(), "a".into(), "b".into()],
            ..Default::default()
        }
    }

    fn with_home<T>(test: impl FnOnce() -> T) -> T {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path().to_path_buf();
        let result = with_test_home(home, test);
        drop(tmp);
        result
    }

    // ── Serialisation ────────────────────────────────────────────────────────

    #[test]
    fn local_context_round_trips_with_webapp_source_shape() {
        let raw = r#"{
            "slug": "payments",
            "location": "local",
            "sources": [
                {"id": "spec", "kind": "documentation"},
                {"id": "adr", "kind": "local", "config": {"path": "/tmp/adr", "include": ["**/*.md"]}},
                {"id": "api", "kind": "url", "config": {"url": "https://example.com/api.md"}},
                {"id": "team", "kind": "cloud", "config": {"source_id": "src_1"}}
            ]
        }"#;
        let context: Context = serde_json::from_str(raw).expect("parse");
        let sources = context.local_sources().expect("local");
        assert_eq!(sources.len(), 4);
        assert_eq!(sources[0].spec, SourceSpec::Documentation);
        assert_eq!(
            sources[2].spec,
            SourceSpec::Url(UrlSourceConfig {
                url: "https://example.com/api.md".into(),
                ttl_secs: DEFAULT_URL_TTL_SECS,
            })
        );

        let value = serde_json::to_value(&context).expect("serialise");
        assert_eq!(value["location"], "local");
        assert_eq!(value["sources"][1]["kind"], "local");
        assert_eq!(value["sources"][1]["config"]["path"], "/tmp/adr");
        let again: Context = serde_json::from_value(value).expect("reparse");
        assert_eq!(again, context);
    }

    #[test]
    fn cloud_context_round_trips() {
        let raw = r#"{"slug": "team", "location": "cloud", "context_id": "ctx_abc"}"#;
        let context: Context = serde_json::from_str(raw).expect("parse");
        assert_eq!(
            context.body,
            ContextBody::Cloud {
                context_id: "ctx_abc".into()
            }
        );
        assert!(context.local_sources().is_none());
        let again: Context =
            serde_json::from_str(&serde_json::to_string(&context).unwrap()).expect("reparse");
        assert_eq!(again, context);
    }

    // ── Validation ───────────────────────────────────────────────────────────

    #[test]
    fn slug_grammar_matches_webapp() {
        for ok in ["a", "payments", "a.b_c-d", "0day"] {
            assert!(is_valid_context_slug(ok), "{ok}");
        }
        for bad in ["", ".", "..", "-a", "A", "a/b", "a b", &"a".repeat(129)] {
            assert!(!is_valid_context_slug(bad), "{bad}");
        }
    }

    #[test]
    fn validate_rejects_bad_sources() {
        let dup = local_context("c", vec![doc_source("a"), doc_source("a")]);
        assert!(validate_context(&dup).unwrap_err().contains("duplicate"));

        let relative = local_context(
            "c",
            vec![ContextSource {
                spec: SourceSpec::Local(LocalSourceConfig {
                    path: "docs".into(),
                    include: vec![],
                }),
                ..doc_source("a")
            }],
        );
        assert!(validate_context(&relative).unwrap_err().contains("absolute"));

        for (url, expect) in [
            ("file:///etc/passwd", "http or https"),
            ("https://user:pw@example.com/x", "credentials"),
            ("not a url", "invalid URL"),
        ] {
            let context = local_context(
                "c",
                vec![ContextSource {
                    spec: SourceSpec::Url(UrlSourceConfig {
                        url: url.into(),
                        ttl_secs: 0,
                    }),
                    ..doc_source("a")
                }],
            );
            let err = validate_context(&context).unwrap_err();
            assert!(err.contains(expect), "{url}: {err}");
        }

        let cloud = Context {
            body: ContextBody::Cloud {
                context_id: "src_1".into(),
            },
            ..local_context("c", vec![])
        };
        assert!(validate_context(&cloud).is_err());
    }

    #[test]
    fn document_paths_follow_okf_rules() {
        for ok in ["index.md", "guides/setup.md", "a/b/c-d_e.v2.md"] {
            assert!(validate_document_path(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "notes.txt",
            "../x.md",
            "a/../x.md",
            "/abs.md",
            ".hidden.md",
            "a\\b.md",
            "a%2e.md",
            "a//b.md",
            "a/b/c/d/e/f/g/h/i/j/k.md",
        ] {
            assert!(validate_document_path(bad).is_err(), "{bad}");
        }
    }

    // ── Storage ──────────────────────────────────────────────────────────────

    #[test]
    fn save_read_list_and_documentation_pages() {
        with_home(|| {
            let saved = save_context(local_context("payments", vec![doc_source("spec")]))
                .expect("save");
            assert!(!saved.created_at.is_empty());
            assert_eq!(list_contexts().unwrap(), vec!["payments"]);
            assert_eq!(read_context("payments").unwrap().slug, "payments");

            write_documentation_page("payments", "spec", "guides/setup.md", "# Setup").unwrap();
            write_documentation_page("payments", "spec", "index.md", "# Index").unwrap();
            assert_eq!(
                list_documentation_pages("payments", "spec").unwrap(),
                vec!["guides/setup.md", "index.md"]
            );
            assert_eq!(
                read_documentation_page("payments", "spec", "guides/setup.md").unwrap(),
                "# Setup"
            );
            assert!(write_documentation_page("payments", "nope", "x.md", "").is_err());
            assert!(write_documentation_page(
                "payments",
                "spec",
                "big.md",
                &"x".repeat(DOCUMENT_MAX_BYTES + 1)
            )
            .is_err());

            move_documentation_page("payments", "spec", "guides/setup.md", "how-to/deep/setup.md").unwrap();
            assert_eq!(
                list_documentation_pages("payments", "spec").unwrap(),
                vec!["how-to/deep/setup.md", "index.md"]
            );
            let source_dir = get_contexts_dir().unwrap().join("payments/sources/spec");
            assert!(!source_dir.join("guides").exists(), "empty folder removed");
            let err = move_documentation_page("payments", "spec", "index.md", "how-to/deep/setup.md").unwrap_err();
            assert!(err.contains("already exists"));
            assert!(move_documentation_page("payments", "spec", "ghost.md", "x.md").unwrap_err().contains("not found"));
            assert!(move_documentation_page("payments", "spec", "index.md", "../x.md").is_err());
            move_documentation_page("payments", "spec", "how-to/deep/setup.md", "guides/setup.md").unwrap();
            assert!(!source_dir.join("how-to").exists(), "nested empty folders removed");

            delete_documentation_page("payments", "spec", "index.md").unwrap();
            assert_eq!(
                list_documentation_pages("payments", "spec").unwrap(),
                vec!["guides/setup.md"]
            );
        });
    }

    #[test]
    fn read_rejects_mismatched_slug_and_missing_context() {
        with_home(|| {
            assert!(read_context("ghost").unwrap_err().contains("not found"));
            save_context(local_context("real", vec![])).unwrap();
            let dir = get_contexts_dir().unwrap();
            fs::copy(dir.join("real.json"), dir.join("copy.json")).unwrap();
            assert!(read_context("copy").unwrap_err().contains("declares slug"));
        });
    }

    // ── Attachment ───────────────────────────────────────────────────────────

    #[test]
    fn detach_is_refused_for_group_provided_context() {
        let mut p = project("app", &["a", "b"]);
        p.group_context_contributions
            .insert("team".into(), vec!["a".into()]);
        let err = detach_context_from_project(&mut p, "a").unwrap_err();
        assert!(err.contains("group 'team'"));
        assert!(detach_context_from_project(&mut p, "b").unwrap());
        assert_eq!(p.contexts, vec!["a"]);
        assert!(!attach_context_to_project(&mut p, "a"));
        assert!(attach_context_to_project(&mut p, "c"));
    }

    // ── Group reconcile ──────────────────────────────────────────────────────

    #[test]
    fn reconcile_adds_and_records_group_contexts() {
        let mut p = project("app", &["own"]);
        let groups = vec![group("team", &["app"], &["shared", "own"])];
        assert!(reconcile_group_contexts(&mut p, &groups));
        assert_eq!(p.contexts, vec!["own", "shared"]);
        // "own" is adopted: the group lists it, so the group owns it now.
        assert_eq!(
            p.group_context_contributions.get("team").unwrap(),
            &vec!["shared".to_string(), "own".to_string()]
        );
        assert!(!reconcile_group_contexts(&mut p, &groups), "idempotent");
    }

    #[test]
    fn reconcile_releases_when_project_leaves_group() {
        let mut p = project("app", &[]);
        let groups = vec![group("team", &["app"], &["shared"])];
        reconcile_group_contexts(&mut p, &groups);
        assert!(reconcile_group_contexts(&mut p, &[]));
        assert!(p.contexts.is_empty());
        assert!(p.group_context_contributions.is_empty());
    }

    #[test]
    fn a_group_this_checkout_has_not_joined_provides_nothing() {
        let mut p = project("app", &["own"]);
        p.local_confirmed_groups.clear();
        let groups = vec![group("team", &["app"], &["shared"])];
        assert!(!reconcile_group_contexts(&mut p, &groups));
        assert_eq!(p.contexts, vec!["own"]);
        assert!(p.group_context_contributions.is_empty());
    }

    #[test]
    fn a_record_under_an_unjoined_group_is_released() {
        let mut p = project("app", &["shared"]);
        p.local_confirmed_groups.clear();
        p.group_context_contributions.insert("team".into(), vec!["shared".into()]);
        assert!(reconcile_group_contexts(&mut p, &[group("team", &["app"], &["shared"])]));
        assert!(p.contexts.is_empty());
        assert!(p.group_context_contributions.is_empty());
    }

    #[test]
    fn reconcile_hands_shared_context_to_remaining_group() {
        let mut p = project("app", &[]);
        let both = vec![
            group("a", &["app"], &["shared"]),
            group("b", &["app"], &["shared"]),
        ];
        reconcile_group_contexts(&mut p, &both);
        assert_eq!(p.contexts, vec!["shared"]);
        assert_eq!(p.group_context_contributions.len(), 1);

        let only_b = vec![group("b", &["app"], &["shared"])];
        reconcile_group_contexts(&mut p, &only_b);
        assert_eq!(p.contexts, vec!["shared"]);
        assert_eq!(
            p.group_context_contributions.get("b").unwrap(),
            &vec!["shared".to_string()]
        );
        assert!(!p.group_context_contributions.contains_key("a"));
    }

    #[test]
    fn reconcile_drops_context_a_group_stops_listing() {
        let mut p = project("app", &[]);
        reconcile_group_contexts(&mut p, &[group("team", &["app"], &["x", "y"])]);
        reconcile_group_contexts(&mut p, &[group("team", &["app"], &["y"])]);
        assert_eq!(p.contexts, vec!["y"]);
        assert_eq!(
            p.group_context_contributions.get("team").unwrap(),
            &vec!["y".to_string()]
        );
    }

    // ── Reference maintenance ────────────────────────────────────────────────

    fn save_group_value(g: &ProjectGroup) {
        save_group(&g.name, &serde_json::to_string(g).unwrap()).unwrap();
    }

    #[test]
    fn a_new_context_does_not_inherit_a_decision_on_its_slug() {
        with_home(|| {
            write_project("app", &project("app", &["old"])).unwrap();
            confirm_project_context("app", "old").unwrap();
            confirm_project_context("app", "taken").unwrap();

            save_context(local_context("old", vec![])).unwrap();
            let decisions = read_project_parsed("app").unwrap().local_confirmed_contexts;
            assert_eq!(decisions, vec!["taken"]);

            // An update of a live context keeps its decisions.
            confirm_project_context("app", "old").unwrap();
            save_context(local_context("old", vec![])).unwrap();
            assert!(read_project_parsed("app").unwrap().local_confirmed_contexts.contains(&"old".to_string()));

            // Renaming into a slug clears what that slug held, and carries the
            // renamed context's own decision.
            rename_context("old", "taken").unwrap();
            let decisions = read_project_parsed("app").unwrap().local_confirmed_contexts;
            assert_eq!(decisions, vec!["taken"]);

            create_local_context("Fresh", "").unwrap();
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_forget_stops_a_create_and_a_rename() {
        use std::os::unix::fs::PermissionsExt;
        with_home(|| {
            save_context(local_context("old", vec![])).unwrap();
            write_project("app", &project("app", &["old"])).unwrap();
            confirm_project_context("app", "fresh").unwrap();
            let pointers = get_projects_dir().unwrap();
            let chmod = |mode| {
                for entry in fs::read_dir(&pointers).unwrap().flatten() {
                    fs::set_permissions(entry.path(), fs::Permissions::from_mode(mode)).unwrap();
                }
                fs::set_permissions(&pointers, fs::Permissions::from_mode(mode | 0o111)).unwrap();
            };

            chmod(0o444);
            let created = create_local_context("Fresh", "");
            let renamed = rename_context("old", "fresh");
            chmod(0o644);

            assert!(created.is_err());
            assert!(renamed.is_err());
            assert!(!context_exists("fresh").unwrap());
            assert!(context_exists("old").unwrap());
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_marker_that_cannot_be_written_stops_a_delete() {
        use std::os::unix::fs::PermissionsExt;
        with_home(|| {
            save_context(local_context("old", vec![])).unwrap();
            let marker = get_automatic_dir().unwrap().join("contexts_confirmed_migrated");
            fs::write(&marker, r#"{"retry":{"key":["old"]}}"#).unwrap();
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o444)).unwrap();

            let deleted = delete_context("old");
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o644)).unwrap();

            assert!(deleted.is_err());
            assert!(context_exists("old").unwrap());
            assert!(fs::read_to_string(&marker).unwrap().contains("old"));
        });
    }

    #[test]
    fn a_partly_failed_decision_sweep_is_undone() {
        with_home(|| {
            save_context(local_context("old", vec![])).unwrap();
            write_project("app", &project("app", &["old"])).unwrap();
            confirm_project_context("app", "old").unwrap();
            let partial = |old: &str, new: &str| {
                rename_context_decisions(old, new);
                vec![("other".to_string(), "refused".to_string())]
            };

            assert!(rename_decisions_first("old", "new", partial).is_err());
            assert_eq!(read_project_parsed("app").unwrap().local_confirmed_contexts, vec!["old"]);
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_rename_that_fails_after_the_sweep_restores_the_decision() {
        use std::os::unix::fs::PermissionsExt;
        with_home(|| {
            save_context(local_context("old", vec![])).unwrap();
            write_project("app", &project("app", &["old"])).unwrap();
            confirm_project_context("app", "old").unwrap();
            let dir = get_contexts_dir().unwrap();

            fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
            let renamed = rename_context("old", "new");
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();

            assert!(renamed.is_err());
            assert_eq!(read_project_parsed("app").unwrap().local_confirmed_contexts, vec!["old"]);
        });
    }

    #[test]
    fn delete_and_rename_rewrite_projects_and_groups() {
        with_home(|| {
            save_context(local_context("old", vec![doc_source("spec")])).unwrap();
            write_documentation_page("old", "spec", "index.md", "# Hi").unwrap();

            let mut p = project("app", &["old", "keep"]);
            p.group_context_contributions
                .insert("team".into(), vec!["old".into()]);
            write_project("app", &p).unwrap();
            confirm_project_context("app", "old").unwrap();
            save_group_value(&group("team", &["app"], &["old"]));

            let changes = rename_context("old", "new").unwrap();
            assert_eq!(changes.projects, vec!["app"]);
            assert_eq!(changes.groups, vec!["team"]);
            assert!(!context_exists("old").unwrap());
            assert_eq!(
                read_documentation_page("new", "spec", "index.md").unwrap(),
                "# Hi"
            );
            let p = read_project_parsed("app").unwrap();
            assert_eq!(p.contexts, vec!["new", "keep"]);
            assert_eq!(
                p.group_context_contributions.get("team").unwrap(),
                &vec!["new".to_string()]
            );

            let changes = delete_context("new").unwrap();
            assert_eq!(changes.projects, vec!["app"]);
            let p = read_project_parsed("app").unwrap();
            assert_eq!(p.contexts, vec!["keep"]);
            assert!(p.group_context_contributions.is_empty());
            assert!(!get_contexts_dir().unwrap().join("new").exists());
        });
    }

    #[test]
    fn attach_and_detach_through_group_reach_members() {
        with_home(|| {
            save_context(local_context("shared", vec![])).unwrap();
            write_project("app", &project("app", &[])).unwrap();
            confirm_project_group("app", "team").unwrap();
            save_group_value(&group("team", &["app"], &[]));
            let team = ContextTarget::Group("team".into());

            assert!(attach_context(&team, "shared").unwrap());
            assert!(!attach_context(&team, "shared").unwrap(), "idempotent");
            let p = read_project_parsed("app").unwrap();
            assert_eq!(p.contexts, vec!["shared"]);
            assert_eq!(group_providing(&p, "shared").as_deref(), Some("team"));

            let app = ContextTarget::Project("app".into());
            assert!(detach_context(&app, "shared").unwrap_err().contains("group 'team'"));

            assert!(detach_context(&team, "shared").unwrap());
            assert!(read_project_parsed("app").unwrap().contexts.is_empty());

            assert!(attach_context(&app, "ghost").unwrap_err().contains("does not exist"));
            assert!(attach_context(&app, "shared").unwrap());
            assert_eq!(find_context_references("shared").unwrap().projects, vec!["app"]);
        });
    }

    #[test]
    fn saving_group_membership_reconciles_old_and_new_members() {
        with_home(|| {
            write_project("a", &project("a", &[])).unwrap();
            write_project("b", &project("b", &[])).unwrap();
            confirm_project_group("a", "team").unwrap();
            confirm_project_group("b", "team").unwrap();
            let json = |g: &ProjectGroup| serde_json::to_string(g).unwrap();

            save_group_reconciling_contexts("team", &json(&group("team", &["a"], &["x"]))).unwrap();
            assert_eq!(read_project_parsed("a").unwrap().contexts, vec!["x"]);

            let changed =
                save_group_reconciling_contexts("team", &json(&group("team", &["b"], &["x"]))).unwrap();
            assert_eq!(changed, vec!["a", "b"]);
            assert!(read_project_parsed("a").unwrap().contexts.is_empty());
            assert_eq!(read_project_parsed("b").unwrap().contexts, vec!["x"]);

            delete_group_reconciling_contexts("team").unwrap();
            assert!(read_project_parsed("b").unwrap().contexts.is_empty());
        });
    }

    #[test]
    fn titles_become_page_paths() {
        assert_eq!(segment_from_title("Setup guide!"), "setup-guide");
        assert_eq!(segment_from_title("  --Hello World--  "), "hello-world");
        assert_eq!(segment_from_title("!!!"), "untitled");
        assert_eq!(segment_from_title("v1..2"), "v1.2");
        assert_eq!(page_path_for(Some("Guides/Trouble Shooting"), "DNS"), "guides/trouble-shooting/dns.md");
        assert_eq!(page_path_for(None, "Overview"), "overview.md");
        assert!(validate_document_path(&page_path_for(Some("a/b"), "c")).is_ok());
    }

    #[test]
    fn agent_writes_create_context_and_pages() {
        with_home(|| {
            let ctx = create_local_context("Coding standards", "How we write code").unwrap();
            assert_eq!(ctx.slug, "coding-standards");
            assert_eq!(create_local_context("Coding standards", "").unwrap().slug, "coding-standards-2");

            let path = write_context_page(
                "coding-standards",
                PageTarget::Title { folder: Some("Guides"), title: "Code review" },
                "# Code review\nBe kind.\n",
            )
            .unwrap();
            assert_eq!(path, "guides/code-review.md");
            let content = read_documentation_page("coding-standards", PAGES_SOURCE_ID, &path).unwrap();
            assert!(content.starts_with("---\ntype: page\ntitle: \"Code review\"\n---\n"));

            // Replacing keeps the existing frontmatter.
            write_context_page("coding-standards", PageTarget::Path(&path), "# Code review\nBe very kind.\n").unwrap();
            let content = read_documentation_page("coding-standards", PAGES_SOURCE_ID, &path).unwrap();
            assert!(content.contains("title: \"Code review\""));
            assert!(content.ends_with("Be very kind.\n"));

            let moved = move_context_page("coding-standards", &path, Some(""), Some("Reviews")).unwrap();
            assert_eq!(moved, "reviews.md");
            delete_context_page("coding-standards", &moved).unwrap();
            assert!(delete_context_page("coding-standards", &moved).unwrap_err().contains("no page"));
        });
    }

    #[test]
    fn agent_writes_add_a_pages_source_and_refuse_cloud_contexts() {
        with_home(|| {
            save_context(local_context("bare", vec![])).unwrap();
            assert_eq!(ensure_pages_source("bare").unwrap(), PAGES_SOURCE_ID);
            assert_eq!(ensure_pages_source("bare").unwrap(), PAGES_SOURCE_ID, "idempotent");
            save_context(Context {
                body: ContextBody::Cloud { context_id: "ctx_1".into() },
                ..local_context("remote", vec![])
            })
            .unwrap();
            assert!(ensure_pages_source("remote").unwrap_err().contains("cloud"));
        });
    }

    // ── Agent-linked sources ─────────────────────────────────────────────────

    fn folder_problem(path: &str, policy: AgentFolderLinks) -> Option<String> {
        agent_folder_problem(
            Path::new(path),
            policy,
            Path::new("/home/me"),
            &[PathBuf::from("/home/me/Library"), PathBuf::from("/etc")],
            &[PathBuf::from("/home/me/work/app")],
        )
    }

    #[test]
    fn agent_folder_policy_inside_projects() {
        let p = AgentFolderLinks::InsideProjects;
        assert_eq!(folder_problem("/home/me/work/app", p), None);
        assert_eq!(folder_problem("/home/me/work/app/docs", p), None);
        assert!(folder_problem("/home/me/work/other", p).unwrap().contains("registered project"));
        assert!(folder_problem("/home/me/work/app-old", p).is_some(), "prefix is not containment");
        assert!(folder_problem("/home/me/work/app/.git", p).unwrap().contains("hidden"));
    }

    #[test]
    fn agent_folder_policy_anywhere_still_protects() {
        let p = AgentFolderLinks::Anywhere;
        assert_eq!(folder_problem("/home/me/notes", p), None);
        assert_eq!(folder_problem("/srv/docs", p), None);
        for (path, expect) in [
            ("/home/me", "home folder"),
            ("/home", "home folder"),
            ("/", "home folder"),
            ("/home/me/.ssh", "hidden"),
            ("/home/me/.config/gh", "hidden"),
            ("/home/me/Library/Keychains", "may not link"),
            ("/etc/ssl", "may not link"),
        ] {
            let problem = folder_problem(path, p).unwrap_or_default();
            assert!(problem.contains(expect), "{path}: {problem}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn protected_folders_cover_system_and_app_data_folders() {
        let home = Path::new("/home/me");
        let protected = protected_folders(home);
        for expected in ["/home/me/Library", "/home/me/AppData", "/lib", "/lib64", "/run", "/snap", "/usr"] {
            let expected = fs::canonicalize(expected).unwrap_or_else(|_| PathBuf::from(expected));
            assert!(protected.contains(&expected), "{}", expected.display());
        }
        for allowed in ["/mnt", "/media", "/srv"] {
            assert!(!protected.iter().any(|p| p == Path::new(allowed)), "{allowed}");
        }
    }

    #[test]
    fn agent_folder_policy_none_refuses_everything() {
        let problem = folder_problem("/home/me/work/app", AgentFolderLinks::None).unwrap();
        assert!(problem.contains("Settings"), "{problem}");
    }

    /// A test home without the hidden `.tmp` prefix `tempdir()` uses, since
    /// agents may not link anything under a hidden folder.
    fn with_visible_home<T>(test: impl FnOnce(&Path) -> T) -> T {
        let tmp = tempfile::Builder::new().prefix("home").tempdir().expect("tempdir");
        let home = fs::canonicalize(tmp.path()).unwrap();
        let result = with_test_home(home.clone(), || test(&home));
        drop(tmp);
        result
    }

    #[test]
    fn agents_link_folders_within_the_setting() {
        with_visible_home(|home| {
            let app_dir = home.join("work").join("app");
            let docs = app_dir.join("docs");
            fs::create_dir_all(&docs).unwrap();
            let outside = home.join("notes");
            fs::create_dir_all(&outside).unwrap();
            write_project(
                "app",
                &Project {
                    directory: app_dir.to_string_lossy().into_owned(),
                    ..project("app", &[])
                },
            )
            .unwrap();
            create_local_context("Docs", "").unwrap();

            let id = link_folder_for_agent("docs", &docs.to_string_lossy(), "App docs", "Design notes").unwrap();
            assert_eq!(id, "app-docs");
            let source = read_context("docs").unwrap().find_source(&id).cloned().unwrap();
            assert!(source.added_by_agent);
            assert_eq!(
                source.spec,
                SourceSpec::Local(LocalSourceConfig { path: docs.to_string_lossy().into_owned(), include: vec![] })
            );

            let err = link_folder_for_agent("docs", &outside.to_string_lossy(), "Notes", "").unwrap_err();
            assert!(err.contains("registered project"), "{err}");

            write_settings(&Settings { agent_folder_links: AgentFolderLinks::Anywhere, ..Settings::default() }).unwrap();
            assert_eq!(link_folder_for_agent("docs", &outside.to_string_lossy(), "Notes", "").unwrap(), "notes");

            write_settings(&Settings { agent_folder_links: AgentFolderLinks::None, ..Settings::default() }).unwrap();
            assert!(link_folder_for_agent("docs", &docs.to_string_lossy(), "Again", "").is_err());
        });
    }

    #[cfg(unix)]
    #[test]
    fn agents_cannot_step_out_of_a_project_through_a_symlink() {
        with_visible_home(|home| {
            let app_dir = home.join("app");
            fs::create_dir_all(&app_dir).unwrap();
            let secret = home.join("secret");
            fs::create_dir_all(&secret).unwrap();
            std::os::unix::fs::symlink(&secret, app_dir.join("link")).unwrap();
            write_project(
                "app",
                &Project { directory: app_dir.to_string_lossy().into_owned(), ..project("app", &[]) },
            )
            .unwrap();
            create_local_context("Docs", "").unwrap();
            let err = link_folder_for_agent("docs", &app_dir.join("link").to_string_lossy(), "Link", "").unwrap_err();
            assert!(err.contains("registered project"), "{err}");
        });
    }

    #[test]
    fn agents_link_web_pages_and_remove_sources() {
        with_home(|| {
            create_local_context("Docs", "").unwrap();
            let id = link_web_page_for_agent("docs", " https://example.com/guide.md ", "Guide", "", None).unwrap();
            let source = read_context("docs").unwrap().find_source(&id).cloned().unwrap();
            assert!(source.added_by_agent);
            assert_eq!(
                source.spec,
                SourceSpec::Url(UrlSourceConfig { url: "https://example.com/guide.md".into(), ttl_secs: DEFAULT_URL_TTL_SECS })
            );
            assert_eq!(link_web_page_for_agent("docs", "https://example.com/b", "Guide", "", Some(0)).unwrap(), "guide-2");
            assert!(link_web_page_for_agent("docs", "file:///etc/passwd", "X", "", None).is_err());
            assert!(link_web_page_for_agent("docs", "https://example.com", " ", "", None).is_err());

            assert!(remove_linked_source("docs", PAGES_SOURCE_ID).unwrap_err().contains("pages"));
            remove_linked_source("docs", &id).unwrap();
            assert!(read_context("docs").unwrap().find_source(&id).is_none());
            assert!(remove_linked_source("docs", &id).unwrap_err().contains("no source"));
        });
    }

    #[test]
    fn added_by_agent_is_omitted_when_false() {
        let raw = serde_json::to_string(&doc_source("a")).unwrap();
        assert!(!raw.contains("added_by_agent"), "{raw}");
        let parsed: ContextSource = serde_json::from_str(r#"{"id":"a","kind":"documentation","added_by_agent":true}"#).unwrap();
        assert!(parsed.added_by_agent);
    }

    #[test]
    fn rename_refuses_existing_target() {
        with_home(|| {
            save_context(local_context("a", vec![])).unwrap();
            save_context(local_context("b", vec![])).unwrap();
            assert!(rename_context("a", "b").unwrap_err().contains("already exists"));
        });
    }

    #[test]
    fn group_edit_leaves_a_corrupt_group_file_alone() {
        with_home(|| {
            save_context(local_context("docs", vec![])).unwrap();
            save_group_value(&group("team", &[], &[]));
            let path = get_groups_dir().unwrap().join("team.json");
            std::fs::write(&path, "{ not json").unwrap();

            let target = ContextTarget::Group("team".to_string());
            let error = attach_context(&target, "docs").unwrap_err();

            assert!(error.contains("team"), "{error}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        });
    }

    #[test]
    fn project_context_changes_refuse_while_a_group_file_is_corrupt() {
        with_home(|| {
            save_context(local_context("docs", vec![])).unwrap();
            write_project("app", &project("app", &["docs"])).unwrap();
            save_group_value(&group("team", &[], &[]));
            std::fs::write(get_groups_dir().unwrap().join("team.json"), "{ not json").unwrap();

            let target = ContextTarget::Project("app".to_string());
            assert!(attach_context(&target, "docs").unwrap_err().contains("team"));
            assert!(detach_context(&target, "docs").unwrap_err().contains("team"));
            assert_eq!(read_project_parsed("app").unwrap().contexts, vec!["docs"]);
        });
    }

    #[test]
    fn groups_listing_fails_where_groups_for_project_skips() {
        with_home(|| {
            save_group_value(&group("good", &["app"], &[]));
            save_group_value(&group("bad", &["app"], &[]));
            std::fs::write(get_groups_dir().unwrap().join("bad.json"), "{ not json").unwrap();

            let error = groups_listing("app").unwrap_err();
            assert!(error.contains("bad"), "{error}");
            let shown: Vec<String> = groups_for_project("app").into_iter().map(|g| g.name).collect();
            assert_eq!(shown, vec!["good"]);
        });
    }

    #[test]
    fn reconcile_for_projects_reads_groups_from_disk() {
        with_home(|| {
            write_project("app", &project("app", &[])).unwrap();
            confirm_project_group("app", "team").unwrap();
            save_group_value(&group("team", &["app"], &["shared"]));
            let saved = reconcile_group_contexts_for_projects(&["app".into()]).unwrap();
            assert_eq!(saved, vec!["app"]);
            assert_eq!(read_project_parsed("app").unwrap().contexts, vec!["shared"]);

            delete_group("team").unwrap();
            reconcile_group_contexts_for_projects(&["app".into()]).unwrap();
            assert!(read_project_parsed("app").unwrap().contexts.is_empty());
        });
    }
}
