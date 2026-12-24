//! Integrations: one card for an outside service, holding its MCP servers,
//! its sign-in and the skills that go with it.
//!
//! - `definition` reads and checks an `integration.json`.
//! - `store` keeps two copies of each one. The library writes the available
//!   copy. Everything else uses the active copy, and an update that widens
//!   access waits for the user before it becomes active.
//!
//! A library release holds the definitions, so there may be none at all.

mod definition;
mod store;

pub use definition::{
    is_valid_integration_id, DefinedServer, DefinedSkill, IntegrationDefinition, Provides, SignIn,
    SignInMethod,
};
pub use store::{
    activate_available, active_definition, active_definitions, install_bundled_integrations,
    install_integrations, waiting_update, IntegrationUpdate,
};
