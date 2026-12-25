//! `automatic mcp-run <server>`: start a local MCP server from the library
//! with its env values added.
//!
//! Sync writes this command in place of a server whose `env` holds a literal
//! value, so no agent config file holds the value. The library config owns
//! the command, arguments, env and working folder. The verb takes the server
//! name and nothing else, so an edited repository file cannot pair a stored
//! key with another command. In order, it
//!
//! 1. checks that an agent in this folder may start the server, before any
//!    secret is read (`mcp_access`);
//! 2. reads the config and works out the command and environment;
//! 3. applies the command checks of [`crate::mcp_env_exec`];
//! 4. replaces itself with the server on Unix. On Windows it starts the
//!    server as a child and waits for it.
//!
//! `main.rs` treats it as a stdio subcommand: it never shows a keyring unlock
//! prompt and never probes the login shell. Stdout carries the server's
//! JSON-RPC, so everything the verb says goes to stderr. No message holds a
//! value.
//!
//! # References
//!
//! The agent used to expand `${NAME}` in these fields, and now only sees the
//! stub, so the verb expands them from its environment: the stub's `env` lists
//! the names, and the agent forwards them. An agent that passes its own
//! placeholder through (`KEY=${KEY}`) had no value for the name, so the name
//! counts as not set.
//!
//! A name the config's own `env` gives a stored value is different. In the command
//! and arguments the reference stays as written, because every account can read
//! a command line. The server has the value in its environment. In the working
//! folder the reference gets that value. An own value that is itself only a
//! reference holds nothing stored, so it is followed everywhere.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::core::mcp_literals::{self, fill_command_line, fill_references, scalar_text, value_for_reference, Filled};
use crate::core::mcp_value_fields::refuse_misplaced_values;
use crate::mcp_env_exec::{check_arg, check_command, resolve_command, GENERATED_PREFIX};

type EnvVars = Vec<(OsString, OsString)>;

/// A server ready to start.
#[derive(Debug, PartialEq, Eq)]
struct ServerProcess {
    /// The file to run.
    program: PathBuf,
    /// The command as configured, which the server sees as `argv[0]`.
    command: String,
    args: Vec<String>,
    env: EnvVars,
    /// The folder to start in, or `None` for the current one.
    cwd: Option<PathBuf>,
}

/// Run the verb with the arguments after it. On Unix the process becomes the
/// server, so this returns only on failure. On Windows it returns the
/// server's exit code.
pub fn run(args: &[String]) -> Result<i32, String> {
    let [server_name] = args else {
        return Err("mcp-run needs a server name\n\nUsage: automatic mcp-run <SERVER>".into());
    };
    let self_exe = crate::core::running_binary_path()?;
    let folder = crate::core::detect_reading_folder();
    let config = crate::mcp_access::read_permitted_config(server_name, folder.as_deref())?;
    let (process, notes) = prepare(&config, folder.as_deref(), std::env::vars_os().collect(), &self_exe)
        .map_err(|e| format!("MCP server '{}' could not start: {}", server_name, e))?;
    for note in notes {
        eprintln!("mcp-run: MCP server '{}': {}", server_name, note);
    }
    start(process).map_err(|e| format!("MCP server '{}' could not start: {}", server_name, e))
}

