//! The terminal panel: real shells in pseudo-terminals, shown in the app.
//!
//! - [`shell`] picks the shell and checks the starting folder. It does no I/O
//!   beyond reading the environment and the folder's metadata.
//! - [`utf8`] turns the PTY's byte stream into text without splitting a
//!   multibyte character across two output events.
//! - [`registry`] owns the open terminals: it spawns each shell, reads its
//!   output on a thread of its own, writes input, resizes and kills it.
//!
//! GUI only. The CLI has no terminal panel, so nothing here is ported to
//! automatic-cli.

pub mod registry;
pub mod shell;
pub mod utf8;

#[cfg(test)]
mod tests;

pub use registry::{TerminalEvents, TerminalExit, TerminalRegistry};
