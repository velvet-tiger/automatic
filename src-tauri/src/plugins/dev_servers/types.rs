use serde::{Deserialize, Serialize};

use super::arguments::split_arguments;

/// How a dev server is launched: a named script, target or task through a
/// package manager or task runner, an argument line for `cargo`, `uv` or
/// `poetry`, or a free-form command line run through the shell. The field
/// name is kept as `package_manager` on the config so existing files load
/// unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Deno,
    Make,
    Just,
    /// go-task, which reads a `Taskfile.yml`.
    Task,
    Composer,
    Cargo,
    Uv,
    Poetry,
    /// `ServerConfig::script` holds a whole command line, run through the
    /// user's `$SHELL -c` (see `path_env::user_shell`), or `cmd /S /C` on
    /// Windows. The line is run as written, so it must only ever come from
    /// the user typing it in the app. Never fill it from repository,
    /// synced or other remote data.
    Command,
}

/// What `ServerConfig::script` holds for a runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptForm {
    /// One script, target or task name, passed as a single argument.
    Name,
    /// A line of arguments, split by `split_arguments`.
    Arguments,
}

/// How a runner's program is called. Keep `shown` in step with `RUNNERS` in
/// `src/plugins/dev-servers/types.ts`.
#[derive(Debug, Clone, Copy)]
pub struct Runner {
    /// The executable to resolve on `$PATH`.
    pub binary: &'static str,
    /// Arguments placed before the ones from the config's script.
    leading: &'static [&'static str],
    /// How the user would type the program and its leading arguments.
    shown: &'static str,
    script: ScriptForm,
}

impl Runner {
    /// Every argument passed to `binary` to run `script`. Errors when an
    /// argument line has unbalanced quotes.
    pub fn arguments(&self, script: &str) -> Result<Vec<String>, String> {
        let script = script.trim();
        let mut arguments: Vec<String> = self.leading.iter().map(|arg| arg.to_string()).collect();
        match self.script {
            ScriptForm::Name => arguments.push(script.to_string()),
            ScriptForm::Arguments => arguments.extend(split_arguments(script)?),
        }
        Ok(arguments)
    }
}

impl PackageManager {
    /// How to call this runner's program. `None` for a custom command, which
    /// the shell resolves itself.
    pub fn runner(&self) -> Option<Runner> {
        use ScriptForm::{Arguments, Name};
        let (binary, leading, shown, script): (_, &'static [&'static str], _, _) = match self {
            PackageManager::Npm => ("npm", &["run"], "npm run", Name),
            PackageManager::Pnpm => ("pnpm", &["run"], "pnpm run", Name),
            PackageManager::Yarn => ("yarn", &["run"], "yarn run", Name),
            PackageManager::Bun => ("bun", &["run"], "bun run", Name),
            PackageManager::Deno => ("deno", &["task"], "deno task", Name),
            PackageManager::Make => ("make", &[], "make", Name),
            PackageManager::Just => ("just", &[], "just", Name),
            PackageManager::Task => ("task", &[], "task", Name),
            // Composer ends a script after 300 seconds unless told not to.
            PackageManager::Composer => ("composer", &["run-script", "--timeout=0"], "composer run", Name),
            PackageManager::Cargo => ("cargo", &[], "cargo", Arguments),
            PackageManager::Uv => ("uv", &["run"], "uv run", Arguments),
            PackageManager::Poetry => ("poetry", &["run"], "poetry run", Arguments),
            PackageManager::Command => return None,
        };
        Some(Runner { binary, leading, shown, script })
    }

    /// The command line for `script`, as the user would type it.
    pub fn command_line(&self, script: &str) -> String {
        let script = script.trim();
        match self.runner() {
            Some(runner) => format!("{} {}", runner.shown, script),
            None => script.to_string(),
        }
    }

    /// What the form calls the script field, for error messages.
    pub fn script_label(&self) -> &'static str {
        match self {
            PackageManager::Make => "Target",
            PackageManager::Just => "Recipe",
            PackageManager::Task => "Task",
            PackageManager::Cargo | PackageManager::Uv | PackageManager::Poetry => "Arguments",
            PackageManager::Command => "Command",
            PackageManager::Npm
            | PackageManager::Pnpm
            | PackageManager::Yarn
            | PackageManager::Bun
            | PackageManager::Deno
            | PackageManager::Composer => "Script",
        }
    }

    /// Whether a server must not start when the project's Node version
    /// cannot be selected. A custom command may run anything, so it counts.
    pub fn needs_node(&self) -> bool {
        matches!(
            self,
            PackageManager::Npm
                | PackageManager::Pnpm
                | PackageManager::Yarn
                | PackageManager::Bun
                | PackageManager::Command
        )
    }
}

