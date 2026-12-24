//! `automatic mcp-env-exec`: start a library MCP server under Codex with
//! variables renamed.
//!
//! A Codex orchestrator run passes secrets to stdio MCP servers through its
//! own environment, and Codex's shell hides only names holding `KEY` or
//! `TOKEN`. A value whose real name holds neither, such as `DATABASE_URL`,
//! travels as `AUTOMATIC_MCP_TOKEN_<n>`, which the shell hides. Codex starts
//! the server as
//!
//! ```text
//! automatic mcp-env-exec --env DATABASE_URL=AUTOMATIC_MCP_TOKEN_3 -- <command> <args...>
//! ```
//!
//! and this verb gives the value its real name, drops every generated name,
//! and replaces itself with the real command.
//!
//! It is deliberately narrow: `main.rs` handles it before anything else, so
//! it never reads the secret store, probes the login shell, starts the GUI
//! or runs an engine verb.
//!
//! Running the configured command is the verb's purpose: it is the library
//! server's own `command`, which Codex would otherwise start directly. No
//! shell is involved. The command and its arguments go to `exec` as separate
//! strings, so shell metacharacters in them mean nothing. Before the exec
//! the verb still refuses input that no real server config produces:
//!
//! - an empty command, or one that starts with `-` and would read as an
//!   option;
//! - a command holding a control character, or an argument holding NUL;
//! - a bare command name not found as an executable file in an absolute
//!   folder on the child's `PATH`. Empty and relative `PATH` entries are
//!   skipped, so a bare name never resolves to a file in the working
//!   folder. A command holding `/` is used as written, as Codex would, and
//!   must be an executable file;
//! - a command that resolves to the running Automatic binary, through any
//!   symlink. The verb never starts itself again.
//!
//! The resolved absolute path is what gets exec'd. `argv[0]` stays as
//! configured, so tools that read it behave as before.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The prefix of every generated variable name.
pub const GENERATED_PREFIX: &str = "AUTOMATIC_MCP_TOKEN_";

/// What to run, read from the verb's arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Real name, generated name.
    pub renames: Vec<(String, String)>,
    pub command: String,
    pub args: Vec<String>,
}

fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
}

/// Read `--env NAME=GENERATED ... -- COMMAND ARGS...`, the arguments after
/// the verb. Refuses a name that is not plain, a generated name without the
/// prefix, a real name with it, a missing command, and a command or
/// argument that [`check_command`] and [`check_arg`] refuse.
pub fn parse(args: &[String]) -> Result<Plan, String> {
    let mut renames = Vec::new();
    let mut rest = args.iter();
    loop {
        match rest.next().map(String::as_str) {
            Some("--env") => {
                let pair = rest.next().ok_or("--env needs NAME=GENERATED")?;
                let (name, generated) = pair.split_once('=').ok_or_else(|| format!("'{}' is not NAME=GENERATED", pair))?;
                if !plain_name(name) || name.starts_with(GENERATED_PREFIX) {
                    return Err(format!("'{}' is not a variable name this verb sets", name));
                }
                if !plain_name(generated) || !generated.starts_with(GENERATED_PREFIX) {
                    return Err(format!("'{}' is not a generated variable name", generated));
                }
                renames.push((name.to_string(), generated.to_string()));
            }
            Some("--") => break,
            Some(other) => return Err(format!("Unexpected argument '{}'", other)),
            None => return Err("Missing `--` and the command to run".into()),
        }
    }
    let command = rest.next().ok_or("Missing the command to run")?.clone();
    check_command(&command)?;
    let args: Vec<String> = rest.cloned().collect();
    for arg in &args {
        check_arg(arg)?;
    }
    Ok(Plan { renames, command, args })
}

/// Refuses a command no server config produces: empty, option-like, or
/// holding a control character such as NUL or a newline.
pub(crate) fn check_command(command: &str) -> Result<(), String> {
    if command.is_empty() {
        return Err("The command to run is empty".into());
    }
    if command.starts_with('-') {
        return Err(format!("'{}' reads as an option, not a command", command));
    }
    if command.chars().any(char::is_control) {
        return Err(format!("The command {:?} holds a control character", command));
    }
    Ok(())
}

/// Refuses an argument holding NUL, which `exec` would cut short.
pub(crate) fn check_arg(arg: &str) -> Result<(), String> {
    if arg.contains('\0') {
        return Err(format!("The argument {:?} holds a NUL character", arg));
    }
    Ok(())
}