/// The process to start for `config`, and notes about names that are not
/// set. `folder` is where the agent started the verb and `current` the
/// environment it gave. Reads the project registry only when the config uses
/// `${workspaceFolder}`.
fn prepare(
    config: &Value,
    folder: Option<&Path>,
    current: EnvVars,
    self_exe: &Path,
) -> Result<(ServerProcess, Vec<String>), String> {
    if mcp_literals::is_remote_server(config) {
        return Err("it is a remote server, which `automatic mcp-proxy` connects to".into());
    }
    refuse_misplaced_values(config)?;
    let mut config = config.clone();
    let workspace = if crate::agent::server_uses_workspace_folder(&config) {
        Some(workspace_folder(folder)?)
    } else {
        None
    };
    crate::agent::expand_workspace_variables(&mut config, workspace.as_deref(), crate::agent::home_dir().as_deref());

    let mut notes = Vec::new();
    let given = without_unset_names(&config, current);
    let environment = |name: &str| lookup(&given, name);

    let command = config.get("command").and_then(Value::as_str).unwrap_or_default();
    let command = noted("the command", command, fill_command_line(&config, command, &environment), &mut notes);
    check_command(&command)?;
    let mut args = Vec::new();
    for (index, arg) in config.get("args").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let text = scalar_text(arg).ok_or_else(|| format!("argument {} is not text", index + 1))?;
        let arg = noted("an argument", &text, fill_command_line(&config, &text, &environment), &mut notes);
        if check_arg(&arg).is_err() {
            // The argument is not shown. It may hold a forwarded value.
            return Err(format!("argument {} holds a NUL character", index + 1));
        }
        args.push(arg);
    }
    let cwd = match config.get("cwd").and_then(Value::as_str).filter(|cwd| !cwd.is_empty()) {
        Some(cwd) => {
            let filled = fill_references(cwd, &|name| value_for_reference(&config, name, &environment));
            let filled = noted("the working folder", cwd, filled, &mut notes);
            // Shown as configured. Filled in, it can hold a stored value.
            Some(existing_folder(&filled, folder).ok_or_else(|| format!("its working folder {} does not exist", cwd))?)
        }
        None => None,
    };
    let env = server_env(&config, given, &mut notes)?;
    let path_var = env.iter().find(|(name, _)| same_name(name, "PATH")).map(|(_, value)| value.as_os_str());
    let located = locate(&command, cwd.as_deref().or(folder));
    let program = resolve_command(&located, path_var, self_exe)?;
    Ok((ServerProcess { program, command, args, env, cwd }, notes))
}

/// `current` without the names the agent had no value for, and without the
/// generated names of an orchestrator run, whose values are not this
/// server's.
fn without_unset_names(config: &Value, current: EnvVars) -> EnvVars {
    let forwarded = mcp_literals::forwarded_names_for_run(config);
    current
        .into_iter()
        .filter(|(name, value)| {
            let unset = forwarded.iter().any(|wanted| {
                same_name(name, wanted)
                    && value.to_str().is_some_and(|value| mcp_literals::is_unexpanded_placeholder(wanted, value))
            });
            !unset && !name.to_string_lossy().starts_with(GENERATED_PREFIX)
        })
        .collect()
}

/// `filled`, which came from `text`, as text. A name that is not set keeps its
/// reference as written, as agents left it, and is noted.
fn noted(what: &str, text: &str, filled: Filled, notes: &mut Vec<String>) -> String {
    let unset_note = |name: &str| format!("{} refers to ${{{}}}, which is not set", what, name);
    match filled {
        Filled::Complete(filled) => filled,
        Filled::Partial { text: filled, unset } => {
            notes.extend(unset.iter().map(|name| unset_note(name)));
            filled
        }
        Filled::Unset(name) => {
            notes.push(unset_note(&name));
            text.to_string()
        }
    }
}

/// The server's environment: what the agent gave, with the config's values
/// set over it. An empty value inherits, so it changes nothing. A value that
/// is one reference to a name that is not set leaves its own name unset too.
fn server_env(config: &Value, given: EnvVars, notes: &mut Vec<String>) -> Result<EnvVars, String> {
    let mut env = given.clone();
    for (name, value) in config.get("env").and_then(Value::as_object).into_iter().flatten() {
        if name.is_empty() || name.contains(['=', '\0']) {
            return Err(format!("{:?} is not a variable name", name));
        }
        if value.is_null() || value.as_str() == Some("") {
            continue;
        }
        let text = scalar_text(value).ok_or_else(|| format!("the value of {} is not text", name))?;
        let filled = match fill_references(&text, &|name| lookup(&given, name)) {
            Filled::Complete(filled) => Some(filled),
            Filled::Partial { text, unset } => {
                notes.extend(unset.iter().map(|missing| format!("{} refers to ${{{}}}, which is not set", name, missing)));
                Some(text)
            }
            Filled::Unset(missing) => {
                notes.push(format!("{} is not set, because ${{{}}} is not set", name, missing));
                None
            }
        };
        env.retain(|(existing, _)| !same_name(existing, name));
        if let Some(filled) = filled {
            if filled.contains('\0') {
                return Err(format!("the value of {} holds a NUL character", name));
            }
            env.push((name.into(), filled.into()));
        }
    }
    Ok(env)
}

