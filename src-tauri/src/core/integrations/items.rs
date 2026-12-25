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
use super::store::{active_definition, active_skill_dir, copy_tree, integration_dir, staging_dir};
use crate::core::asset_security::{scan_text_asset_report, AssetKind};
use crate::core::mcp_servers::{
    comparable_mcp_url, create_mcp_server_config, list_mcp_server_configs, save_mcp_server_config,
    saved_mcp_server_url,
};
use crate::core::paths::get_library_skills_dir;
use crate::core::remote_skill_folders::skill_tree_sha;
use crate::core::remote_sources::fold_name;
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
pub(super) fn update_integration_items(id: &str) -> Result<bool, String> {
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
    let moved = servers_moved(&definition, &installed);
    let outcome = install_all(&definition, &mut installed, deleted);
    let changed = before.as_ref() != Some(&installed);
    if changed {
        write_installed(id, &installed)?;
    }
    outcome.map(|()| changed || moved)
}

/// Whether a shared server Automatic created is at an address an update has
/// moved. The record names the same entry afterwards, so it cannot tell.
fn servers_moved(definition: &IntegrationDefinition, installed: &Installed) -> bool {
    definition.shared_servers().any(|server| {
        installed.servers.get(&server.name).is_some_and(|known| {
            saved_mcp_server_url(&known.entry)
                .is_ok_and(|url| url.is_some() && url != comparable_mcp_url(server.url()))
        })
    })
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
    match existing_skill(name)? {
        None if deleted == Deleted::Leave && installed.skills.contains_key(name) => return Ok(()),
        None => {}
        // Still exactly what Automatic wrote, so an update may replace it.
        Some(existing)
            if existing == name && installed.skills.get(name) == skill_tree_sha(&dest).ok().as_ref() =>
        {
            if installed.skills.get(name) == Some(&sha) {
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
    let folded = fold_name(name);
    Ok(fs::read_dir(&dir)
        .map_err(|e| format!("Failed to read {}: {}", dir.display(), e))?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .find(|existing| fold_name(existing) == folded))
}

fn install_shared_server(
    server: &DefinedServer,
    installed: &mut Installed,
    deleted: Deleted,
) -> Result<(), String> {
    let wanted = comparable_mcp_url(server.url());
    let config = serde_json::Value::Object(server.config.clone()).to_string();
    if let Some(known) = installed.servers.get(&server.name) {
        match saved_mcp_server_url(&known.entry)? {
            url if url == wanted => return Ok(()),
            // The address moved with an approved update.
            Some(_) if known.created => return save_mcp_server_config(&known.entry, &config),
            None if deleted == Deleted::Leave => return Ok(()),
            // Deleted, or the user's own entry now points elsewhere.
            _ => {}
        }
    }
    let (entry, created) = match global_server_at(server.url())?.into_iter().next() {
        Some(existing) => (existing, false),
        None => {
            let name = free_server_name(&server.name, "")?;
            create_mcp_server_config(&name, &config)?;
            (name, true)
        }
    };
    installed.servers.insert(server.name.clone(), SharedServer { entry, created });
    Ok(())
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
        if saved_mcp_server_url(&shared.entry)? == comparable_mcp_url(server.url()) {
            entries.push(shared.entry.clone());
        }
    }
    Ok(entries)
}

/// Follow a renamed library server in every integration's record. The names
/// are swapped to undo it.
pub(super) fn rename_shared_server(old: &str, new: &str) -> Result<(), String> {
    for definition in super::store::active_definitions()? {
        let Some(mut installed) = read_installed(&definition.id)? else {
            continue;
        };
        let mut changed = false;
        for shared in installed.servers.values_mut().filter(|s| same_name(&s.entry, old)) {
            shared.entry = new.to_string();
            changed = true;
        }
        if changed {
            write_installed(&definition.id, &installed)?;
        }
    }
    Ok(())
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

/// A library server name nobody has: `base`, then `base` with the account's
/// label, then with a number. Names that differ only by case or Unicode form
/// count as taken.
pub(super) fn free_server_name(base: &str, label: &str) -> Result<String, String> {
    let taken: Vec<String> =
        list_mcp_server_configs()?.iter().map(|name| fold_name(name)).collect();
    let slug = label_slug(label);
    let labelled = if slug.is_empty() { base.to_string() } else { format!("{}-{}", base, slug) };
    [base.to_string(), labelled.clone()]
        .into_iter()
        .chain((2..1000).map(|n| format!("{}-{}", labelled, n)))
        .find(|name| !taken.contains(&fold_name(name)))
        .ok_or_else(|| format!("No free server name for '{}'", base))
}

/// The ASCII letters and digits of `label`, lowercase, with `-` between the
/// runs. Empty for a label with none.
fn label_slug(label: &str) -> String {
    label
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(40)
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
            for name in ["Linear", "linear-acme-co"] {
                save_mcp_server_config(name, r#"{"command":"x"}"#).expect("save");
            }
            assert_eq!(free_server_name("linear", "").expect("name"), "linear-2");
            assert_eq!(free_server_name("linear", "Beta").expect("name"), "linear-beta");
            assert_eq!(free_server_name("linear", " Acme & Co. ").expect("name"), "linear-acme-co-2");
            assert_eq!(free_server_name("linear", "日本").expect("name"), "linear-2");
            assert_eq!(free_server_name("other", "Acme").expect("name"), "other");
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
