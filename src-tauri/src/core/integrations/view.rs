//! What the interface shows for each integration.

use std::collections::BTreeMap;
use std::fs;

use serde::Serialize;

use super::attachment::project_account;
use super::connections::{adoptable_servers, connections_of, IntegrationConnection};
use super::definition::{IntegrationDefinition, SignIn, SignInMethod};
use super::store::{active_definitions, active_skill_dir, waiting_update, IntegrationUpdate};
use crate::core::{
    cached_connection_statuses, extract_frontmatter_description, list_mcp_server_local_status,
    list_project_idents, local_key_of, read_project, McpConnectionState, McpConnectionStatus,
    Project,
};

/// One integration, with its accounts and the projects that use it.
#[derive(Debug, Clone, Serialize)]
pub struct IntegrationView {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub description: String,
    pub icon: String,
    pub docs_url: Option<String>,
    pub version: String,
    pub category: String,
    pub servers: Vec<ServerView>,
    pub skills: Vec<SkillView>,
    /// Machine names of the rules it provides.
    pub rules: Vec<String>,
    /// Empty when it needs no account.
    pub sign_in: Vec<SignInView>,
    pub connections: Vec<ConnectionView>,
    pub adoptable: Vec<AdoptableServer>,
    pub projects: Vec<ProjectUse>,
    pub update: Option<IntegrationUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerView {
    pub name: String,
    pub url: String,
    pub needs_sign_in: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillView {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignInView {
    pub method: SignInMethod,
    /// The exact scopes a sign-in asks for. `None` means every scope the
    /// server offers.
    pub scopes: Option<Vec<String>>,
}

/// An existing library server that can become an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdoptableServer {
    pub server: String,
}

/// A project that attached the integration and confirmed it on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectUse {
    pub name: String,
    pub local_key: Option<String>,
    /// The account it uses. `None` means it needs connecting.
    pub connection_id: Option<String>,
}

/// One account, as the interface shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionView {
    pub id: String,
    pub label: String,
    pub server: String,
    pub adopted: bool,
    pub status: McpConnectionStatus,
}

/// What is known about each library server's sign-in, read once for a list.
struct Statuses {
    live: BTreeMap<String, McpConnectionStatus>,
    local: BTreeMap<String, McpConnectionStatus>,
}

impl Statuses {
    fn read() -> Result<Self, String> {
        Ok(Self { live: cached_connection_statuses(), local: list_mcp_server_local_status()? })
    }

    /// The last live check, or else what the files and the secret store say.
    /// Neither knows about a server with no token, so that one needs sign-in.
    fn of(&self, server: &str) -> McpConnectionStatus {
        self.live.get(server).or_else(|| self.local.get(server)).cloned().unwrap_or_else(|| {
            McpConnectionStatus::local(
                McpConnectionState::SignInNeeded,
                Some("This account is signed out.".to_string()),
            )
        })
    }

    fn view(&self, connection: IntegrationConnection) -> ConnectionView {
        ConnectionView {
            status: self.of(&connection.server),
            id: connection.id,
            label: connection.label,
            server: connection.server,
            adopted: connection.adopted,
        }
    }
}

/// `connection` as the interface shows it.
pub fn connection_view(connection: IntegrationConnection) -> Result<ConnectionView, String> {
    Ok(Statuses::read()?.view(connection))
}

/// `connection` as the interface shows it when `problem` kept its status from
/// being read.
pub fn unchecked_connection_view(
    connection: IntegrationConnection,
    problem: String,
) -> ConnectionView {
    ConnectionView {
        status: McpConnectionStatus::local(McpConnectionState::CheckFailed, Some(problem)),
        id: connection.id,
        label: connection.label,
        server: connection.server,
        adopted: connection.adopted,
    }
}

/// Every integration in use, sorted by name.
pub fn list_integrations() -> Result<Vec<IntegrationView>, String> {
    let definitions = active_definitions()?;
    if definitions.is_empty() {
        return Ok(Vec::new());
    }
    let statuses = Statuses::read()?;
    let projects = projects_with_integrations()?;
    let mut views = definitions
        .iter()
        .map(|definition| integration_view(definition, &statuses, &projects))
        .collect::<Result<Vec<_>, String>>()?;
    views.sort_by_key(|view| (view.name.to_lowercase(), view.id.clone()));
    Ok(views)
}

