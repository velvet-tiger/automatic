//! Command-line interface for Automatic.
//!
//! This module exposes a small read-mostly CLI over the same `core::*`
//! business logic the GUI and MCP server use. [`launch_for`] decides what a
//! command line starts. Everything it does not recognise as an app launch or
//! an MCP subcommand comes here, so a mistyped command prints an error and
//! never opens a copy of the app.
//!
//! Dispatch lives here (not in `main.rs`) so that argument parsing, output
//! formatting, and exit-code mapping are all in one place.

use clap::{Parser, Subcommand};

pub mod output;

use output::OutputOptions;

/// Top-level `automatic` CLI. `clap` produces `--help` automatically.
#[derive(Debug, Parser)]
#[command(
    name = "automatic",
    bin_name = "automatic",
    about = "Manage Automatic from the terminal",
    disable_help_subcommand = true,
    version
)]
pub struct Cli {
    /// Emit machine-readable JSON. Matches the shapes returned by the MCP
    /// server so the same scripts work against either surface.
    #[arg(long, global = true)]
    pub json: bool,

    /// Suppress non-essential human output. Has no effect when `--json` is
    /// set.
    #[arg(long, global = true)]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Inspect and sync projects managed by Automatic.
    Projects {
        #[command(subcommand)]
        action: ProjectsAction,
    },
    /// List and read skills from the library and external sources.
    Skills {
        #[command(subcommand)]
        action: SkillsAction,
    },
    /// Inspect registered MCP servers.
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
    /// Read and write project-scoped memory entries.
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    /// Inspect rules.
    Rules {
        #[command(subcommand)]
        action: RulesAction,
    },
    /// Apply a project template to a directory without creating a project.
    ///
    /// Writes the same agent config files (CLAUDE.md, AGENTS.md, .mcp.json,
    /// `.agents/skills/*`, etc.) `automatic projects sync` would write, but
    /// never persists a project record or mutates any global registry.
    Init {
        /// Template name from `~/.automatic/library/templates/`.
        template: String,
        /// Target directory. Defaults to the current working directory.
        #[arg(long)]
        directory: Option<String>,
        /// Synthetic project name used internally for sync. Defaults to the
        /// directory basename, sanitised to a valid name.
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProjectsAction {
    /// List every project name known to Automatic.
    List,
    /// Print the full project config (registry + on-disk merged form).
    Show { name: String },
    /// Sync the named project to its configured directory.
    Sync { name: String },
    /// Copy the parent project's config into a linked git worktree. Tracked
    /// files in the worktree are left as the branch has them.
    SyncWorktree {
        /// The worktree folder. Defaults to the current directory.
        dir: Option<std::path::PathBuf>,
    },
    /// Run by the SessionStart hook of Automatic's Claude Code plugin. Reads
    /// the hook input on stdin, syncs the session folder when it is a linked
    /// worktree no sync has reached, and prints the hook output. Prints
    /// nothing elsewhere, and always exits 0. Not for people to run.
    #[command(hide = true)]
    SessionStartHook,
}

#[derive(Debug, Subcommand)]
pub enum SkillsAction {
    /// List skills discovered across every skill source.
    List,
    /// Print the raw SKILL.md content for a skill.
    Show { name: String },
    /// Filter skill names by a case-insensitive substring.
    Search { query: String },
}

#[derive(Debug, Subcommand)]
pub enum McpAction {
    /// List MCP server config names registered with Automatic.
    List,
}

#[derive(Debug, Subcommand)]
pub enum MemoryAction {
    /// List memory keys for a project, optionally filtered by a glob pattern.
    List {
        /// Project name whose memories to list.
        project: String,
        /// Optional glob pattern (e.g. `conventions/*`).
        pattern: Option<String>,
    },
    /// Print the value for a single memory key.
    Get { project: String, key: String },
    /// Write or overwrite a memory entry. The source defaults to `cli`.
    Set {
        project: String,
        key: String,
        value: String,
        /// Origin tag stored alongside the entry.
        #[arg(long, default_value = "cli")]
        source: String,
    },
    /// Substring search across memory keys and values.
    Search { project: String, query: String },
}

#[derive(Debug, Subcommand)]
pub enum RulesAction {
    /// List rule machine names in the library.
    List,
    /// Print the body of a rule by machine name.
    Show { machine_name: String },
}

/// Parse argv and dispatch to the matching command group.
///
/// Returns the process exit code. Errors are printed to stderr; usage
/// errors are handled by clap directly via `parse_from`.
pub fn run(argv: Vec<String>) -> i32 {
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(err) => {
            // clap emits its own formatted error / help text and assigns
            // an exit code (2 for usage errors, 0 for --help/--version).
            err.exit();
        }
    };

    let opts = OutputOptions {
        json: cli.json,
        quiet: cli.quiet,
    };

    let result = match cli.command {
        Command::Projects { action } => projects::dispatch(action, opts),
        Command::Skills { action } => skills::dispatch(action, opts),
        Command::Mcp { action } => mcp::dispatch(action, opts),
        Command::Memory { action } => memory::dispatch(action, opts),
        Command::Rules { action } => rules::dispatch(action, opts),
        Command::Init {
            template,
            directory,
            name,
        } => init::run(&template, directory.as_deref(), name.as_deref(), opts),
    };

    match result {
        Ok(()) => 0,
        Err(CliError::NotFound(msg)) => {
            eprintln!("not found: {}", msg);
            1
        }
        Err(CliError::Usage(msg)) => {
            eprintln!("usage error: {}", msg);
            2
        }
        Err(CliError::Io(msg)) => {
            eprintln!("error: {}", msg);
            3
        }
    }
}

/// What a command line starts. See [`launch_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// The desktop app.
    Gui,
    /// `mcp-serve`: the MCP server on stdio.
    McpServe,
    /// `mcp-proxy <server>`: the stdio to HTTP proxy. The server name can be
    /// missing, which is a usage error.
    McpProxy,
    /// `mcp-run <server>`: a local library server with its env values. See
    /// [`crate::mcp_run`].
    McpRun,
    /// `mcp-env-exec`. See [`crate::mcp_env_exec`].
    McpEnvExec,
    /// The CLI, which also reports every command line it cannot parse.
    Cli,
}

