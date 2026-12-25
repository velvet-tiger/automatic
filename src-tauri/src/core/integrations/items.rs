//! The library items an integration brings: its skills, and the MCP servers
//! that need no sign-in, which every account shares.
//!
//! They are installed when the integration is first used, not when the
//! library delivers it, so an integration nobody uses adds nothing to the
//! library. `installed.json` in the integration's folder records what
//! Automatic put there, so it never touches a user's own item.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::definition::{DefinedServer, IntegrationDefinition};
use super::connections::connection_using_server;
use super::store::{
    active_definition, active_skill_dir, copy_tree, integration_dir, staging_dir, stored_ids,
};
use crate::core::asset_security::{scan_text_asset_report, AssetKind};
use crate::core::mcp_servers::{
    comparable_mcp_url, create_mcp_server_config, list_mcp_server_configs, save_mcp_server_config,
    saved_mcp_server_url, stored_mcp_server_config,
};
use crate::core::mcp_scope::with_stored_scope;
use crate::core::paths::get_library_skills_dir;
use crate::core::remote_skill_folders::skill_tree_sha;
use crate::core::project_layout::sort_keys;
use crate::core::remote_sources::{external_skill_folders, fold_name};
use crate::core::skill_store::sha256_hex;
use crate::core::skills::record_skill_scan_state;
use crate::core::{hold_library_writes, read_mcp_server_scope, record_recently_added};

/// What Automatic installed for one integration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Installed {
    /// The library entry behind each shared server, by the server's name in
    /// the definition.
    #[serde(default)]
    servers: BTreeMap<String, SharedServer>,
    /// The folder hash of each skill Automatic wrote. A folder that no longer
    /// matches was edited, and is the user's from then on. Empty for a skill
    /// that is the user's.
    #[serde(default)]
    skills: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SharedServer {
    entry: String,
    /// False when the user already had an entry for the same address.
    created: bool,
    /// The digest of the config Automatic last wrote to an entry it created,
    /// as `IntegrationConnection::written` describes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    written: Option<String>,
}

fn installed_path(id: &str) -> Result<PathBuf, String> {
    Ok(integration_dir(id)?.join("installed.json"))
}

fn read_installed(id: &str) -> Result<Option<Installed>, String> {
    let path = installed_path(id)?;
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw)
            .map(Some)
            .map_err(|e| format!("Invalid {}: {}", path.display(), e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Failed to read {}: {}", path.display(), e)),
    }
}

fn write_installed(id: &str, installed: &Installed) -> Result<(), String> {
    let text = serde_json::to_string_pretty(installed).map_err(|e| e.to_string())?;
    crate::core::settings::write_atomically(&installed_path(id)?, &text)
}

/// What to do with an item that was installed and is no longer there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Deleted {
    /// The user attached the integration again and wants all of it.
    Restore,
    /// Nobody asked, so the user's deletion stands.
    Leave,
}

/// Bring the items of `id` in step with the copy in use, for an update that
/// runs by itself. An item the user deleted stays deleted. Returns whether
/// anything in the library changed.
pub fn update_integration_items(id: &str) -> Result<bool, String> {
    install_items(id, Deleted::Leave)
}

/// Put the skills and shared servers of `id` in the library, and bring the
/// ones Automatic installed earlier up to date. Safe to repeat.
///
/// Creates only. A skill of the same name that the user has is used as it is.
/// So is an existing server entry for the same address. Returns whether
/// anything in the library changed.
pub fn install_integration_items(id: &str) -> Result<bool, String> {
    install_items(id, Deleted::Restore)
}

fn install_items(id: &str, deleted: Deleted) -> Result<bool, String> {
    let _writes = hold_library_writes();
    let definition =
        active_definition(id)?.ok_or_else(|| format!("There is no integration '{}'", id))?;
    let before = read_installed(id)?;
    let mut installed = before.clone().unwrap_or_default();
    // Recorded even when a later item fails, or the next run would take what
    // this one wrote for the user's own.
    let outcome = install_all(&definition, &mut installed, deleted);
    let changed = before.as_ref() != Some(&installed);
    if changed {
        write_installed(id, &installed)?;
    }
    outcome.map(|()| changed)
}

fn install_all(
    definition: &IntegrationDefinition,
    installed: &mut Installed,
    deleted: Deleted,
) -> Result<(), String> {
    for skill in &definition.provides.skills {
        install_skill(&definition.id, &skill.name, installed, deleted)?;
    }
    for server in definition.shared_servers() {
        install_shared_server(server, installed, deleted)?;
    }
    Ok(())
}

