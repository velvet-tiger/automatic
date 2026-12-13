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
//! or runs an engine verb. It runs no `automatic` command, so it cannot
//! start itself again.

use std::ffi::OsString;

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
/// prefix, a real name with it, and a missing command.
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
    Ok(Plan { renames, command, args: rest.cloned().collect() })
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
    let mut command = std::process::Command::new(&plan.command);
    command.args(&plan.args).env_clear().envs(env);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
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
}
