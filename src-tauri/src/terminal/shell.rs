//! Which shell a terminal runs, and where it starts.

use std::path::{Path, PathBuf};

/// The program a terminal runs and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// The user's shell as a login shell, so it reads the same profile a
/// terminal app does. `$SHELL`, else `/bin/zsh` where it is installed, else
/// `/bin/sh` (see [`crate::path_env::user_shell`]).
#[cfg(unix)]
pub fn user_shell_command() -> ShellCommand {
    login_shell(crate::path_env::user_shell())
}

/// `COMSPEC` (normally `cmd.exe`), else PowerShell, which every supported
/// Windows has.
#[cfg(windows)]
pub fn user_shell_command() -> ShellCommand {
    windows_shell(std::env::var("COMSPEC").ok())
}

/// The user's login shell running `command` and nothing else.
///
/// Quoting: `command` is passed as one argv entry and never spliced into
/// another command string. On unix that is `$SHELL -l -c <command>`, so the
/// shell parses `command` exactly as if the user typed it at a prompt, and
/// `-l` reads the login profile a terminal app reads. On Windows it is
/// `powershell.exe -NoLogo -NoProfile -Command <command>`. portable-pty
/// quotes each argument with the MSVCRT rules (`CommandLineToArgvW`), and
/// PowerShell reads its command line with the same rules, so the command
/// reaches PowerShell intact. `cmd.exe /c` was not used because cmd does
/// not read those rules: an argument with `"` in it would be misread.
#[cfg(unix)]
pub fn command_shell(command: &str) -> ShellCommand {
    let mut shell = user_shell_command();
    shell.args.push("-c".to_string());
    shell.args.push(command.to_string());
    shell
}

/// See the unix version for the quoting rules.
#[cfg(windows)]
pub fn command_shell(command: &str) -> ShellCommand {
    ShellCommand {
        program: "powershell.exe".to_string(),
        args: vec![
            "-NoLogo".to_string(),
            "-NoProfile".to_string(),
            "-Command".to_string(),
            command.to_string(),
        ],
    }
}

/// The longest command a chat may run. Longer text could push its tail
/// out of view in the confirm strip.
pub const MAX_CHAT_COMMAND: usize = 500;

/// `command`, trimmed, when a chat may run it, or why not. It must not be
/// empty, must be at most [`MAX_CHAT_COMMAND`] characters, and may hold only
/// printable ASCII (0x20 to 0x7E) and tab. Anything else, such as a wide
/// space, a bidi control or a combining mark, could make the command read
/// differently from what runs, so it is refused, not escaped. A command
/// that starts with `>` is refused too: the shell would read it as a
/// redirect that empties a file. The frontend applies the same rules.
pub fn checked_command(command: &str) -> Result<&str, String> {
    let command = command.trim_matches(|c| c == ' ' || c == '\t');
    if command.is_empty() {
        return Err("There is no command to run.".to_string());
    }
    let length = command.chars().count();
    if length > MAX_CHAT_COMMAND {
        return Err(format!(
            "The command is {} characters long. A command from chat can be at most {} characters.",
            length, MAX_CHAT_COMMAND
        ));
    }
    if let Some((index, c)) = command
        .chars()
        .enumerate()
        .find(|(_, c)| !(*c == '\t' || (' '..='~').contains(c)))
    {
        return Err(format!(
            "The command has a character that is not plain printable ASCII (U+{:04X}) at position {}. A command from chat may use only printable ASCII characters and tabs.",
            c as u32,
            index + 1
        ));
    }
    if command.starts_with('>') {
        return Err("The command starts with >, which the shell reads as a redirect that empties a file. It was not run.".to_string());
    }
    Ok(command)
}

/// `shell` started with `-l`. sh, bash, zsh and fish all take it.
pub fn login_shell(shell: String) -> ShellCommand {
    ShellCommand {
        program: shell,
        args: vec!["-l".to_string()],
    }
}

/// [`user_shell_command`]'s choice on Windows, given `COMSPEC`.
pub fn windows_shell(comspec: Option<String>) -> ShellCommand {
    let program = comspec
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "powershell.exe".to_string());
    ShellCommand {
        program,
        args: Vec::new(),
    }
}

/// The folder a terminal starts in: `requested` when given, else the home
/// folder. Refuses a folder that does not exist or is not a folder, rather
/// than starting somewhere the caller did not ask for.
pub fn starting_folder(requested: Option<&Path>, home: Option<PathBuf>) -> Result<PathBuf, String> {
    let folder = match requested {
        Some(path) => path.to_path_buf(),
        None => home.ok_or_else(|| {
            "Could not find your home folder to start the terminal in.".to_string()
        })?,
    };
    if !folder.is_absolute() {
        return Err(format!(
            "Cannot start a terminal in '{}': the folder must be an absolute path.",
            folder.display()
        ));
    }
    match std::fs::metadata(&folder) {
        Ok(meta) if meta.is_dir() => Ok(folder),
        Ok(_) => Err(format!(
            "Cannot start a terminal in '{}': it is not a folder.",
            folder.display()
        )),
        Err(e) => Err(format!(
            "Cannot start a terminal in '{}': {}.",
            folder.display(),
            e
        )),
    }
}