/// Whether `path` is a regular file the process may execute.
fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Whether `command` names a file by path, not a program to find on `PATH`.
pub(crate) fn is_path(command: &str) -> bool {
    command.contains('/') || (cfg!(windows) && command.contains('\\'))
}

/// The file names to try for `command`. Windows starts a program by a name
/// without its extension, and `npx` there is a `.cmd` file beside a shell
/// script called `npx`, so the plain name is not tried.
fn file_names(command: &str) -> Vec<String> {
    if cfg!(windows) {
        let path_ext = std::env::var("PATHEXT").ok();
        windows_file_names(command, path_ext.as_deref())
    } else {
        vec![command.to_string()]
    }
}

/// The Windows extensions a process can be started from. `PATHEXT` also lists
/// script types that only a shell can open.
const STARTABLE_EXTENSIONS: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];

/// `command` with each startable extension in `path_ext`, in its order, or
/// `command` alone when it has a startable extension already. An unset
/// `path_ext` means every startable extension.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_file_names(command: &str, path_ext: Option<&str>) -> Vec<String> {
    let lower = command.to_ascii_lowercase();
    if STARTABLE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return vec![command.to_string()];
    }
    let listed: Vec<String> = path_ext
        .unwrap_or_default()
        .split(';')
        .map(|ext| ext.trim().to_ascii_lowercase())
        .filter(|ext| STARTABLE_EXTENSIONS.contains(&ext.as_str()))
        .collect();
    let extensions = if listed.is_empty() { STARTABLE_EXTENSIONS.map(str::to_string).to_vec() } else { listed };
    extensions.iter().map(|ext| format!("{}{}", command, ext)).collect()
}

/// The file to exec for `command`. A bare name is looked up in the absolute
/// folders of `path_var`, the child's `PATH`; a name holding `/` is used as
/// written. Refuses a command that is not found or not executable, and one
/// that is `self_exe`, the running binary, through any symlink. Reads the
/// file system and changes nothing.
pub fn resolve_command(command: &str, path_var: Option<&OsStr>, self_exe: &Path) -> Result<PathBuf, String> {
    let names = file_names(command);
    let resolved = if is_path(command) {
        names
            .iter()
            .map(PathBuf::from)
            .find(|path| is_executable_file(path))
            .ok_or_else(|| format!("{} is not an executable file", command))?
    } else {
        let path_var = path_var.ok_or_else(|| format!("PATH is not set, so {} cannot be found", command))?;
        std::env::split_paths(path_var)
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|candidate| is_executable_file(candidate))
            .ok_or_else(|| format!("{} was not found on PATH", command))?
    };
    let canonical = std::fs::canonicalize(&resolved).map_err(|e| format!("Could not read {}: {}", resolved.display(), e))?;
    let own = std::fs::canonicalize(self_exe).unwrap_or_else(|_| self_exe.to_path_buf());
    if canonical == own {
        return Err(format!("{} is Automatic itself, which this verb never starts", command));
    }
    Ok(resolved)
}

/// The environment the real command gets, from `current`: every generated
/// name removed, and each renamed value under its real name. A generated
/// name that is not set is an error: the server would start without a
/// value it needs.
pub fn child_env(current: &[(OsString, OsString)], plan: &Plan) -> Result<Vec<(OsString, OsString)>, String> {
    let lookup = |name: &str| current.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let mut env: Vec<(OsString, OsString)> = current
        .iter()
        .filter(|(k, _)| !k.to_string_lossy().starts_with(GENERATED_PREFIX))
        .filter(|(k, _)| !plan.renames.iter().any(|(name, _)| k == name.as_str()))
        .cloned()
        .collect();
    for (name, generated) in &plan.renames {
        let value = lookup(generated).ok_or_else(|| format!("{} is not set", generated))?;
        env.push((name.into(), value));
    }
    Ok(env)
}

