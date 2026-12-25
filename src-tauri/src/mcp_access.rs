//! Whether an agent may start a library MCP server, for the two verbs an
//! agent's config file can name: `mcp-proxy` (remote servers) and `mcp-run`
//! (local servers).
//!
//! Any repository can commit an agent config that runs either verb, so the
//! stub's arguments prove nothing. Both verbs read their server through
//! [`read_permitted_config`], which checks the project scope and the
//! integration account before any secret is read.

use std::path::Path;

use serde_json::Value;

/// Fail unless an agent running in `folder` may use the stored server
/// `server_name`.
///
/// The check uses the working directory the agent starts the verb in. An agent
/// that reads a `cwd` field from its config (Codex, VS Code) lets a config
/// name another folder, so this check cannot stop a config that names the
/// absolute path of an accepted checkout.
///
/// Sync writes such a config itself for a server that uses
/// `${workspaceFolder}`, because the server needs the folder. A copy of that
/// file in another checkout on this machine starts the server in the project it
/// was written for. The entry of a server that is only limited to a project
/// does not name the folder, so a copy of it is refused.
///
/// A project server is served only to the registered checkout around
/// `folder`, and only when that checkout accepted its id's project servers.
/// Global servers are open to every folder. The scope is read from the raw
/// file, so a refusal comes before any secret is read, including the
/// encrypted env and header values. Every error refuses.
///
/// A server that an integration created for an account has a second check: see
/// [`ensure_account_may_be_used`].
///
/// Returns the scope it checked, so the caller can confirm the config it
/// reads next still carries it.
pub(crate) fn ensure_server_may_start(
    server_name: &str,
    folder: Option<&Path>,
) -> Result<Option<String>, String> {
    let scope = ensure_scope_allows(server_name, folder)?;
    ensure_account_may_be_used(server_name, folder)?;
    Ok(scope)
}

/// Fail when `server_name` was created for an integration's account and the
/// registered checkout around `folder` has not picked that account.
///
/// Sync leaves such a server out of the checkout's files. A repository can
/// still commit a config that starts it, which only this check stops.
fn ensure_account_may_be_used(
    server_name: &str,
    folder: Option<&Path>,
) -> Result<(), String> {
    let refuse = |why: String| {
        format!("Automatic will not start MCP server '{}': {}", server_name, why)
    };
    let created = crate::core::integrations::created_account(server_name)
        .map_err(|e| refuse(format!("its account could not be checked: {}", e)))?;
    let Some(account) = created else {
        return Ok(());
    };
    let folder = folder.ok_or_else(|| refuse("the agent's folder is not known.".into()))?;
    let summaries = crate::core::get_project_summaries()
        .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?;
    let Some(checkout) = crate::core::reading_checkout_of(Some(folder), &summaries) else {
        return Err(refuse(format!(
            "it holds an account, and '{}' is not in a project registered in Automatic. Add the project, then attach the integration to it.",
            folder.display()
        )));
    };
    // Without a key the checkout could only be found by name, which another
    // checkout may share.
    let picked = !checkout.local_key.is_empty()
        && crate::core::checkout_uses_account(&checkout.local_key, &account.integration, &account.id)
            .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?;
    if picked {
        return Ok(());
    }
    Err(refuse(format!(
        "project '{}' does not use this account. Attach the integration '{}' to the project in the Automatic app.",
        checkout.name, account.integration
    )))
}

/// The project scope half of [`ensure_server_may_start`].
fn ensure_scope_allows(
    server_name: &str,
    folder: Option<&Path>,
) -> Result<Option<String>, String> {
    let refuse = |why: String| {
        format!(
            "Automatic will not start project MCP server '{}': {}",
            server_name, why
        )
    };
    let owner = match crate::core::read_mcp_server_scope(server_name) {
        Ok(None) => return Ok(None),
        Ok(Some(owner)) => owner,
        // The scope is unknown here, so the message does not call it a
        // project server.
        Err(e) => {
            return Err(format!(
                "Automatic will not start MCP server '{}': it could not be checked: {}",
                server_name, e
            ))
        }
    };
    let folder = folder.ok_or_else(|| refuse("the agent's folder is not known.".into()))?;
    let summaries = crate::core::get_project_summaries()
        .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?;
    let Some(checkout) = crate::core::reading_checkout_of(Some(folder), &summaries) else {
        return Err(refuse(format!(
            "'{}' is not in a project registered in Automatic.",
            folder.display()
        )));
    };
    if checkout.id != owner {
        return Err(refuse(format!(
            "it belongs to another project, not '{}'. Make it available to all projects to \
             use it here.",
            checkout.name
        )));
    }
    // Without a key the checkout could only be found by name, which another
    // checkout may share, so it counts as not accepted.
    let accepted = if checkout.local_key.is_empty() {
        None
    } else {
        crate::core::checkout_accepted_mcp_scope_id(&checkout.local_key)
            .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?
    };
    if accepted.as_deref() == Some(owner.as_str()) {
        return Ok(Some(owner));
    }
    Err(refuse(format!(
        "project '{}' has not accepted its project MCP servers. Open it in the Automatic app \
         and accept them.",
        checkout.name
    )))
}

/// The decrypted config of `server_name`, for an agent running in `folder`
/// that [`ensure_server_may_start`] accepts.
///
/// The file is read twice: once raw for the scope, and once for the values. A
/// save between the reads must not slip a different scope past the check, so
/// the scope is compared again on the config that is returned. An error names
/// the server and never holds a value.
pub(crate) fn read_permitted_config(server_name: &str, folder: Option<&Path>) -> Result<Value, String> {
    let checked = ensure_server_may_start(server_name, folder)?;
    let raw = crate::core::read_mcp_server_config(server_name)
        .map_err(|e| format!("MCP server '{}' could not be read: {}", server_name, e))?;
    let config: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("The config of MCP server '{}' is not valid: {}", server_name, e))?;
    if crate::core::config_scope(&config) != checked.as_deref() {
        return Err(format!(
            "MCP server '{}' changed while it was starting. Start the agent again.",
            server_name
        ));
    }
    Ok(config)
}