/// What `args` (the full argv) start. Pure.
///
/// The app opens only for a bare launch, one `automatic:` link, and the
/// arguments macOS adds itself. An updater restart passes on the arguments
/// the app was started with, so it is one of these too. An agent that
/// guesses at flags must get an error, because each extra copy of the app
/// would resume the user's live sessions.
pub fn launch_for(args: &[String]) -> Launch {
    match args.get(1).map(String::as_str) {
        Some("mcp-serve") => return Launch::McpServe,
        Some("mcp-proxy") => return Launch::McpProxy,
        Some("mcp-run") => return Launch::McpRun,
        Some("mcp-env-exec") => return Launch::McpEnvExec,
        _ => {}
    }
    match without_macos_arguments(args.get(1..).unwrap_or_default()).as_slice() {
        [] => Launch::Gui,
        [link] if is_app_link(link) => Launch::Gui,
        _ => Launch::Cli,
    }
}

/// Whether `arg` is an `automatic:` link, which Windows and Linux pass as
/// the only argument when the user opens one.
pub fn is_app_link(arg: &str) -> bool {
    arg.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("automatic"))
}

/// `args` without what macOS adds to an app launch: a `-psn_...` process
/// serial number, and `-NS...` or `-Apple...` defaults, each followed by its
/// value.
fn without_macos_arguments(args: &[String]) -> Vec<&str> {
    let mut rest = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg.starts_with("-psn_") {
            continue;
        }
        if arg.starts_with("-NS") || arg.starts_with("-Apple") {
            args.next();
            continue;
        }
        rest.push(arg.as_str());
    }
    rest
}