/// Run the verb with the arguments after it. On Unix the process becomes
/// the real command, so this returns only on failure. Elsewhere it is not
/// supported yet and returns an error.
pub fn run(args: &[String]) -> Result<i32, String> {
    let plan = parse(args)?;
    let current: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let env = child_env(&current, &plan)?;
    let self_exe = crate::core::running_binary_path()?;
    let path_var = env.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v.as_os_str());
    let program = resolve_command(&plan.command, path_var, &self_exe)?;
    let mut command = std::process::Command::new(&program);
    command.args(&plan.args).env_clear().envs(env);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.arg0(&plan.command);
        let error = command.exec();
        Err(format!("Could not start {}: {}", plan.command, error))
    }
    #[cfg(not(unix))]
    {
        // TODO(orchestrators): a Windows version needs a hidden console,
        // `.cmd` resolution and a job object so the child dies with it.
        // Agent sessions run on macOS and Linux only today, and the Codex
        // renderer never asks for this verb elsewhere.
        let _ = command;
        Err("mcp-env-exec is not supported on Windows yet".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn arguments_name_the_renames_and_the_command() {
        let plan = parse(&strings(&["--env", "DATABASE_URL=AUTOMATIC_MCP_TOKEN_3", "--", "npx", "-y", "pg-mcp"])).unwrap();
        assert_eq!(plan.renames, vec![("DATABASE_URL".to_string(), "AUTOMATIC_MCP_TOKEN_3".to_string())]);
        assert_eq!((plan.command.as_str(), plan.args.clone()), ("npx", strings(&["-y", "pg-mcp"])));
        for bad in [
            vec!["--env", "DATABASE_URL=OTHER", "--", "x"],
            vec!["--env", "AUTOMATIC_MCP_TOKEN_1=AUTOMATIC_MCP_TOKEN_2", "--", "x"],
            vec!["--env", "A B=AUTOMATIC_MCP_TOKEN_1", "--", "x"],
            vec!["--env", "A=AUTOMATIC_MCP_TOKEN_1"],
            vec!["--", ],
            vec!["mcp-serve"],
        ] {
            assert!(parse(&strings(&bad)).is_err(), "{:?}", bad);
        }
    }

    #[test]
    fn the_command_gets_real_names_and_no_generated_ones() {
        let current: Vec<(OsString, OsString)> = vec![
            ("PATH".into(), "/bin".into()),
            ("AUTOMATIC_MCP_TOKEN_0".into(), "run-token".into()),
            ("AUTOMATIC_MCP_TOKEN_3".into(), "postgres://u:p@h/db".into()),
            ("DATABASE_URL".into(), "stale".into()),
        ];
        let plan = parse(&strings(&["--env", "DATABASE_URL=AUTOMATIC_MCP_TOKEN_3", "--", "x"])).unwrap();
        let env = child_env(&current, &plan).unwrap();
        assert!(env.contains(&("DATABASE_URL".into(), "postgres://u:p@h/db".into())));
        assert!(env.contains(&("PATH".into(), "/bin".into())));
        assert!(!env.iter().any(|(k, _)| k.to_string_lossy().starts_with(GENERATED_PREFIX)), "the run's token never reaches the server");
        assert_eq!(env.iter().filter(|(k, _)| k == "DATABASE_URL").count(), 1);
        let missing = parse(&strings(&["--env", "X=AUTOMATIC_MCP_TOKEN_9", "--", "x"])).unwrap();
        assert!(child_env(&current, &missing).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_verb_runs_the_command_with_the_renamed_value() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let script = format!("printf %s \"$DATABASE_URL\" > {}", out.display());
        let plan = parse(&strings(&["--env", "DATABASE_URL=AUTOMATIC_MCP_TOKEN_3", "--", "/bin/sh", "-c", &script])).unwrap();
        let current: Vec<(OsString, OsString)> = vec![("AUTOMATIC_MCP_TOKEN_3".into(), "secret-url".into())];
        let env = child_env(&current, &plan).unwrap();
        // The real verb execs; the test spawns the same command to check it.
        let status = std::process::Command::new(&plan.command).args(&plan.args).env_clear().envs(env).status().unwrap();
        assert!(status.success());
        assert_eq!(std::fs::read_to_string(out).unwrap(), "secret-url");
    }

    #[test]
    fn parse_refuses_commands_and_arguments_no_config_produces() {
        for (bad, why) in [
            (vec!["--", ""], "an empty command"),
            (vec!["--", "-c"], "an option-like command"),
            (vec!["--", "--help"], "an option-like command"),
            (vec!["--", "np\0x"], "a NUL in the command"),
            (vec!["--", "npx\nrm"], "a newline in the command"),
            (vec!["--", "npx\u{1b}[2J"], "an escape in the command"),
            (vec!["--", "npx", "-y", "pg\0mcp"], "a NUL in an argument"),
        ] {
            assert!(parse(&strings(&bad)).is_err(), "{} was accepted: {:?}", why, bad);
        }
        // Shell metacharacters reach the command as plain text; no shell runs.
        let plan = parse(&strings(&["--", "npx", "a;b", "$(x)", "-y", ""])).unwrap();
        assert_eq!(plan.args, strings(&["a;b", "$(x)", "-y", ""]));
    }

    #[test]
    fn parse_refuses_env_names_that_are_not_plain() {
        for name in ["PATH;id", "FOO$BAR", "$(id)", "`id`", "FOO-BAR", "0FOO", "FOO\nBAR", "FOO\0BAR", "FOO\rBAR", ""] {
            let pair = format!("{}=AUTOMATIC_MCP_TOKEN_1", name);
            assert!(parse(&strings(&["--env", &pair, "--", "x"])).is_err(), "{:?} was accepted", name);
        }
        let plan = parse(&strings(&["--env", "_FOO1=AUTOMATIC_MCP_TOKEN_0", "--", "x"])).unwrap();
        assert_eq!(plan.renames[0].0, "_FOO1");
    }

    /// A command that reads like a shell line is one file name. It is
    /// refused because no such file exists, and no shell runs it.
    #[cfg(unix)]
    #[test]
    fn a_command_with_shell_metacharacters_is_one_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let self_exe = executable(dir.path(), "automatic");
        let marker = dir.path().join("pwned");
        let command = format!("/nonexistent; touch {}", marker.display());
        let plan = parse(&strings(&["--", &command])).unwrap();
        assert_eq!(plan.command, command);
        assert!(resolve_command(&plan.command, None, &self_exe).is_err());
        assert!(!marker.exists(), "a shell would have created {}", marker.display());
    }

    #[cfg(unix)]
    fn executable(dir: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_name_resolves_on_the_child_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let server = executable(&bin, "pg-mcp");
        let self_exe = executable(dir.path(), "automatic");
        let path_var = std::env::join_paths([Path::new("/nonexistent"), &bin]).unwrap();
        assert_eq!(resolve_command("pg-mcp", Some(&path_var), &self_exe).unwrap(), server);
    }

    #[test]
    fn a_windows_command_is_tried_with_each_startable_extension() {
        for (command, path_ext, expected) in [
            ("npx", Some(".COM;.EXE;.BAT;.CMD;.VBS;.JS"), &["npx.com", "npx.exe", "npx.bat", "npx.cmd"][..]),
            ("npx", Some(".CMD;.PS1"), &["npx.cmd"]),
            ("npx", None, &["npx.com", "npx.exe", "npx.bat", "npx.cmd"]),
            ("npx.CMD", None, &["npx.CMD"]),
            ("python3.12", Some(".EXE"), &["python3.12.exe"]),
        ] {
            assert_eq!(windows_file_names(command, path_ext), expected, "{command} {path_ext:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_name_missing_from_path_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let self_exe = executable(dir.path(), "automatic");
        let path_var = OsString::from(dir.path().join("empty"));
        assert!(resolve_command("pg-mcp", Some(&path_var), &self_exe).is_err());
        assert!(resolve_command("pg-mcp", None, &self_exe).is_err(), "no PATH at all");
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_name_never_resolves_in_the_working_folder() {
        // Empty and relative PATH entries mean the working folder to execvp.
        let dir = tempfile::tempdir().unwrap();
        let self_exe = executable(dir.path(), "automatic");
        let cwd = std::env::current_dir().unwrap();
        let rel = tempfile::tempdir_in(&cwd).unwrap();
        executable(rel.path(), "pg-mcp");
        let relative = rel.path().strip_prefix(&cwd).unwrap().to_path_buf();
        let path_var = std::env::join_paths([PathBuf::new(), relative]).unwrap();
        assert!(resolve_command("pg-mcp", Some(&path_var), &self_exe).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_an_executable_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let self_exe = executable(dir.path(), "automatic");
        let plain = dir.path().join("plain");
        std::fs::write(&plain, "x").unwrap();
        for bad in [plain.clone(), dir.path().join("missing"), dir.path().to_path_buf()] {
            assert!(resolve_command(bad.to_str().unwrap(), None, &self_exe).is_err(), "{}", bad.display());
        }
        let server = executable(dir.path(), "server");
        assert_eq!(resolve_command(server.to_str().unwrap(), None, &self_exe).unwrap(), server);
    }

    #[cfg(unix)]
    #[test]
    fn the_running_binary_is_refused_through_any_alias() {
        let dir = tempfile::tempdir().unwrap();
        let self_exe = executable(dir.path(), "automatic");
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::os::unix::fs::symlink(&self_exe, bin.join("auto")).unwrap();
        assert!(resolve_command(self_exe.to_str().unwrap(), None, &self_exe).is_err(), "by path");
        assert!(resolve_command("auto", Some(bin.as_os_str()), &self_exe).is_err(), "by a symlink on PATH");
        let real = crate::core::running_binary_path().unwrap();
        assert!(resolve_command(real.to_str().unwrap(), None, &real).is_err(), "the real running binary");
    }
}