/// A configured dev server for a project: which script to run, with which
/// package manager, from which directory. Persisted independently of the
/// running process — a config can exist (and be edited) whether or not the
/// server is currently running.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Stable identifier, generated on first save.
    pub id: String,
    /// Display name (e.g. "web", "api"). May be empty: the server is then
    /// shown by its command line. Read it through `display_name`.
    pub name: String,
    pub package_manager: PackageManager,
    /// The script, target or task to run (e.g. "dev"). For cargo, uv and
    /// poetry, a line of arguments (e.g. "run --bin api"). For
    /// `PackageManager::Command`, the full command line.
    pub script: String,
    /// Directory the server runs from, relative to the project directory.
    /// Empty string means the project root — used for monorepos where a
    /// server lives in a subpackage.
    #[serde(default)]
    pub subdirectory: String,
    /// Optional port the server is expected to listen on, used only to show
    /// an "Open" link once running. Not passed to the process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default)]
    pub created_at: String,
}

impl ServerConfig {
    /// The command line this server runs, as the user would type it
    /// (e.g. `npm run dev`, or a custom command as written).
    pub fn command_line(&self) -> String {
        self.package_manager.command_line(&self.script)
    }

    /// The name shown for this server: its own name, or its command line
    /// when the name is blank (VEL-508). Derived rather than stored, so a
    /// nameless server keeps showing its current command after an edit.
    pub fn display_name(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            self.command_line()
        } else {
            name.to_string()
        }
    }
}

/// A single captured line of process output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLine {
    pub stream: LogStream,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Stdout,
    Stderr,
}