/// True when `args` (the full argv) run the plugin's SessionStart hook
/// action, wherever the global flags are. An agent starts it at the start of
/// every session, with nobody there to answer a keyring prompt and with the
/// user's PATH already set, so `main.rs` skips the login-shell PATH probe and
/// keyring prompts for it.
pub fn is_session_start_hook(args: &[String]) -> bool {
    matches!(
        Cli::try_parse_from(args),
        Ok(Cli { command: Command::Projects { action: ProjectsAction::SessionStartHook }, .. })
    )
}

/// Error categories that map onto distinct process exit codes. Command
/// handlers map raw `core::*` `String` errors into one of these variants so
/// that exit codes are consistent across the CLI surface.
#[derive(Debug)]
pub enum CliError {
    NotFound(String),
    Usage(String),
    Io(String),
}

impl From<String> for CliError {
    fn from(value: String) -> Self {
        // Heuristic: many `core::*` errors include "not found" — surface
        // those as exit code 1 so scripts can distinguish missing entries
        // from genuine failures. Everything else falls back to `Io`.
        let lower = value.to_ascii_lowercase();
        if lower.contains("not found") {
            CliError::NotFound(value)
        } else {
            CliError::Io(value)
        }
    }
}

mod init;
mod mcp;
mod memory;
mod projects;
mod rules;
mod session_start_hook;
mod skills;

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(list: &[&str]) -> Vec<String> {
        std::iter::once("automatic").chain(list.iter().copied()).map(str::to_string).collect()
    }

    #[test]
    fn only_app_launches_open_the_app() {
        for args in [
            &[][..],
            &["automatic://install?repo=owner/name"],
            &["AUTOMATIC://install?repo=owner/name"],
            &["-psn_0_123456"],
            &["-NSDocumentRevisionsDebugMode", "YES"],
            &["-AppleLanguages", "(en)", "-ApplePersistenceIgnoreState", "YES"],
            &["-psn_0_123456", "automatic://install?repo=owner/name"],
        ] {
            assert_eq!(launch_for(&argv(args)), Launch::Gui, "{:?}", args);
        }
        assert_eq!(launch_for(&[]), Launch::Gui, "no argv at all");
    }

    #[test]
    fn every_other_command_line_goes_to_the_cli() {
        for args in [
            &["--json", "memory", "--help"][..],
            &["--quiet", "projects", "list"],
            &["--json", "--quiet", "skills", "list"],
            &["projects", "list"],
            &["init", "software-defaults"],
            &["help"],
            &["--help"],
            &["-h"],
            &["--version"],
            &["-V"],
            &["doesnotexist"],
            &["gui"],
            &["--doesnotexist"],
            &["-x"],
            &["--json"],
            &[""],
            &["https://example.com"],
            &["/some/file"],
            &["automatic://install?repo=a/b", "extra"],
            &["--json", "automatic://install?repo=a/b"],
            &["-NSDocumentRevisionsDebugMode", "YES", "projects", "list"],
            &["--json", "mcp-serve"],
            &["--json", "mcp-proxy", "linear"],
            &["--json", "mcp-run", "db"],
        ] {
            assert_eq!(launch_for(&argv(args)), Launch::Cli, "{:?}", args);
        }
    }

    #[test]
    fn mcp_subcommands_never_open_the_app() {
        assert_eq!(launch_for(&argv(&["mcp-serve"])), Launch::McpServe);
        assert_eq!(launch_for(&argv(&["mcp-proxy", "linear"])), Launch::McpProxy);
        assert_eq!(launch_for(&argv(&["mcp-proxy"])), Launch::McpProxy, "without a server name too");
        assert_eq!(launch_for(&argv(&["mcp-run", "db"])), Launch::McpRun);
        assert_eq!(launch_for(&argv(&["mcp-run"])), Launch::McpRun, "without a server name too");
        assert_eq!(launch_for(&argv(&["mcp-env-exec", "--", "x"])), Launch::McpEnvExec);
    }

    #[test]
    fn a_command_line_the_cli_cannot_parse_is_a_usage_error() {
        for args in [&["doesnotexist"][..], &["--doesnotexist"], &["--json"], &[""]] {
            assert_eq!(Cli::try_parse_from(argv(args)).unwrap_err().exit_code(), 2, "{:?}", args);
        }
        assert_eq!(Cli::try_parse_from(argv(&["--json", "memory", "--help"])).unwrap_err().exit_code(), 0);
    }

    #[test]
    fn parses_projects_list_with_global_json_flag() {
        let cli = Cli::try_parse_from(["automatic", "--json", "projects", "list"]).unwrap();
        assert!(cli.json);
        assert!(!cli.quiet);
        assert!(matches!(
            cli.command,
            Command::Projects {
                action: ProjectsAction::List
            }
        ));
    }

    #[test]
    fn parses_the_session_start_hook_action() {
        let cli = Cli::try_parse_from(["automatic", "projects", "session-start-hook"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Projects {
                action: ProjectsAction::SessionStartHook
            }
        ));
        for args in [
            &["projects", "session-start-hook"][..],
            &["--json", "projects", "session-start-hook"],
            &["projects", "--quiet", "session-start-hook"],
        ] {
            assert!(is_session_start_hook(&argv(args)), "{:?}", args);
        }
        for args in [&["projects", "sync-worktree"][..], &["session-start-hook"], &["--json"], &[]] {
            assert!(!is_session_start_hook(&argv(args)), "{:?}", args);
        }
    }

    #[test]
    fn parses_projects_show_with_name() {
        let cli = Cli::try_parse_from(["automatic", "projects", "show", "demo"]).unwrap();
        match cli.command {
            Command::Projects {
                action: ProjectsAction::Show { name },
            } => assert_eq!(name, "demo"),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_memory_set_with_default_source() {
        let cli = Cli::try_parse_from(["automatic", "memory", "set", "proj", "k", "v"]).unwrap();
        match cli.command {
            Command::Memory {
                action:
                    MemoryAction::Set {
                        project,
                        key,
                        value,
                        source,
                    },
            } => {
                assert_eq!(project, "proj");
                assert_eq!(key, "k");
                assert_eq!(value, "v");
                assert_eq!(source, "cli");
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_init_with_directory_and_name() {
        let cli = Cli::try_parse_from([
            "automatic",
            "init",
            "software-defaults",
            "--directory",
            "/tmp/foo",
            "--name",
            "demo",
        ])
        .unwrap();
        match cli.command {
            Command::Init {
                template,
                directory,
                name,
            } => {
                assert_eq!(template, "software-defaults");
                assert_eq!(directory.as_deref(), Some("/tmp/foo"));
                assert_eq!(name.as_deref(), Some("demo"));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_init_with_template_only() {
        let cli = Cli::try_parse_from(["automatic", "init", "software-defaults"]).unwrap();
        match cli.command {
            Command::Init {
                template,
                directory,
                name,
            } => {
                assert_eq!(template, "software-defaults");
                assert!(directory.is_none(), "directory should default at runtime");
                assert!(name.is_none(), "name should default at runtime");
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn rejects_unknown_subcommand() {
        let err = Cli::try_parse_from(["automatic", "doesnotexist"]).unwrap_err();
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::InvalidSubcommand,
            "expected a usage error for unknown verbs"
        );
    }

    /// `CliError::from(String)` heuristically routes "not found" errors to
    /// exit code 1. Other errors fall through to `Io` (exit 3). This is
    /// what scripts rely on to distinguish missing entries.
    #[test]
    fn error_routing_recognises_not_found() {
        let err: CliError = "Project 'x' not found".to_string().into();
        assert!(matches!(err, CliError::NotFound(_)));

        let err: CliError = "Permission denied writing config".to_string().into();
        assert!(matches!(err, CliError::Io(_)));
    }
}
