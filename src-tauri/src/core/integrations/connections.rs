//! Accounts: which library MCP server holds the sign-in of which account.
//!
//! One JSON file for each in `~/.automatic/connections/`. The file names the
//! server entry and never holds a secret. The token stays in the secret
//! store, filed under that entry and its address.

use std::fs;
use std::future::Future;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::definition::{is_valid_integration_id, IntegrationDefinition, SignInMethod};
use super::items::{free_server_name, global_server_at, same_name};
use super::store::active_definition;
use crate::core::mcp_servers::{
    create_mcp_server_config, mcp_server_url_is, remove_mcp_server_entry, save_mcp_server_config,
    saved_mcp_server_url,
};
use crate::core::paths::get_automatic_dir;
use crate::core::settings::write_atomically;
use crate::core::{hold_library_writes, now_iso8601};
use crate::oauth::SignedIn;

/// One account of one integration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationConnection {
    pub id: String,
    pub integration: String,
    /// The user's name for the account.
    pub label: String,
    pub method: SignInMethod,
    /// The library MCP server that holds the sign-in.
    pub server: String,
    pub created_at: String,
    /// Whether the server entry was there first. Disconnecting keeps it then.
    #[serde(default)]
    pub adopted: bool,
    /// Fields this version does not know, kept for a later one.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What a sign-in must ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInRequest {
    pub url: String,
    /// The exact scopes, or `None` to ask for what the server offers.
    pub scopes: Option<Vec<String>>,
}

// ── Records ──────────────────────────────────────────────────────────────────

fn connections_dir() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("connections"))
}

fn record_path(id: &str) -> Result<PathBuf, String> {
    // Ids are UUIDs. A project's registry entry names one, so check it.
    if !is_valid_integration_id(id) {
        return Err(format!("'{}' is not a valid connection id", id));
    }
    Ok(connections_dir()?.join(format!("{}.json", id)))
}

/// The connection `id`, or `None` when there is none. One that is there and
/// cannot be read is an error, so nobody takes it for disconnected.
pub fn read_connection(id: &str) -> Result<Option<IntegrationConnection>, String> {
    let path = record_path(id)?;
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Failed to read {}: {}", path.display(), e)),
    };
    let mut connection: IntegrationConnection =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid {}: {}", path.display(), e))?;
    // The file name is the id everything else uses.
    connection.id = id.to_string();
    Ok(Some(connection))
}

fn existing_connection(id: &str) -> Result<IntegrationConnection, String> {
    read_connection(id)?.ok_or_else(|| "This account is no longer connected.".to_string())
}

/// Every connection, oldest first. An unreadable record is logged and left
/// out, so it hides no other.
pub fn list_connections() -> Result<Vec<IntegrationConnection>, String> {
    let dir = connections_dir()?;
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Failed to read {}: {}", dir.display(), e)),
    };
    let mut connections = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if path.extension().is_none_or(|ext| ext != "json") || !is_valid_integration_id(id) {
            continue;
        }
        match read_connection(id) {
            Ok(connection) => connections.extend(connection),
            Err(e) => eprintln!("[automatic] {}", e),
        }
    }
    connections.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    Ok(connections)
}

/// The connections of one integration, oldest first.
pub fn connections_of(integration: &str) -> Result<Vec<IntegrationConnection>, String> {
    let mut connections = list_connections()?;
    connections.retain(|connection| connection.integration == integration);
    Ok(connections)
}

/// The connection that signs in through the library server `server`.
pub fn connection_using_server(server: &str) -> Result<Option<IntegrationConnection>, String> {
    Ok(list_connections()?.into_iter().find(|connection| same_name(&connection.server, server)))
}

/// The name of the integration behind the library server `server`, for a
/// message that refuses to delete it. `None` when no account uses it.
pub fn integration_using_server(server: &str) -> Result<Option<String>, String> {
    let Some(connection) = connection_using_server(server)? else {
        return Ok(None);
    };
    let name = active_definition(&connection.integration).ok().flatten().map(|d| d.name);
    Ok(Some(name.unwrap_or(connection.integration)))
}