/// Whether the items of `id` were ever installed, so an update has some to
/// bring up to date.
pub(super) fn has_installed_items(id: &str) -> Result<bool, String> {
    Ok(installed_path(id)?.exists())
}

fn install_skill(
    id: &str,
    name: &str,
    installed: &mut Installed,
    deleted: Deleted,
) -> Result<(), String> {
    let source = active_skill_dir(id, name)?;
    let sha = skill_tree_sha(&source)?;
    let skills_dir = get_library_skills_dir()?;
    fs::create_dir_all(&skills_dir).map_err(|e| format!("mkdir {}: {}", skills_dir.display(), e))?;
    let dest = skills_dir.join(name);

    let staged = staging_dir(&skills_dir)?;
    let recorded = installed.skills.get(name).filter(|sha| !sha.is_empty());
    match existing_skill(name)? {
        // The user keeps one elsewhere. A library copy would replace it
        // everywhere the name is used already.
        None if external_skill(name)?.is_some() => {
            installed.skills.insert(name.to_string(), String::new());
            return Ok(());
        }
        None if deleted == Deleted::Leave && installed.skills.contains_key(name) => return Ok(()),
        None => {}
        // Still exactly what Automatic wrote, so an update may replace it. A
        // folder that cannot be hashed is not.
        Some(existing)
            if existing == name
                && recorded.is_some_and(|recorded| {
                    skill_tree_sha(&dest).is_ok_and(|found| found == *recorded)
                }) =>
        {
            if recorded == Some(&sha) {
                return Ok(());
            }
            fs::rename(&dest, staged.path().join("old"))
                .map_err(|e| format!("move {}: {}", dest.display(), e))?;
        }
        Some(_) => {
            installed.skills.insert(name.to_string(), String::new());
            return Ok(());
        }
    }
    let copy = staged.path().join("new");
    let moved = copy_tree(&source, &copy)
        .and_then(|()| fs::rename(&copy, &dest).map_err(|e| format!("create {}: {}", dest.display(), e)));
    if let Err(e) = moved {
        let _ = fs::rename(staged.path().join("old"), &dest);
        return Err(e);
    }
    if installed.skills.insert(name.to_string(), sha).is_none() {
        record_recently_added("skills", name);
    }
    let text = fs::read_to_string(dest.join("SKILL.md")).map_err(|e| e.to_string())?;
    record_skill_scan_state(name, &scan_text_asset_report(AssetKind::Skill, &text).to_record())
}

/// The library's skill folder whose name `name` would collide with.
fn existing_skill(name: &str) -> Result<Option<String>, String> {
    let dir = get_library_skills_dir()?;
    folder_like(&dir, name)
}