fn lookup(env: &EnvVars, name: &str) -> Option<String> {
    env.iter().find(|(key, _)| same_name(key, name)).and_then(|(_, value)| value.to_str()).map(str::to_string)
}

/// Whether two names are the same variable. Windows ignores case.
fn same_name(left: &OsStr, right: &str) -> bool {
    if cfg!(windows) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

/// `path` as a folder, read against `base` when it is relative. `None` when
/// there is no such folder.
fn existing_folder(path: &str, base: Option<&Path>) -> Option<PathBuf> {
    let folder = against(path, base);
    folder.is_dir().then_some(folder)
}

fn against(path: &str, base: Option<&Path>) -> PathBuf {
    match base {
        Some(base) => base.join(path),
        None => PathBuf::from(path),
    }
}

/// `command`, with a relative path such as `./server` read against the folder
/// the server starts in. A bare name is left for the `PATH` lookup.
fn locate(command: &str, base: Option<&Path>) -> String {
    if !crate::mcp_env_exec::is_path(command) || Path::new(command).is_absolute() {
        return command.to_string();
    }
    against(command, base).to_string_lossy().into_owned()
}

// ── The workspace folder ─────────────────────────────────────────────────────

/// What `${workspaceFolder}` means for an agent running in `folder`: the
/// checkout around it. The home folder and the root are refused. An agent
/// that starts servers there does not say which project it is in, and a
/// server pointed at a whole home folder would be worse than one that does
/// not start.
fn workspace_folder(folder: Option<&Path>) -> Result<PathBuf, String> {
    let folder = folder.ok_or("it uses ${workspaceFolder}, and the agent's folder is not known")?;
    let summaries = crate::core::get_project_summaries()
        .map_err(|e| format!("it uses ${{workspaceFolder}}, and the project registry could not be read: {}", e))?;
    let registered = summaries.iter().filter(|summary| !summary.directory.is_empty()).map(|summary| {
        let directory = PathBuf::from(&summary.directory);
        std::fs::canonicalize(&directory).unwrap_or(directory)
    });
    let found = checkout_around(folder, registered);
    let home = crate::agent::home_dir().map(|home| std::fs::canonicalize(&home).unwrap_or(home));
    if found.parent().is_none() || home.as_deref() == Some(found.as_path()) {
        return Err(format!(
            "it uses ${{workspaceFolder}}, and the agent started it in {}, which is not a project folder",
            found.display()
        ));
    }
    Ok(found)
}

/// The deepest of the registered project folder around `folder` and the
/// repository or worktree around it, or `folder` itself when it is in
/// neither. The deepest wins so that a linked worktree inside a project
/// folder is its own checkout.
fn checkout_around(folder: &Path, registered: impl Iterator<Item = PathBuf>) -> PathBuf {
    let repository = folder.ancestors().find(|dir| dir.join(".git").exists()).map(Path::to_path_buf);
    registered
        .filter(|dir| folder.starts_with(dir))
        .chain(repository)
        .max_by_key(|dir| dir.components().count())
        .unwrap_or_else(|| folder.to_path_buf())
}

// ── Starting the server ──────────────────────────────────────────────────────

fn command_for(process: &ServerProcess) -> std::process::Command {
    let mut command = std::process::Command::new(&process.program);
    command.args(&process.args).env_clear().envs(process.env.iter().map(|(name, value)| (name, value)));
    if let Some(cwd) = &process.cwd {
        command.current_dir(cwd);
    }
    command
}

#[cfg(unix)]
fn start(process: ServerProcess) -> Result<i32, String> {
    use std::os::unix::process::CommandExt;
    let mut command = command_for(&process);
    command.arg0(&process.command);
    let error = command.exec();
    Err(format!("{}: {}", process.command, error))
}

/// Start the server with this process's stdin, stdout and stderr, and return
/// its exit code. Windows cannot replace a process, so this one waits.
///
/// The job object ends the server, and anything it started, when this process
/// ends for any reason. This process joins the job before it starts the
/// server, so there is no moment when the server is outside it.
#[cfg(windows)]
fn start(process: ServerProcess) -> Result<i32, String> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    end_children_with_this_process()?;
    // The app has no console, so a console server would open a window.
    let status = command_for(&process)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("{}: {}", process.command, e))?;
    status.code().ok_or_else(|| format!("{} ended without an exit code", process.command))
}