fn write_connection(connection: &IntegrationConnection) -> Result<(), String> {
    let text = serde_json::to_string_pretty(connection).map_err(|e| e.to_string())?;
    write_atomically(&record_path(&connection.id)?, &text)
}

fn new_connection(
    definition: &IntegrationDefinition,
    label: String,
    server: String,
    adopted: bool,
) -> IntegrationConnection {
    IntegrationConnection {
        id: uuid::Uuid::new_v4().to_string(),
        integration: definition.id.clone(),
        label,
        method: SignInMethod::McpOauth,
        server,
        created_at: now_iso8601(),
        adopted,
        extra: Map::new(),
    }
}

// ── Connect ──────────────────────────────────────────────────────────────────

fn connectable(id: &str) -> Result<IntegrationDefinition, String> {
    let definition =
        active_definition(id)?.ok_or_else(|| format!("There is no integration '{}'", id))?;
    if definition.sign_in_server().is_none() {
        return Err(format!("{} needs no account.", definition.name));
    }
    Ok(definition)
}

/// `label` without outer spaces, refused when it is empty or another account
/// of the integration has it. `except` is the account being renamed.
fn checked_label(integration: &str, label: &str, except: Option<&str>) -> Result<String, String> {
    let label = label.trim();
    if label.is_empty() || label.chars().any(char::is_control) {
        return Err("Give the account a name.".to_string());
    }
    let taken = connections_of(integration)?
        .into_iter()
        .any(|other| Some(other.id.as_str()) != except && same_name(&other.label, label));
    if taken {
        return Err(format!("There is already an account named '{}'.", label));
    }
    Ok(label.to_string())
}

/// Sign in to a new account of the integration `id` and record it.
///
/// `sign_in` runs first and nothing is written until it succeeds, so a failed
/// or cancelled sign-in, or an app that quits meanwhile, leaves nothing. No
/// lock is held while the user is in the browser.
pub async fn connect_integration<F, Fut>(
    id: &str,
    label: &str,
    sign_in: F,
) -> Result<IntegrationConnection, String>
where
    F: FnOnce(SignInRequest) -> Fut,
    Fut: Future<Output = Result<SignedIn, String>>,
{
    let request = {
        let definition = connectable(id)?;
        checked_label(id, label, None)?;
        sign_in_request(&definition)?
    };
    let signed_in = sign_in(request.clone()).await?;
    record_new_account(id, label, &request, &signed_in)
}

fn sign_in_request(definition: &IntegrationDefinition) -> Result<SignInRequest, String> {
    let server = definition
        .sign_in_server()
        .ok_or_else(|| format!("{} needs no account.", definition.name))?;
    Ok(SignInRequest {
        url: server.url().to_string(),
        scopes: definition.scopes().map(<[String]>::to_vec),
    })
}

/// Write the entry, its token and the record of a sign-in that succeeded. A
/// failure takes back the ones already written.
fn record_new_account(
    id: &str,
    label: &str,
    request: &SignInRequest,
    signed_in: &SignedIn,
) -> Result<IntegrationConnection, String> {
    let _writes = hold_library_writes();
    // Read again: the user may have spent minutes in the browser.
    let definition = connectable(id)?;
    let label = checked_label(id, label, None)?;
    if sign_in_request(&definition)? != *request {
        return Err(format!("{} changed while you signed in. Connect again.", definition.name));
    }
    let server = definition.sign_in_server().ok_or("The sign-in server is gone.")?;
    let name = free_server_name(&server.name, &label)?;
    create_mcp_server_config(&name, &Value::Object(server.config.clone()).to_string())?;

    let connection = new_connection(&definition, label, name.clone(), false);
    let stored = crate::oauth::store_sign_in(&name, &request.url, signed_in)
        .and_then(|()| write_connection(&connection));
    if let Err(error) = stored {
        if let Err(e) = remove_mcp_server_entry(&name) {
            eprintln!("[automatic] could not take back the MCP server '{}': {}", name, e);
        }
        return Err(error);
    }
    crate::core::invalidate_connection_status(&name);
    Ok(connection)
}