/// A skill like `name` in another folder Automatic reads skills from.
fn external_skill(name: &str) -> Result<Option<String>, String> {
    for folder in external_skill_folders()? {
        if let Some(found) = folder_like(&folder, name)? {
            if folder.join(&found).join("SKILL.md").is_file() {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}

/// The entry of `dir` whose name differs from `name` by case or Unicode form
/// at most. `None` too when there is no such folder.
fn folder_like(dir: &std::path::Path, name: &str) -> Result<Option<String>, String> {
    let folded = fold_name(name);
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Failed to read {}: {}", dir.display(), e)),
    };
    Ok(entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .find(|existing| fold_name(existing) == folded))
}

/// The skill a project gets for `name`, under the name it is stored with:
/// the library's, or else the user's own in another skill folder.
pub(super) fn usable_skill(name: &str) -> Result<Option<String>, String> {
    let library = get_library_skills_dir()?;
    if let Some(found) = existing_skill(name)? {
        if library.join(&found).join("SKILL.md").is_file() {
            return Ok(Some(found));
        }
    }
    external_skill(name)
}

fn install_shared_server(
    server: &DefinedServer,
    installed: &mut Installed,
    deleted: Deleted,
) -> Result<(), String> {
    if let Some(known) = installed.servers.get_mut(&server.name) {
        let there = is_in_library(&known.entry)?;
        if known.created && there {
            update_created_entry(&known.entry, &mut known.written, server)?;
            return Ok(());
        }
        if !there && deleted == Deleted::Leave {
            return Ok(());
        }
        if there && is_shared_entry(known, server)? {
            return Ok(());
        }
        // Deleted, or the user's own entry is no longer the open server.
    }
    let shared = match reusable_entry(server.url())? {
        Some(entry) => SharedServer { entry, created: false, written: None },
        None => {
            let entry = free_server_name(&server.name)?;
            let config = serde_json::Value::Object(server.config.clone());
            create_mcp_server_config(&entry, &config.to_string())?;
            SharedServer { entry, created: true, written: Some(config_digest(&config)) }
        }
    };
    installed.servers.insert(server.name.clone(), shared);
    Ok(())
}

/// An entry the user already has for the open server at `url`. One that is
/// signed in, or that holds an account, is not open: a project would get that
/// account with nobody choosing it.
fn reusable_entry(url: &str) -> Result<Option<String>, String> {
    Ok(global_server_at(url)?.into_iter().find(|name| {
        connection_using_server(name).is_ok_and(|account| account.is_none())
            && crate::proxy::has_oauth_token(name, url).is_ok_and(|signed_in| !signed_in)
    }))
}

/// Whether the library has an entry `name`, readable or not.
fn is_in_library(name: &str) -> Result<bool, String> {
    Ok(list_mcp_server_configs()?.iter().any(|entry| entry == name))
}

/// Whether the entry behind `shared` still stands for `server`. One that
/// Automatic created does whatever the user changed in it. One that was the
/// user's does while it has the same address. Neither does once it holds an
/// account.
fn is_shared_entry(shared: &SharedServer, server: &DefinedServer) -> Result<bool, String> {
    let ours = shared.created
        || saved_mcp_server_url(&shared.entry)? == comparable_mcp_url(server.url());
    Ok(ours && connection_using_server(&shared.entry)?.is_none())
}

/// The library entries of the shared servers of `definition` that are still
/// there, whatever they are called now.
pub(super) fn shared_server_entries(
    definition: &IntegrationDefinition,
) -> Result<Vec<String>, String> {
    let installed = read_installed(&definition.id)?.unwrap_or_default();
    let mut entries = Vec::new();
    for server in definition.shared_servers() {
        let Some(shared) = installed.servers.get(&server.name) else {
            continue;
        };
        if is_in_library(&shared.entry)? && is_shared_entry(shared, server)? {
            entries.push(shared.entry.clone());
        }
    }
    Ok(entries)
}

/// A digest of a server config, the same whatever the order of its keys.
/// Automatic's own `_` fields do not count.
pub(super) fn config_digest(config: &serde_json::Value) -> String {
    let config = crate::sync::strip_internal_fields(config.clone());
    sha256_hex(&sort_keys(&config).to_string())
}

/// Bring the entry `name`, which Automatic created, in step with `server`.
/// Returns whether the entry changed.
///
/// `written` is the digest of what Automatic last wrote there. The entry is
/// replaced only while it still matches. After that the user changed it, and
/// it stays as it is until they put it back.
pub(super) fn update_created_entry(
    name: &str,
    written: &mut Option<String>,
    server: &DefinedServer,
) -> Result<bool, String> {
    let stored = match stored_mcp_server_config(name) {
        Ok(Some(stored)) => stored,
        Ok(None) => return Ok(false),
        Err(e) => {
            eprintln!("[automatic] left as it is: {}", e);
            return Ok(false);
        }
    };
    let config = serde_json::Value::Object(server.config.clone());
    let (found, wanted) = (config_digest(&stored), config_digest(&config));
    if found != wanted {
        if written.as_ref() != Some(&found) {
            return Ok(false);
        }
        save_mcp_server_config(name, &with_stored_scope(name, &config.to_string())?)?;
    }
    *written = Some(wanted.clone());
    Ok(found != wanted)
}

/// Follow a renamed library server in every integration's record, also one
/// whose definition cannot be read now. The names are swapped to undo it.
pub(super) fn rename_shared_server(old: &str, new: &str) -> Result<(), String> {
    // All read before any is written, so an unreadable one changes nothing.
    let mut renamed = Vec::new();
    for id in stored_ids()? {
        let Some(mut installed) = read_installed(&id)? else {
            continue;
        };
        let mut changed = false;
        for shared in installed.servers.values_mut().filter(|s| same_name(&s.entry, old)) {
            shared.entry = new.to_string();
            changed = true;
        }
        if changed {
            renamed.push((id, installed));
        }
    }
    renamed.iter().try_for_each(|(id, installed)| write_installed(id, installed))
}

pub(super) fn same_name(a: &str, b: &str) -> bool {
    fold_name(a) == fold_name(b)
}

/// The library servers every project may use whose address is `url`.
pub(super) fn global_server_at(url: &str) -> Result<Vec<String>, String> {
    let wanted = comparable_mcp_url(url);
    let mut found = Vec::new();
    for name in list_mcp_server_configs()? {
        // One broken file must not hide the others, and it is no match.
        let matches = saved_mcp_server_url(&name).is_ok_and(|saved| saved.is_some() && saved == wanted)
            && read_mcp_server_scope(&name).is_ok_and(|scope| scope.is_none());
        if matches {
            found.push(name);
        }
    }
    Ok(found)
}

/// A library server name nobody has: `base`, then `base` with a number.
/// Names that differ only by case or Unicode form count as taken.
fn free_server_name(base: &str) -> Result<String, String> {
    let taken: Vec<String> =
        list_mcp_server_configs()?.iter().map(|name| fold_name(name)).collect();
    std::iter::once(base.to_string())
        .chain((2..1000).map(|n| format!("{}-{}", base, n)))
        .find(|name| !taken.contains(&fold_name(name)))
        .ok_or_else(|| format!("No free server name for '{}'", base))
}

/// The ASCII letters and digits of `label`, lowercase, with `-` between the
/// runs. Empty for a label with none. Kept short, because agents put the server
/// name in front of every tool name and some limit the whole.
pub(super) fn label_slug(label: &str) -> String {
    label
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(24)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::super::store::fixtures::*;
    use super::*;
    use crate::core::{skill_exists, with_test_home};
    use serde_json::json;

    fn with_temp_home(test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), test);
    }

    fn skill_text(name: &str) -> String {
        fs::read_to_string(get_library_skills_dir().expect("dir").join(name).join("SKILL.md"))
            .expect("skill")
    }

    fn entries(id: &str) -> Vec<String> {
        let definition = active_definition(id).expect("readable").expect("active");
        shared_server_entries(&definition).expect("entries")
    }

    #[test]
    fn nothing_reaches_the_library_until_the_integration_is_used() {
        with_temp_home(|| {
            deliver(&[definition("alpha")]);
            assert!(!skill_exists("alpha-skill"));
            assert_eq!(list_mcp_server_configs().expect("list"), Vec::<String>::new());

            install_integration_items("alpha").expect("install");
            install_integration_items("alpha").expect("again");
            assert!(skill_exists("alpha-skill"));
            // The signed-in server belongs to a connection, so it is not here.
            assert_eq!(list_mcp_server_configs().expect("list"), ["alpha-docs"]);
            assert_eq!(entries("alpha"), ["alpha-docs"]);
        });
    }

    #[test]
    fn a_users_own_skill_of_the_same_name_is_never_changed() {
        with_temp_home(|| {
            // APFS treats these two names as one folder.
            crate::core::save_skill("Alpha-Skill", "Mine.").expect("save");
            deliver(&[definition("alpha")]);
            install_integration_items("alpha").expect("install");
            assert_eq!(skill_text("Alpha-Skill"), "Mine.");
            assert_eq!(existing_skill("alpha-skill").expect("list").as_deref(), Some("Alpha-Skill"));
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_users_own_skill_that_cannot_be_hashed_is_never_changed() {
        with_temp_home(|| {
            crate::core::save_skill("alpha-skill", "Mine.").expect("save");
            let folder = get_library_skills_dir().expect("dir").join("alpha-skill");
            std::os::unix::fs::symlink("SKILL.md", folder.join("link.md")).expect("link");
            skill_tree_sha(&folder).expect_err("a symlink has no hash");
            deliver(&[definition("alpha")]);
            install_integration_items("alpha").expect("install");
            install_integration_items("alpha").expect("again");
            assert_eq!(skill_text("alpha-skill"), "Mine.");
            assert!(folder.join("link.md").exists());
        });
    }

    #[test]
    fn a_users_own_skill_in_another_folder_is_used_as_it_is() {
        with_temp_home(|| {
            let folder = crate::core::get_claude_skills_dir().expect("dir").join("Alpha-Skill");
            fs::create_dir_all(&folder).expect("mkdir");
            fs::write(folder.join("SKILL.md"), "Mine.").expect("write");
            deliver(&[definition("alpha")]);
            install_integration_items("alpha").expect("install");
            assert!(!skill_exists("alpha-skill"), "no library copy shadows it");
            assert_eq!(usable_skill("alpha-skill"), Ok(Some("Alpha-Skill".to_string())));
        });
    }

    #[test]
    fn a_shared_server_never_reuses_an_entry_that_is_signed_in() {
        with_temp_home(|| {
            let url = "https://docs.item-open.dev/mcp";
            let config = json!({ "type": "http", "url": url }).to_string();
            for name in ["account", "signed-in"] {
                save_mcp_server_config(name, &config).expect("save");
            }
            crate::proxy::store_oauth_token("signed-in", url, "t").expect("token");
            // Another integration has its account at the open server's address.
            let mut other = definition("item-other");
            other["provides"]["mcp_servers"][0]["config"]["url"] = json!(url);
            deliver(&[other, definition("item-open")]);
            crate::core::integrations::adopt_integration_server("item-other", "account", "Mine")
                .expect("adopt");

            install_integration_items("item-open").expect("install");
            assert_eq!(entries("item-open"), ["item-open-docs"]);
        });
    }

    #[test]
    fn a_shared_server_renamed_while_its_definition_is_unreadable_is_still_found() {
        with_temp_home(|| {
            deliver(&[definition("alpha")]);
            install_integration_items("alpha").expect("install");
            let path = integration_dir("alpha").expect("dir").join("active/integration.json");
            let good = fs::read(&path).expect("read");
            fs::write(&path, "{").expect("damage");
            crate::core::rename_mcp_server_config("alpha-docs", "docs").expect("rename");
            fs::write(&path, good).expect("repair");
            assert_eq!(entries("alpha"), ["docs"]);
        });
    }

    #[test]
    fn an_update_replaces_an_untouched_skill_and_keeps_an_edited_one() {
        with_temp_home(|| {
            deliver_with(&[definition("alpha")], "First.").expect("deliver");
            install_integration_items("alpha").expect("install");
            deliver_with(&[definition("alpha")], "Second.").expect("deliver");
            install_integration_items("alpha").expect("update");
            assert!(skill_text("alpha-skill").contains("Second."));

            crate::core::save_skill("alpha-skill", "My edit.").expect("edit");
            deliver_with(&[definition("alpha")], "Third.").expect("deliver");
            install_integration_items("alpha").expect("update");
            assert_eq!(skill_text("alpha-skill"), "My edit.");
        });
    }

    #[test]
    fn an_item_the_user_deleted_comes_back_only_with_an_attach() {
        with_temp_home(|| {
            crate::core::save_skill("alpha-extra", "Mine.").expect("save");
            let mut both = definition("alpha");
            both["provides"]["skills"] = json!([{ "name": "alpha-skill" }, { "name": "alpha-extra" }]);
            deliver(&[both]);
            install_integration_items("alpha").expect("install");
            for skill in ["alpha-skill", "alpha-extra"] {
                crate::core::delete_skill(skill).expect("delete");
            }
            crate::core::delete_mcp_server_config("alpha-docs").expect("delete");

            assert!(!update_integration_items("alpha").expect("update"));
            assert!(!skill_exists("alpha-skill") && !skill_exists("alpha-extra"));
            assert_eq!(list_mcp_server_configs().expect("list"), Vec::<String>::new());

            install_integration_items("alpha").expect("attach");
            assert!(skill_exists("alpha-skill") && skill_exists("alpha-extra"));
            assert_eq!(entries("alpha"), ["alpha-docs"]);
        });
    }

    #[test]
    fn a_shared_server_reuses_an_entry_for_the_same_address_and_leaves_it_alone() {
        with_temp_home(|| {
            let mine = json!({ "type": "http", "url": "https://DOCS.alpha.dev:443/mcp", "headers": { "x": "y" } });
            save_mcp_server_config("my docs", &mine.to_string()).expect("save");
            deliver(&[definition("alpha")]);
            install_integration_items("alpha").expect("install");
            assert_eq!(entries("alpha"), ["my docs"]);
            assert_eq!(list_mcp_server_configs().expect("list"), ["my docs"]);
            let raw = crate::core::read_mcp_server_config("my docs").expect("read");
            assert_eq!(serde_json::from_str::<serde_json::Value>(&raw).expect("json"), mine);
        });
    }

    #[test]
    fn a_taken_name_gets_another_one() {
        with_temp_home(|| {
            save_mcp_server_config("Docs", r#"{"command":"x"}"#).expect("save");
            assert_eq!(free_server_name("docs").expect("name"), "docs-2");
            assert_eq!(free_server_name("other").expect("name"), "other");
            assert_eq!(label_slug(" Acme & Co. "), "acme-co");
            assert_eq!(label_slug("日本"), "");
        });
    }

    #[test]
    fn a_renamed_shared_server_is_still_found() {
        with_temp_home(|| {
            deliver(&[definition("alpha")]);
            install_integration_items("alpha").expect("install");
            crate::core::rename_mcp_server_config("alpha-docs", "docs").expect("rename");
            assert_eq!(entries("alpha"), ["docs"]);
            install_integration_items("alpha").expect("again");
            assert_eq!(list_mcp_server_configs().expect("list"), ["docs"], "no second copy");
        });
    }
}