fn integration_view(
    definition: &IntegrationDefinition,
    statuses: &Statuses,
    projects: &[Project],
) -> Result<IntegrationView, String> {
    let signed_in = definition.sign_in_server().map(|server| server.name.as_str());
    Ok(IntegrationView {
        id: definition.id.clone(),
        name: definition.name.clone(),
        provider: definition.provider.clone(),
        description: definition.description.clone(),
        icon: definition.icon.clone(),
        docs_url: definition.docs_url.clone(),
        version: definition.version.clone(),
        category: definition.category.clone(),
        servers: definition
            .provides
            .mcp_servers
            .iter()
            .map(|server| ServerView {
                name: server.name.clone(),
                url: server.url().to_string(),
                needs_sign_in: Some(server.name.as_str()) == signed_in,
            })
            .collect(),
        skills: definition
            .provides
            .skills
            .iter()
            .map(|skill| SkillView {
                name: skill.name.clone(),
                description: skill_description(&definition.id, &skill.name),
            })
            .collect(),
        rules: definition.provides.rules.clone(),
        sign_in: definition.sign_in.iter().map(sign_in_view).collect(),
        connections: connections_of(&definition.id)?
            .into_iter()
            .map(|connection| statuses.view(connection))
            .collect(),
        // Unknown while an account record cannot be read, so none is offered.
        adoptable: adoptable_servers(definition)
            .unwrap_or_else(|e| {
                eprintln!("[automatic] {}", e);
                Vec::new()
            })
            .into_iter()
            .map(|server| AdoptableServer { server })
            .collect(),
        projects: project_uses(definition, projects),
        // The copy in use still works when the delivered one cannot be read.
        update: waiting_update(&definition.id).unwrap_or_else(|e| {
            eprintln!("[automatic] {}", e);
            None
        }),
    })
}

fn sign_in_view(sign_in: &SignIn) -> SignInView {
    SignInView { method: sign_in.method, scopes: sign_in.scopes.clone() }
}

fn skill_description(id: &str, skill: &str) -> String {
    active_skill_dir(id, skill)
        .ok()
        .and_then(|dir| fs::read_to_string(dir.join("SKILL.md")).ok())
        .and_then(|text| extract_frontmatter_description(&text))
        .unwrap_or_default()
}

/// Every readable project that attaches an integration. A project that cannot
/// be read is logged, so it hides no integration.
fn projects_with_integrations() -> Result<Vec<Project>, String> {
    let mut projects = Vec::new();
    for ident in list_project_idents()? {
        let project = read_project(&ident)
            .and_then(|raw| serde_json::from_str::<Project>(&raw).map_err(|e| e.to_string()));
        match project {
            Ok(project) if !project.integrations.is_empty() => projects.push(project),
            Ok(_) => {}
            Err(e) => eprintln!("[automatic] could not read project '{}': {}", ident, e),
        }
    }
    Ok(projects)
}

fn project_uses(definition: &IntegrationDefinition, projects: &[Project]) -> Vec<ProjectUse> {
    let mut uses: Vec<ProjectUse> = projects
        .iter()
        .filter(|project| {
            project.integrations.contains(&definition.id)
                && project.local_confirmed_integrations.contains(&definition.id)
        })
        .map(|project| ProjectUse {
            name: project.name.clone(),
            local_key: local_key_of(project),
            connection_id: project_account(project, definition)
                .ok()
                .flatten()
                .map(|connection| connection.id),
        })
        .collect();
    uses.sort_by_key(|project| project.name.to_lowercase());
    uses
}

/// The projects that use the account `connection`, by name. Read before a
/// disconnect, which clears their choice.
pub fn projects_using_connection(connection: &IntegrationConnection) -> Result<Vec<String>, String> {
    let id = &connection.integration;
    let mut names: Vec<String> = projects_with_integrations()?
        .into_iter()
        .filter(|project| project.integrations.contains(id))
        .filter(|project| project.local_integration_accounts.get(id) == Some(&connection.id))
        .map(|project| project.name)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    Ok(names)
}