// ── Adopt ────────────────────────────────────────────────────────────────────

/// Library servers that could be an account of `definition` already: ones at
/// its sign-in address that every project may use and no account has.
pub fn adoptable_servers(definition: &IntegrationDefinition) -> Result<Vec<String>, String> {
    let Some(server) = definition.sign_in_server() else {
        return Ok(Vec::new());
    };
    let connections = list_connections()?;
    let mut servers = global_server_at(server.url())?;
    servers.retain(|name| !connections.iter().any(|c| same_name(&c.server, name)));
    Ok(servers)
}

/// Record the existing library server `server` as an account of `id`. Changes
/// neither the entry nor its token.
pub fn adopt_integration_server(
    id: &str,
    server: &str,
    label: &str,
) -> Result<IntegrationConnection, String> {
    let _writes = hold_library_writes();
    let definition = connectable(id)?;
    let label = checked_label(id, label, None)?;
    if let Some(name) = integration_using_server(server)? {
        return Err(format!("MCP server '{}' already belongs to a {} account.", server, name));
    }
    let server = adoptable_servers(&definition)?
        .into_iter()
        .find(|name| same_name(name, server))
        .ok_or_else(|| {
            format!("MCP server '{}' does not connect to {}.", server, definition.name)
        })?;
    let connection = new_connection(&definition, label, server, true);
    write_connection(&connection)?;
    Ok(connection)
}

// ── Change ───────────────────────────────────────────────────────────────────

/// Give an account another label. Its server entry keeps its name.
pub fn rename_integration_connection(id: &str, label: &str) -> Result<(), String> {
    let _writes = hold_library_writes();
    let mut connection = existing_connection(id)?;
    connection.label = checked_label(&connection.integration, label, Some(id))?;
    write_connection(&connection)
}

/// The server entry and address to sign in at again for the connection `id`.
/// Refused when the entry no longer points at the integration: the scopes are
/// for that service, not for wherever the entry points now.
pub fn sign_in_again_at(id: &str) -> Result<(String, String), String> {
    let connection = existing_connection(id)?;
    let request = sign_in_request(&connectable(&connection.integration)?)?;
    if !mcp_server_url_is(&connection.server, &request.url)? {
        return Err(format!(
            "MCP server '{}' is missing or no longer points at {}. Disconnect this account, then connect it again.",
            connection.server, request.url
        ));
    }
    Ok((connection.server, request.url))
}

/// The scopes a sign-in to the library server `server` at `url` asks for,
/// when it is an integration's account and its definition lists them.
pub fn sign_in_scopes(server: &str, url: &str) -> Result<Option<Vec<String>>, String> {
    let Some(connection) = connection_using_server(server)? else {
        return Ok(None);
    };
    let Some(definition) = active_definition(&connection.integration)? else {
        return Ok(None);
    };
    let points_at_it = definition.sign_in_server().is_some_and(|defined| {
        crate::core::comparable_mcp_url(defined.url()) == crate::core::comparable_mcp_url(url)
    });
    Ok(if points_at_it { definition.scopes().map(<[String]>::to_vec) } else { None })
}

/// Remove the sign-in of the connection `id`, then its server entry when
/// Automatic created it, then its record. Returns the record.
///
/// The record goes last, so a failure leaves an account the user can
/// disconnect again. The caller takes the entry out of the projects.
pub fn disconnect_integration(id: &str) -> Result<IntegrationConnection, String> {
    let _writes = hold_library_writes();
    let connection = existing_connection(id)?;
    if let Some(url) = saved_mcp_server_url(&connection.server)? {
        crate::proxy::remove_oauth_sign_in(&connection.server, &url)?;
    }
    if !connection.adopted {
        remove_mcp_server_entry(&connection.server)?;
    }
    let path = record_path(id)?;
    fs::remove_file(&path).map_err(|e| format!("Could not remove {}: {}", path.display(), e))?;
    crate::core::invalidate_connection_status(&connection.server);
    Ok(connection)
}