/// A `ServerConfig` combined with its current runtime state. Returned to the
/// frontend for both the per-project tab and the cross-project Tools view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevServerStatus {
    pub id: String,
    pub project: String,
    /// The `local_key` of the project named by `project`. Filled by the
    /// commands from the registry; `None` for an unregistered project or one
    /// with no key yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_key: Option<String>,
    pub name: String,
    pub package_manager: PackageManager,
    pub script: String,
    pub subdirectory: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// The checkout the server was last started in: the project folder, or
    /// an agent session's worktree. `None` when it has not been started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<String>,
    /// When the server was first configured (RFC 3339), copied from its
    /// `ServerConfig`. Lets the Tools "Servers" view sort by recency for a
    /// server that has not been started this session. `None` when the
    /// config predates the field or has an empty value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// URLs the server has printed to stdout/stderr that point back at this
    /// machine (e.g. `http://localhost:5173/`), in first-seen order. Detected
    /// from output rather than configured, so it reflects the port the
    /// server actually bound to even if that differs from `port`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    /// Most recent line of output that looks like a crash (e.g. an
    /// `EADDRINUSE` listen failure). Set while a watch-mode supervisor keeps
    /// the process tree alive after the real server died, so `running` alone
    /// would misreport it. Cleared once the server prints a local URL again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Something a runner can start, found in a project's own files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptSuggestion {
    /// The value for `ServerConfig::script`.
    pub name: String,
    /// What it runs where the file says so, or else its command line. Shown
    /// to the user only, never run.
    pub command: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(name: &str, package_manager: PackageManager, script: &str) -> ServerConfig {
        ServerConfig {
            id: "id".into(),
            name: name.into(),
            package_manager,
            script: script.into(),
            subdirectory: String::new(),
            port: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn display_name_uses_the_name_when_set() {
        assert_eq!(config(" web ", PackageManager::Npm, "dev").display_name(), "web");
    }

    #[test]
    fn display_name_falls_back_to_the_command_line() {
        assert_eq!(config("", PackageManager::Npm, "dev").display_name(), "npm run dev");
        assert_eq!(config("   ", PackageManager::Pnpm, "start").display_name(), "pnpm run start");
        assert_eq!(config("", PackageManager::Command, "make serve").display_name(), "make serve");
    }

    /// Runner, saved name, script, program with its arguments, command line.
    /// `types.test.ts` holds the same command lines.
    #[allow(clippy::type_complexity)]
    const RUNNERS: [(PackageManager, &str, &str, &[&str], &str); 12] = [
        (PackageManager::Npm, "npm", "dev", &["npm", "run", "dev"], "npm run dev"),
        (PackageManager::Pnpm, "pnpm", "dev", &["pnpm", "run", "dev"], "pnpm run dev"),
        (PackageManager::Yarn, "yarn", "dev", &["yarn", "run", "dev"], "yarn run dev"),
        (PackageManager::Bun, "bun", "dev", &["bun", "run", "dev"], "bun run dev"),
        (PackageManager::Deno, "deno", "dev", &["deno", "task", "dev"], "deno task dev"),
        (PackageManager::Make, "make", "serve", &["make", "serve"], "make serve"),
        (PackageManager::Just, "just", "serve", &["just", "serve"], "just serve"),
        (PackageManager::Task, "task", "web:dev", &["task", "web:dev"], "task web:dev"),
        (
            PackageManager::Composer,
            "composer",
            "dev",
            &["composer", "run-script", "--timeout=0", "dev"],
            "composer run dev",
        ),
        (
            PackageManager::Cargo,
            "cargo",
            "run --bin api",
            &["cargo", "run", "--bin", "api"],
            "cargo run --bin api",
        ),
        (
            PackageManager::Uv,
            "uv",
            "uvicorn app:app --reload",
            &["uv", "run", "uvicorn", "app:app", "--reload"],
            "uv run uvicorn app:app --reload",
        ),
        (
            PackageManager::Poetry,
            "poetry",
            "flask --app 'my app' run",
            &["poetry", "run", "flask", "--app", "my app", "run"],
            "poetry run flask --app 'my app' run",
        ),
    ];

    #[test]
    fn each_runner_has_its_arguments_command_line_and_saved_name() {
        for (pm, saved, script, program, shown) in RUNNERS {
            let runner = pm.runner().unwrap();
            assert_eq!(runner.binary, program[0]);
            assert_eq!(runner.arguments(script).unwrap(), program[1..], "{saved}");
            assert_eq!(config("", pm, script).command_line(), shown);
            assert_eq!(serde_json::to_value(pm).unwrap(), saved);
            assert_eq!(serde_json::from_value::<PackageManager>(saved.into()).unwrap(), pm);
        }
        assert!(PackageManager::Command.runner().is_none());
        assert_eq!(serde_json::to_value(PackageManager::Command).unwrap(), "command");
    }

    #[test]
    fn a_single_name_stays_one_argument() {
        let make = PackageManager::Make.runner().unwrap();
        assert_eq!(make.arguments(" two words; 'x ").unwrap(), ["two words; 'x"]);
    }

    #[test]
    fn an_argument_line_with_an_open_quote_is_an_error() {
        let cargo = PackageManager::Cargo.runner().unwrap();
        assert!(cargo.arguments("run --bin 'api").unwrap_err().contains("quote"));
    }
}
