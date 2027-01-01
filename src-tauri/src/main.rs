// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use automatic_lib::cli::Launch;

fn main() {
    // First, before any thread or HTTPS client exists. See `automatic_lib::tls`.
    if let Err(e) = automatic_lib::tls::install_crypto_provider() {
        eprintln!("error: {}", e);
        std::process::exit(2);
    }

    let args: Vec<String> = std::env::args().collect();
    let launch = automatic_lib::cli::launch_for(&args);

    // Handled before anything else but the TLS provider: it renames
    // variables and execs a library MCP server for a Codex orchestrator run. It reads no secret
    // store, probes no login shell, starts no GUI and runs no engine verb.
    // See `automatic_lib::mcp_env_exec`.
    if launch == Launch::McpEnvExec {
        match automatic_lib::mcp_env_exec::run(&args[2..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("mcp-env-exec: {}", e);
                std::process::exit(2);
            }
        }
    }

    // Before anything that starts a thread or opens the secret store.
    automatic_lib::stub_environment::prepare(launch);

    // A mistyped AUTOMATIC_KEYCHAIN would otherwise read as "no secrets
    // stored" for the whole run.
    if let Err(e) = automatic_lib::core::check_secret_store_config() {
        eprintln!("error: {}", e);
        std::process::exit(2);
    }

    // Stdio-only subcommands never need the login-shell PATH probe: the
    // proxy relays JSON-RPC over reqwest and spawns nothing; `mcp-serve`
    // spawns its own children lazily and can invoke the probe on demand if
    // it ever needs to; `mcp-run` starts its server with the PATH the agent
    // gave it. Skipping it here also removes the shell probe from
    // the proxy's code path entirely — a second layer of defence against
    // the `SIGTTIN` failure `spawn_safe` is designed to prevent.
    // The plugin's SessionStart hook runs in the agent's environment, which
    // already holds the user's PATH, and it delays every session it runs
    // in, so it gets the same treatment.
    let is_stdio_subcommand =
        matches!(launch, Launch::McpServe | Launch::McpProxy | Launch::McpRun) || automatic_lib::cli::is_session_start_hook(&args);
    // An agent starts these, and nobody may be there to answer a keyring
    // unlock prompt. A prompt nobody answers would hold the agent up, so a
    // locked keyring is an error at once.
    if is_stdio_subcommand {
        automatic_lib::core::set_unlock_prompt(automatic_lib::core::UnlockPrompt::Never);
    }
    if !is_stdio_subcommand {
        // Must run before anything spawns a subprocess or resolves a binary
        // on $PATH — a Finder/Dock-launched GUI app otherwise inherits a
        // minimal PATH that hides nvm/Homebrew/volta-installed tools like
        // npm.
        automatic_lib::path_env::fix_path_env();
    }

    if launch == Launch::McpServe {
        // Run the same startup housekeeping the GUI runs on launch —
        // including the check that repairs a stale `automatic` binary path
        // in a project's .mcp.json and re-syncs it. `mcp-serve` is normally
        // launched directly by the calling agent (e.g. Claude Code) without
        // the GUI ever running, so without this the repair never happens:
        // after an app move or update, the agent's next restart of its MCP
        // servers finds a dead path for `automatic` and everything proxied
        // through it. Runs synchronously (there is no GUI event loop here to
        // block) so the repair completes before the server starts serving.
        // Skipped in a session of the app, which has done it: the agent's
        // first turn waits for this server.
        if !automatic_lib::bootstrap::app_did_housekeeping() {
            automatic_lib::bootstrap::run_startup_housekeeping();
        }

        // Run as MCP server on stdio
        let rt = tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");
        rt.block_on(async {
            if let Err(e) = automatic_lib::mcp::run_mcp_server().await {
                eprintln!("MCP server error: {}", e);
                std::process::exit(1);
            }
        });
    } else if launch == Launch::McpProxy {
        // Run as a transparent MCP proxy: stdio ↔ remote HTTP with keychain auth
        let Some(server_name) = args.get(2).cloned() else {
            attach_parent_console();
            eprintln!("error: mcp-proxy needs a server name\n\nUsage: automatic mcp-proxy <SERVER>");
            std::process::exit(2);
        };
        let rt = tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");
        rt.block_on(async {
            if let Err(e) = automatic_lib::proxy::run_proxy(&server_name).await {
                eprintln!("MCP proxy error: {}", e);
                std::process::exit(1);
            }
        });
    } else if launch == Launch::McpRun {
        // Become a local library server, with the env values the agent's
        // config file does not hold. Stdout belongs to the server.
        match automatic_lib::mcp_run::run(&args[2..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                // Only a person at a terminal leaves the name out. An agent's
                // pipes must not be swapped for a console.
                if args.len() < 3 {
                    attach_parent_console();
                }
                eprintln!("error: {}", e);
                std::process::exit(2);
            }
        }
    } else if launch == Launch::Cli {
        // CLI mode: dispatch to the structured command surface. On Windows
        // release builds the binary is linked as a windows subsystem (so the
        // GUI does not show a console); attach to the parent console first
        // so that stdout/stderr are visible to the invoking shell.
        attach_parent_console();
        let code = automatic_lib::cli::run(args);
        std::process::exit(code);
    } else {
        // A plain launch: the Tauri desktop app. The open-file limit goes up
        // first, so the app's reads and the agent CLIs it starts inherit it.
        automatic_lib::open_files::raise_open_file_limit();
        automatic_lib::run();
    }
}

#[cfg(windows)]
fn attach_parent_console() {
    // Best-effort: if no parent console exists (double-clicked GUI launch
    // that somehow ended up here) the call is a no-op.
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}