/// Put this process in a new job object that ends its members when the last
/// handle to it closes. The handle is kept open for the life of the process
/// on purpose: closing it would end this process as well.
#[cfg(windows)]
fn end_children_with_this_process() -> Result<(), String> {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let failed = |what: &str| format!("could not {}: {}", what, std::io::Error::last_os_error());
    // SAFETY: the calls get a job handle this function created, a zeroed
    // struct of the size they are told, and the current process's pseudo
    // handle, which is always valid.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(failed("create a job object"));
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if set == 0 {
            return Err(failed("set up a job object"));
        }
        if AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
            return Err(failed("join a job object"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vars(pairs: &[(&str, &str)]) -> EnvVars {
        pairs.iter().map(|(name, value)| (name.into(), value.into())).collect()
    }

    fn value_of(env: &EnvVars, name: &str) -> Option<String> {
        lookup(env, name)
    }

    #[cfg(unix)]
    fn prepared(config: Value, current: &[(&str, &str)]) -> (ServerProcess, Vec<String>) {
        prepare(&config, Some(Path::new("/")), vars(current), Path::new("/nonexistent/automatic")).expect("prepares")
    }

    #[cfg(unix)]
    #[test]
    fn the_server_gets_literal_inherited_and_mixed_values() {
        let (process, notes) = prepared(
            json!({
                "command": "/bin/sh", "args": ["-c", "true", "${HOST}", 3],
                "env": {"KEY": "literal", "SHELL_KEY": "", "URL": "pg://u:pw@${HOST}/db", "ALIAS": "${HOST}", "PORT": 80}
            }),
            &[("HOST", "db.example"), ("SHELL_KEY", "from-shell"), ("KEY", "stale"), ("PATH", "/bin")],
        );
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(process.program, Path::new("/bin/sh"));
        assert_eq!(process.args, ["-c", "true", "db.example", "3"]);
        for (name, value) in [
            ("KEY", "literal"),
            ("SHELL_KEY", "from-shell"),
            ("URL", "pg://u:pw@db.example/db"),
            ("ALIAS", "db.example"),
            ("PORT", "80"),
        ] {
            assert_eq!(value_of(&process.env, name).as_deref(), Some(value), "{name}");
            assert_eq!(process.env.iter().filter(|(key, _)| key == name).count(), 1, "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_stored_value_reaches_the_servers_environment_and_never_its_command_line() {
        let config = json!({
            "command": "${TOOLS}/sh", "cwd": "${WHERE}",
            "args": ["--header", "Authorization:${AUTH_HEADER}", "${PORT:-3000}", "${LEVEL:-info}", "${VIA}/${TOOLS}"],
            "env": {"AUTH_HEADER": "SENTINEL", "PORT": 8080, "WHERE": "/", "VIA": "${SHELL_ONLY}"}
        });
        let forwarded: &[&[(&str, &str)]] = &[
            &[("TOOLS", "/bin"), ("SHELL_ONLY", "from-shell")],
            &[("TOOLS", "/bin"), ("SHELL_ONLY", "from-shell"), ("AUTH_HEADER", ""), ("PORT", ""), ("LEVEL", "")],
            &[("TOOLS", "/bin"), ("SHELL_ONLY", "from-shell"), ("AUTH_HEADER", "other"), ("PORT", "1"), ("WHERE", "/other")],
        ];
        for current in forwarded {
            let (process, notes) = prepared(config.clone(), current);
            assert_eq!(
                process.args,
                ["--header", "Authorization:${AUTH_HEADER}", "${PORT:-3000}", "info", "from-shell//bin"],
                "{current:?}"
            );
            for (name, value) in [("AUTH_HEADER", "SENTINEL"), ("PORT", "8080"), ("VIA", "from-shell")] {
                assert_eq!(lookup(&process.env, name).as_deref(), Some(value), "{current:?}");
            }
            assert_eq!(process.program, Path::new("/bin/sh"));
            assert_eq!(process.cwd.as_deref(), Some(Path::new("/")));
            assert!(notes.is_empty(), "{notes:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_own_value_that_is_only_a_reference_is_followed() {
        let config = |tools: &str| {
            json!({"command": "${TOOLS}/sh", "args": ["${TOOLS}", "${TOOLS:-/default}", "${KEY}"], "env": {"TOOLS": tools, "KEY": "SENTINEL"}})
        };
        for own in ["${TOOLS}", "${ELSEWHERE}"] {
            let (process, notes) = prepared(config(own), &[("TOOLS", "/bin"), ("ELSEWHERE", "/bin")]);
            assert_eq!(process.program, Path::new("/bin/sh"), "{own}");
            assert_eq!(process.args, ["/bin", "/bin", "${KEY}"], "{own}");
            assert!(notes.is_empty(), "{notes:?}");
        }
        let error = prepare(&config("/bin"), None, vec![], Path::new("/nonexistent/automatic")).expect_err("a stored value stays off the command line");
        assert!(!error.contains("/bin"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_name_the_agent_had_no_value_for_is_not_set() {
        let (process, notes) = prepared(
            json!({
                "command": "/bin/sh",
                "env": {"A": "", "B": "", "C": "", "ALIAS": "${GONE}", "URL": "pg://${GONE}/db", "KEY": "literal-value"}
            }),
            &[("A", "${A}"), ("B", "${env:B}"), ("C", "${OTHER}"), ("GONE", "{env:GONE}"), ("ALIAS", "stale")],
        );
        for name in ["A", "B", "GONE", "ALIAS"] {
            assert_eq!(value_of(&process.env, name), None, "{name}");
        }
        assert_eq!(value_of(&process.env, "C").as_deref(), Some("${OTHER}"), "a value of its own, not a placeholder");
        assert_eq!(value_of(&process.env, "URL").as_deref(), Some("pg://${GONE}/db"));
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes.iter().all(|note| note.contains("GONE") && !note.contains("literal-value")), "{notes:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_run_token_never_reaches_the_server() {
        let (process, _) = prepared(json!({"command": "/bin/sh"}), &[("AUTOMATIC_MCP_TOKEN_0", "run-token")]);
        assert_eq!(value_of(&process.env, "AUTOMATIC_MCP_TOKEN_0"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_relative_command_and_folder_are_read_from_the_agents_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let tools = dir.path().join("tools");
        std::fs::create_dir(&tools).unwrap();
        std::fs::write(tools.join("server"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(tools.join("server"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let start = |config: Value| prepare(&config, Some(dir.path()), Vec::new(), Path::new("/nonexistent/automatic"));

        let (process, _) = start(json!({"command": "./server", "cwd": "tools"})).expect("relative to cwd");
        assert_eq!(std::fs::canonicalize(&process.program).unwrap(), std::fs::canonicalize(tools.join("server")).unwrap());
        assert_eq!(process.command, "./server");
        start(json!({"command": "tools/server"})).expect("relative to the agent's folder");
        let error = start(json!({"command": "tools/server", "cwd": "gone"})).unwrap_err();
        assert!(error.contains("does not exist"), "{error}");
        let error = start(json!({"command": "tools/server", "cwd": "${KEY}/gone", "env": {"KEY": "sentinel"}})).unwrap_err();
        assert!(error.contains("${KEY}/gone") && !error.contains("sentinel"), "{error}");
    }

    #[test]
    fn commands_the_checks_refuse_do_not_start() {
        for config in [
            json!({"env": {"KEY": "sentinel"}}),
            json!({"command": "-c", "env": {"KEY": "sentinel"}}),
            json!({"command": "no-such-command-here", "env": {"KEY": "sentinel", "PATH": "/nonexistent"}}),
            json!({"command": "/bin/sh", "args": ["a\u{0}sentinel"]}),
            json!({"command": "/bin/sh", "env": {"KEY": "sentinel\u{0}"}}),
            json!({"command": "/bin/sh", "env": {"BAD=NAME": "sentinel"}}),
            json!({"command": "/bin/sh", "env": {"KEY": {"nested": "sentinel"}}}),
            json!({"command": "/bin/sh", "environment": ["KEY=sentinel"]}),
            json!({"type": "http", "url": "https://e.com", "headers": {"X": "sentinel"}}),
        ] {
            let error = prepare(&config, Some(Path::new("/")), Vec::new(), Path::new("/nonexistent/automatic"))
                .expect_err(&config.to_string());
            assert!(!error.contains("sentinel"), "{error}");
        }
    }

    #[test]
    fn the_verb_takes_one_name_and_nothing_else() {
        for args in [&[][..], &["db", "other"], &["db", "--", "sh"]] {
            let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
            assert!(run(&args).unwrap_err().contains("needs a server name"), "{args:?}");
        }
    }

    #[test]
    fn the_checkout_is_the_deepest_project_or_repository_around_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        let worktree = project.join(".automatic/worktrees/one");
        let package = worktree.join("packages/a");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::create_dir(project.join(".git")).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: elsewhere").unwrap();
        let around = |folder: &Path, registered: &[&Path]| {
            checkout_around(folder, registered.iter().map(|dir| dir.to_path_buf()))
        };
        assert_eq!(around(&project.join("src"), &[&project]), project);
        assert_eq!(around(&project.join("src"), &[]), project, "an unregistered repository");
        assert_eq!(around(&package, &[&project]), worktree, "a linked worktree wins over the project around it");
        assert_eq!(around(&package, &[&project, &package]), package, "a registered package wins over its repository");
        assert_eq!(around(dir.path(), &[&project]), dir.path(), "neither");
    }

    #[cfg(unix)]
    #[test]
    fn the_workspace_folder_comes_from_the_agents_folder() {
        let home = tempfile::tempdir().unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let project = home.path().join("project");
            std::fs::create_dir_all(project.join(".git")).unwrap();
            let project = std::fs::canonicalize(project).unwrap();
            let config = json!({
                "command": "/bin/sh", "args": ["${workspaceFolder}/x", "${userHome}/y"],
                "env": {"ROOT": "${workspaceFolder}", "KEY": "sentinel"}, "cwd": "${workspaceFolder}"
            });
            let start = |folder: Option<&Path>| prepare(&config, folder, Vec::new(), Path::new("/nonexistent/automatic"));

            let (process, _) = start(Some(&project)).expect("in a repository");
            let home_dir = crate::agent::home_dir().unwrap();
            assert_eq!(process.args, [format!("{}/x", project.display()), format!("{}/y", home_dir.display())]);
            assert_eq!(value_of(&process.env, "ROOT").as_deref(), project.to_str());
            assert_eq!(process.cwd.as_deref(), Some(project.as_path()));

            let canonical_home = std::fs::canonicalize(home.path()).unwrap();
            for folder in [None, Some(Path::new("/")), Some(canonical_home.as_path())] {
                let error = start(folder).unwrap_err();
                assert!(error.contains("${workspaceFolder}") && !error.contains("sentinel"), "{error}");
            }
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_started_process_gets_the_decrypted_value() {
        let home = tempfile::tempdir().unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let out = home.path().join("out");
            let config = json!({
                "command": "/bin/sh", "args": ["-c", format!("printf %s \"$KEY\" > '{}'", out.display())],
                "env": {"KEY": "sentinel-value"}
            });
            crate::core::save_mcp_server_config("db", &config.to_string()).expect("save");
            let stored = crate::mcp_access::read_permitted_config("db", None).expect("read");
            let (process, _) =
                prepare(&stored, Some(home.path()), Vec::new(), Path::new("/nonexistent/automatic")).expect("prepare");
            // The verb execs. The test spawns the same command to check it.
            assert!(command_for(&process).status().expect("starts").success());
            assert_eq!(std::fs::read_to_string(out).unwrap(), "sentinel-value");
        });
    }
}