/// Point the entries Automatic created for `definition` at its current
/// address, after an approved update moved it. The token was issued for the
/// old address, so the account then needs to sign in again. An adopted entry
/// is the user's and stays as it is. Returns whether any entry changed.
pub(super) fn update_created_servers(definition: &IntegrationDefinition) -> Result<bool, String> {
    let Some(server) = definition.sign_in_server() else {
        return Ok(false);
    };
    let mut changed = false;
    let config = Value::Object(server.config.clone()).to_string();
    for connection in connections_of(&definition.id)?.iter().filter(|c| !c.adopted) {
        let gone = saved_mcp_server_url(&connection.server)?.is_none();
        if !gone && !mcp_server_url_is(&connection.server, server.url())? {
            save_mcp_server_config(&connection.server, &config)?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Follow a renamed library server in the connection that uses it. The names
/// are swapped to undo it.
pub(super) fn rename_connection_server(old: &str, new: &str) -> Result<(), String> {
    let Some(mut connection) = connection_using_server(old)? else {
        return Ok(());
    };
    connection.server = new.to_string();
    write_connection(&connection)
}

/// Whether the entry behind `connection` is still in the library at the
/// integration's address, so a project can use it.
pub(super) fn has_usable_server(
    connection: &IntegrationConnection,
    definition: &IntegrationDefinition,
) -> Result<bool, String> {
    match definition.sign_in_server() {
        Some(server) => mcp_server_url_is(&connection.server, server.url()),
        None => Ok(false),
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// Run `connect_integration` with `answer` in place of the browser.
    pub(crate) fn connect_with(
        id: &str,
        label: &str,
        answer: impl FnOnce(SignInRequest) -> Result<SignedIn, String>,
    ) -> Result<IntegrationConnection, String> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime")
            .block_on(connect_integration(id, label, |request| async move { answer(request) }))
    }

    /// Connect an account whose token is `<label>-token`.
    pub(crate) fn connect(id: &str, label: &str) -> IntegrationConnection {
        connect_with(id, label, |_| Ok(SignedIn::fixture(&format!("{}-token", label))))
            .expect("connect")
    }
}

/// The secret store is shared by every test in the process, so each test has
/// an integration id of its own.
#[cfg(test)]
mod tests {
    use super::super::store::{activate_available, fixtures::*};
    use super::fixtures::*;
    use super::*;
    use crate::core::{list_mcp_server_configs, read_mcp_server_config, with_test_home};
    use crate::proxy::{has_oauth_token, load_oauth_token, store_oauth_token};
    use serde_json::json;

    fn with_temp_home(test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), test);
    }

    fn servers() -> Vec<String> {
        list_mcp_server_configs().expect("servers")
    }

    fn url(id: &str) -> String {
        format!("https://{}.dev/mcp", id)
    }

    fn save_server(name: &str, url: &str) {
        save_mcp_server_config(name, &json!({ "type": "http", "url": url }).to_string())
            .expect("save");
    }

    #[test]
    fn a_failed_sign_in_leaves_nothing_behind() {
        with_temp_home(|| {
            deliver(&[definition("con-fail")]);
            connect_with("con-fail", "Acme", |_| Err("cancelled".into())).expect_err("fails");
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(list_connections().expect("list"), []);
            assert_eq!(has_oauth_token("con-fail", &url("con-fail")), Ok(false));
        });
    }

    #[test]
    fn a_connection_that_cannot_be_recorded_takes_its_server_and_token_back() {
        with_temp_home(|| {
            deliver(&[definition("con-undo")]);
            // A file where the records folder belongs.
            let dir = connections_dir().expect("dir");
            fs::write(&dir, "").expect("write");
            connect_with("con-undo", "Acme", |_| Ok(SignedIn::fixture("t"))).expect_err("fails");
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(has_oauth_token("con-undo", &url("con-undo")), Ok(false));
        });
    }

    #[test]
    fn a_definition_that_changes_during_the_sign_in_is_refused() {
        with_temp_home(|| {
            deliver(&[definition("con-moved")]);
            let result = connect_with("con-moved", "Acme", |_| {
                let mut moved = definition("con-moved");
                moved["provides"]["mcp_servers"][0]["config"]["url"] = json!("https://new.dev/mcp");
                deliver(&[moved]);
                activate_available("con-moved").expect("approve");
                Ok(SignedIn::fixture("t"))
            });
            assert!(result.expect_err("refused").contains("changed while you signed in"));
            assert_eq!(servers(), Vec::<String>::new());
        });
    }

    #[test]
    fn a_connection_records_its_server_and_no_secret() {
        with_temp_home(|| {
            deliver(&[definition("con-ok")]);
            let mut asked = None;
            let connection = connect_with("con-ok", " Acme ", |request| {
                asked = Some(request);
                Ok(SignedIn::fixture("very-secret"))
            })
            .expect("connect");
            assert_eq!(
                asked,
                Some(SignInRequest { url: url("con-ok"), scopes: Some(vec!["read".into()]) })
            );
            assert_eq!((connection.label.as_str(), connection.server.as_str()), ("Acme", "con-ok"));
            assert_eq!(load_oauth_token("con-ok", &url("con-ok")).as_deref(), Ok("very-secret"));
            assert_eq!(read_connection(&connection.id), Ok(Some(connection.clone())));

            let record = fs::read_to_string(record_path(&connection.id).expect("path")).expect("read");
            let entry = read_mcp_server_config("con-ok").expect("read");
            for text in [record, entry] {
                assert!(!text.contains("very-secret") && !text.contains("refresh"), "{}", text);
            }
            let mut keys: Vec<String> = serde_json::to_value(&connection)
                .expect("json").as_object().expect("object").keys().cloned().collect();
            keys.sort();
            assert_eq!(
                keys,
                ["adopted", "created_at", "id", "integration", "label", "method", "server"]
            );
        });
    }

    #[test]
    fn each_account_has_its_own_server_and_its_own_label() {
        with_temp_home(|| {
            // Differs only by case, so the name is taken.
            save_mcp_server_config("Con-Two", r#"{"command":"x"}"#).expect("save");
            deliver(&[definition("con-two")]);
            assert_eq!(connect("con-two", "Acme").server, "con-two-acme");
            assert_eq!(connect("con-two", "Beta").server, "con-two-beta");
            assert_eq!(load_oauth_token("con-two-acme", &url("con-two")).as_deref(), Ok("Acme-token"));
            let again = connect_with("con-two", "ACME", |_| panic!("asked before the check"));
            assert!(again.expect_err("taken").contains("already an account"));
            assert_eq!(connections_of("con-two").expect("list").len(), 2);
        });
    }

    #[test]
    fn adopting_a_server_changes_neither_its_config_nor_its_token() {
        with_temp_home(|| {
            let mine = json!({ "type": "http", "url": "https://CON-ADOPT.dev:443/mcp", "headers": { "x": "y" } });
            save_mcp_server_config("mine", &mine.to_string()).expect("save");
            save_server("other", "https://other.dev/mcp");
            let saved = saved_mcp_server_url("mine").expect("read").expect("url");
            store_oauth_token("mine", &saved, "kept").expect("token");
            deliver(&[definition("con-adopt")]);
            let before = read_mcp_server_config("mine").expect("read");

            let definition = connectable("con-adopt").expect("definition");
            assert_eq!(adoptable_servers(&definition).expect("list"), ["mine"]);
            adopt_integration_server("con-adopt", "other", "No").expect_err("another service");
            let connection = adopt_integration_server("con-adopt", "mine", "Mine").expect("adopt");
            assert!(connection.adopted);
            assert_eq!(read_mcp_server_config("mine").expect("read"), before);
            assert_eq!(load_oauth_token("mine", &saved).as_deref(), Ok("kept"));

            // One server, one connection.
            assert_eq!(adoptable_servers(&definition).expect("list"), Vec::<String>::new());
            let again = adopt_integration_server("con-adopt", "Mine", "Second");
            assert!(again.expect_err("taken").contains("already belongs"));

            disconnect_integration(&connection.id).expect("disconnect");
            assert_eq!(read_mcp_server_config("mine").expect("read"), before, "the entry stays");
            assert_eq!(has_oauth_token("mine", &saved), Ok(false));
            assert_eq!(list_connections().expect("list"), []);
        });
    }

    #[test]
    fn disconnecting_removes_what_connecting_created() {
        with_temp_home(|| {
            deliver(&[definition("con-gone")]);
            let connection = connect("con-gone", "Acme");
            disconnect_integration(&connection.id).expect("disconnect");
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(has_oauth_token("con-gone", &url("con-gone")), Ok(false));
            assert_eq!(list_connections().expect("list"), []);
        });
    }

    #[test]
    fn a_disconnect_that_cannot_remove_the_token_can_run_again() {
        with_temp_home(|| {
            deliver(&[definition("con-retry")]);
            let connection = connect("con-retry", "Acme");
            let entry = crate::proxy::oauth_token_entry("con-retry", &url("con-retry"));
            use crate::core::secret_store::{set_test_fault, TestFault};
            set_test_fault(&entry, Some(TestFault::Unreadable));
            let failed = disconnect_integration(&connection.id);
            set_test_fault(&entry, None);
            failed.expect_err("the store refused");
            assert_eq!(connections_of("con-retry").expect("list"), std::slice::from_ref(&connection));
            disconnect_integration(&connection.id).expect("again");
            assert_eq!(has_oauth_token("con-retry", &url("con-retry")), Ok(false));
        });
    }

    #[test]
    fn a_server_with_an_account_cannot_be_deleted_elsewhere() {
        with_temp_home(|| {
            deliver(&[definition("con-keep")]);
            connect("con-keep", "Acme");
            let refused = [
                crate::core::delete_mcp_server_config("con-keep"),
                crate::commands::delete_mcp_server_config("con-keep"),
            ];
            for result in refused {
                let message = result.expect_err("refused");
                assert!(message.contains("CON-KEEP account"), "{}", message);
            }
            assert_eq!(servers(), ["con-keep"]);
        });
    }

    #[test]
    fn a_renamed_server_keeps_its_account() {
        with_temp_home(|| {
            deliver(&[definition("con-name")]);
            let id = connect("con-name", "Acme").id;
            crate::core::rename_mcp_server_config("con-name", "work").expect("rename");
            let connection = read_connection(&id).expect("read").expect("there");
            assert_eq!(connection.server, "work");
            assert_eq!(load_oauth_token("work", &url("con-name")).as_deref(), Ok("Acme-token"));

            save_server("taken", "https://taken.dev/mcp");
            crate::core::rename_mcp_server_config("work", "taken").expect_err("taken");
            let connection = read_connection(&id).expect("read").expect("there");
            assert_eq!(connection.server, "work", "a refused rename changes nothing");
        });
    }

    #[test]
    fn only_an_account_still_at_the_service_signs_in_with_its_scopes() {
        with_temp_home(|| {
            deliver(&[definition("con-scope")]);
            let id = connect("con-scope", "Acme").id;
            let scopes = |server: &str, url: &str| sign_in_scopes(server, url).expect("scopes");
            assert_eq!(scopes("con-scope", &url("con-scope")), Some(vec!["read".to_string()]));
            assert_eq!(scopes("con-scope", "https://other.dev/mcp"), None);
            assert_eq!(scopes("unrelated", &url("con-scope")), None);
            assert_eq!(sign_in_again_at(&id), Ok(("con-scope".into(), url("con-scope"))));

            save_server("con-scope", "https://other.dev/mcp");
            sign_in_again_at(&id).expect_err("the entry points elsewhere");
        });
    }

    #[test]
    fn one_unreadable_record_hides_no_other() {
        with_temp_home(|| {
            deliver(&[definition("con-bad")]);
            let good = connect("con-bad", "Acme");
            fs::write(connections_dir().expect("dir").join("broken.json"), "{").expect("write");
            assert_eq!(list_connections().expect("list"), [good]);
            read_connection("broken").expect_err("not taken for missing");
            read_connection("../settings").expect_err("not an id");
        });
    }
}
