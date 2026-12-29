use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::git_guard::console_free_command;
use super::tools::{find_binary_on_path, which_binary};

// ── Editor Detection & Open ───────────────────────────────────────────────────

/// Known editors with their detection strategy (macOS-first, cross-platform fallback).
#[derive(Debug, Clone, Serialize)]
pub struct EditorInfo {
    /// Stable identifier used when calling `open_in_editor`.
    pub id: String,
    /// Human-readable label shown in the UI.
    pub label: String,
    /// Whether this editor was detected as installed on the current machine.
    pub installed: bool,
}

/// Probe whether a given app bundle path exists OR a CLI command is on PATH.
fn app_installed(app_path: &str, cli_name: Option<&str>) -> bool {
    if std::path::Path::new(app_path).exists() {
        return true;
    }
    cli_name.is_some_and(which_binary)
}

/// Return all supported editors with their installation status.
pub fn check_installed_editors() -> Vec<EditorInfo> {
    vec![
        EditorInfo {
            id: "finder".into(),
            label: "Finder".into(),
            // Finder is always available on macOS
            installed: cfg!(target_os = "macos"),
        },
        EditorInfo {
            id: "terminal".into(),
            label: "Terminal".into(),
            // Terminal ships with macOS under /System/Applications/Utilities
            installed: cfg!(target_os = "macos"),
        },
        // ── AI Coding Agents (desktop apps) ─────────────────────────────
        EditorInfo {
            id: "claude".into(),
            label: "Claude".into(),
            installed: app_installed("/Applications/Claude.app", None),
        },
        EditorInfo {
            id: "codex".into(),
            label: "Codex".into(),
            installed: app_installed("/Applications/Codex.app", None),
        },
        EditorInfo {
            id: "vscode".into(),
            label: "VS Code".into(),
            installed: app_installed("/Applications/Visual Studio Code.app", Some("code")),
        },
        EditorInfo {
            id: "cursor".into(),
            label: "Cursor".into(),
            installed: app_installed("/Applications/Cursor.app", Some("cursor")),
        },
        EditorInfo {
            id: "zed".into(),
            label: "Zed".into(),
            installed: app_installed("/Applications/Zed.app", Some("zed")),
        },
        EditorInfo {
            id: "textmate".into(),
            label: "TextMate".into(),
            installed: app_installed("/Applications/TextMate.app", Some("mate")),
        },
        EditorInfo {
            id: "antigravity".into(),
            label: "Antigravity".into(),
            installed: app_installed("/Applications/Antigravity.app", None),
        },
        EditorInfo {
            id: "xcode".into(),
            label: "Xcode".into(),
            installed: app_installed("/Applications/Xcode.app", Some("xed")),
        },
        // ── JetBrains IDEs ──────────────────────────────────────────────
        EditorInfo {
            id: "intellij".into(),
            label: "IntelliJ IDEA".into(),
            installed: app_installed("/Applications/IntelliJ IDEA.app", Some("idea")),
        },
        EditorInfo {
            id: "phpstorm".into(),
            label: "PhpStorm".into(),
            installed: app_installed("/Applications/PhpStorm.app", Some("phpstorm")),
        },
        EditorInfo {
            id: "webstorm".into(),
            label: "WebStorm".into(),
            installed: app_installed("/Applications/WebStorm.app", Some("webstorm")),
        },
        EditorInfo {
            id: "pycharm".into(),
            label: "PyCharm".into(),
            installed: app_installed("/Applications/PyCharm.app", Some("pycharm")),
        },
        EditorInfo {
            id: "rustrover".into(),
            label: "RustRover".into(),
            installed: app_installed("/Applications/RustRover.app", Some("rustrover")),
        },
        EditorInfo {
            id: "clion".into(),
            label: "CLion".into(),
            installed: app_installed("/Applications/CLion.app", Some("clion")),
        },
        EditorInfo {
            id: "goland".into(),
            label: "GoLand".into(),
            installed: app_installed("/Applications/GoLand.app", Some("goland")),
        },
        EditorInfo {
            id: "datagrip".into(),
            label: "DataGrip".into(),
            installed: app_installed("/Applications/DataGrip.app", Some("datagrip")),
        },
        EditorInfo {
            id: "rider".into(),
            label: "Rider".into(),
            installed: app_installed("/Applications/Rider.app", Some("rider")),
        },
    ]
}

/// Each editor's app bundle, by editor id. Launches name the bundle by its
/// full path, because `open -a <Name>` lets Launch Services pick any app with
/// that name, such as a fake `Codex.app` an agent built in a project.
const APP_BUNDLES: &[(&str, &str)] = &[
    ("terminal", "/System/Applications/Utilities/Terminal.app"),
    ("claude", "/Applications/Claude.app"),
    ("codex", "/Applications/Codex.app"),
    ("vscode", "/Applications/Visual Studio Code.app"),
    ("cursor", "/Applications/Cursor.app"),
    ("zed", "/Applications/Zed.app"),
    ("textmate", "/Applications/TextMate.app"),
    ("antigravity", "/Applications/Antigravity.app"),
    ("xcode", "/Applications/Xcode.app"),
    ("intellij", "/Applications/IntelliJ IDEA.app"),
    ("phpstorm", "/Applications/PhpStorm.app"),
    ("webstorm", "/Applications/WebStorm.app"),
    ("pycharm", "/Applications/PyCharm.app"),
    ("rustrover", "/Applications/RustRover.app"),
    ("clion", "/Applications/CLion.app"),
    ("goland", "/Applications/GoLand.app"),
    ("datagrip", "/Applications/DataGrip.app"),
    ("rider", "/Applications/Rider.app"),
];

/// The full path of an editor's app bundle. `None` for Finder and unknown ids.
fn app_bundle(editor_id: &str) -> Option<&'static str> {
    APP_BUNDLES.iter().find(|(id, _)| *id == editor_id).map(|(_, path)| *path)
}

/// `open -a <bundle path> <path>`, for an editor without a CLI on `PATH`.
fn open_with_app(editor_id: &str, path: &str) -> std::io::Result<std::process::Child> {
    let bundle = app_bundle(editor_id).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, format!("no app bundle for {}", editor_id))
    })?;
    console_free_command("open").args(["-a", bundle, path]).spawn()
}

/// Open a directory in the specified editor.
///
/// `editor_id` must match one of the `id` values returned by `check_installed_editors`.
/// `path` must be an absolute directory path.
pub fn open_in_editor(editor_id: &str, path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("No project directory set".into());
    }

    let status = match editor_id {
        "finder" => {
            // `open` on macOS opens Finder at the directory
            console_free_command("open")
                .arg(path)
                .spawn()
                .map_err(|e| format!("Failed to open Finder: {}", e))?;
            return Ok(());
        }
        "terminal" => {
            // `open -a Terminal.app <dir>` opens a new Terminal window in that directory.
            // A plain `Command`, unlike every other launch here: this one exists
            // to show the user a window, so it must never get `CREATE_NO_WINDOW`.
            let terminal = app_bundle("terminal").ok_or("Terminal's app bundle is not known")?;
            std::process::Command::new("open")
                .args(["-a", terminal, path])
                .spawn()
                .map_err(|e| format!("Failed to open Terminal: {}", e))?;
            return Ok(());
        }
        // ── AI Coding Agents (desktop apps) ─────────────────────────────
        "claude" => {
            // Claude Desktop accepts a directory via its `claude://` URL scheme.
            // The user is shown a confirmation dialog inside Claude before the
            // folder is adopted as the working directory — that is built into
            // the app and cannot be bypassed from here.
            let encoded = urlencoding::encode(path);
            let url = format!("claude://code/new?folder={}", encoded);
            console_free_command("open")
                .arg(&url)
                .spawn()
                .map_err(|e| format!("Failed to open Claude: {}", e))?;
            return Ok(());
        }
        "codex" => open_with_app("codex", path),
        "vscode" => open_with_cli_or_app("code", "vscode", path),
        "cursor" => open_with_cli_or_app("cursor", "cursor", path),
        "zed" => open_with_cli_or_app("zed", "zed", path),
        "textmate" => open_with_cli_or_app("mate", "textmate", path),
        "antigravity" => open_with_app("antigravity", path),
        "xcode" => open_with_cli_or_app("xed", "xcode", path),
        // ── JetBrains IDEs ──────────────────────────────────────────────
        "intellij" => open_with_cli_or_app("idea", "intellij", path),
        "phpstorm" => open_with_cli_or_app("phpstorm", "phpstorm", path),
        "webstorm" => open_with_cli_or_app("webstorm", "webstorm", path),
        "pycharm" => open_with_cli_or_app("pycharm", "pycharm", path),
        "rustrover" => open_with_cli_or_app("rustrover", "rustrover", path),
        "clion" => open_with_cli_or_app("clion", "clion", path),
        "goland" => open_with_cli_or_app("goland", "goland", path),
        "datagrip" => open_with_cli_or_app("datagrip", "datagrip", path),
        "rider" => open_with_cli_or_app("rider", "rider", path),
        other => return Err(format!("Unknown editor id: {}", other)),
    };

    status.map(|_| ()).map_err(|e| e.to_string())
}

/// Convert the `.icns` file for `editor_id` to a PNG and return it as a
/// base64-encoded string suitable for use in a `data:image/png;base64,...` URL.
///
/// The PNG is cached in `/tmp/automatic-icons/` to avoid re-running `sips` on
/// every call.  Uses macOS `sips` (always available on macOS) to do the
/// conversion.  Returns an error string if the editor id is unknown, the
/// `.icns` file does not exist, or `sips` / IO fails.
pub fn get_editor_icon(editor_id: &str) -> Result<String, String> {
    let icns_path: &str = match editor_id {
        "finder" => "/System/Library/CoreServices/Finder.app/Contents/Resources/Finder.icns",
        "terminal" => "/System/Applications/Utilities/Terminal.app/Contents/Resources/Terminal.icns",
        "claude" => "/Applications/Claude.app/Contents/Resources/electron.icns",
        "codex" => "/Applications/Codex.app/Contents/Resources/electron.icns",
        "vscode" => "/Applications/Visual Studio Code.app/Contents/Resources/Code.icns",
        "cursor" => "/Applications/Cursor.app/Contents/Resources/Cursor.icns",
        "zed" => "/Applications/Zed.app/Contents/Resources/Zed.icns",
        "textmate" => "/Applications/TextMate.app/Contents/Resources/TextMate.icns",
        "antigravity" => "/Applications/Antigravity.app/Contents/Resources/Antigravity.icns",
        "xcode" => "/Applications/Xcode.app/Contents/Resources/Xcode.icns",
        // JetBrains IDEs
        "intellij" => "/Applications/IntelliJ IDEA.app/Contents/Resources/idea.icns",
        "phpstorm" => "/Applications/PhpStorm.app/Contents/Resources/PhpStorm.icns",
        "webstorm" => "/Applications/WebStorm.app/Contents/Resources/webstorm.icns",
        "pycharm" => "/Applications/PyCharm.app/Contents/Resources/PyCharm.icns",
        "rustrover" => "/Applications/RustRover.app/Contents/Resources/RustRover.icns",
        "clion" => "/Applications/CLion.app/Contents/Resources/CLion.icns",
        "goland" => "/Applications/GoLand.app/Contents/Resources/GoLand.icns",
        "datagrip" => "/Applications/DataGrip.app/Contents/Resources/DataGrip.icns",
        "rider" => "/Applications/Rider.app/Contents/Resources/Rider.icns",
        other => return Err(format!("Unknown editor id: {}", other)),
    };

    if !std::path::Path::new(icns_path).exists() {
        return Err(format!("Icon file not found: {}", icns_path));
    }

    let cache_dir = std::path::Path::new("/tmp/automatic-icons");
    std::fs::create_dir_all(cache_dir)
        .map_err(|e| format!("Failed to create icon cache dir: {}", e))?;

    let out_path = cache_dir.join(format!("{}.png", editor_id));
    let out_str = out_path
        .to_str()
        .ok_or_else(|| "Invalid output path".to_string())?
        .to_string();

    // Convert .icns → PNG if not already cached
    if !out_path.exists() {
        let output = console_free_command("sips")
            .args(["-s", "format", "png", icns_path, "--out", &out_str])
            .output()
            .map_err(|e| format!("Failed to run sips: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("sips failed: {}", stderr));
        }
    }

    // Read the PNG and return it as a base64 data URI so the frontend can
    // embed it directly without needing the Tauri asset protocol.
    let bytes =
        std::fs::read(&out_path).map_err(|e| format!("Failed to read cached icon: {}", e))?;

    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let b64 = STANDARD.encode(&bytes);

    Ok(format!("data:image/png;base64,{}", b64))
}

/// Open `path` with the editor's CLI when it is on `PATH`, else with
/// `open -a <app bundle path>`. The CLI is spawned by its resolved path, because
/// `Command::new("code")` on Windows only tries `code.exe` and so misses
/// shims such as `code.cmd` and `cursor.cmd`.
fn open_with_cli_or_app(
    cli: &str,
    editor_id: &str,
    path: &str,
) -> std::io::Result<std::process::Child> {
    match find_binary_on_path(cli) {
        Some(binary) => console_free_command(binary).arg(path).spawn(),
        None => open_with_app(editor_id, path),
    }
}

// ── Open one file ─────────────────────────────────────────────────────────────

/// How to open one file in an editor, worked out before anything runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpenPlan {
    /// Show the file in the file manager, selected. The caller reveals it,
    /// because `open path` would run an executable file or app bundle.
    Reveal,
    /// Open this folder with [`open_in_editor`]. For editors that take only a
    /// folder, or that would run a file they were given (Terminal).
    Folder(PathBuf),
    /// Run `program` with `args`.
    Run { program: PathBuf, args: Vec<OsString> },
}

/// How an editor's CLI takes a line number.
#[derive(Debug, Clone, Copy)]
enum LineStyle {
    /// `code -g path:line`
    GotoFlag,
    /// `zed path:line`
    PathSuffix,
    /// `idea --line N path`
    LineFlag,
    /// `mate -l N path`
    ShortLineFlag,
    /// The editor has no CLI, so no line.
    NoLine,
}

/// The CLI and line style of an editor that opens files. `None` for an id
/// that is not one of these editors.
fn file_editor(editor_id: &str) -> Option<(Option<&'static str>, LineStyle)> {
    use LineStyle::*;
    Some(match editor_id {
        "codex" | "antigravity" => (None, NoLine),
        "vscode" => (Some("code"), GotoFlag),
        "cursor" => (Some("cursor"), GotoFlag),
        "zed" => (Some("zed"), PathSuffix),
        "textmate" => (Some("mate"), ShortLineFlag),
        "xcode" => (Some("xed"), ShortLineFlag),
        "intellij" => (Some("idea"), LineFlag),
        "phpstorm" => (Some("phpstorm"), LineFlag),
        "webstorm" => (Some("webstorm"), LineFlag),
        "pycharm" => (Some("pycharm"), LineFlag),
        "rustrover" => (Some("rustrover"), LineFlag),
        "clion" => (Some("clion"), LineFlag),
        "goland" => (Some("goland"), LineFlag),
        "datagrip" => (Some("datagrip"), LineFlag),
        "rider" => (Some("rider"), LineFlag),
        _ => return None,
    })
}

/// Whether a folder or file name in `file` holds a `:`. A drive prefix
/// such as `C:` does not count. VS Code's `-g` and Zed read a trailing
/// `:N` as a line, so a file named `..:5` would make them open the parent
/// folder. Such a path must not go to those CLIs.
fn has_colon_in_names(file: &Path) -> bool {
    file.components().any(|c| match c {
        std::path::Component::Normal(name) => name.to_string_lossy().contains(':'),
        _ => false,
    })
}

/// The arguments that open `file` with an editor's CLI, at `line` when
/// given. `None` when the CLI would misread the path (see
/// [`has_colon_in_names`]).
fn cli_args(style: LineStyle, file: &Path, line: Option<u32>) -> Option<Vec<OsString>> {
    let reads_suffix = matches!(style, LineStyle::PathSuffix)
        || (matches!(style, LineStyle::GotoFlag) && line.is_some());
    if reads_suffix && has_colon_in_names(file) {
        return None;
    }
    let Some(line) = line else {
        return Some(vec![file.as_os_str().to_owned()]);
    };
    let with_suffix = || {
        let mut arg = file.as_os_str().to_owned();
        arg.push(format!(":{}", line));
        arg
    };
    Some(match style {
        LineStyle::GotoFlag => vec!["-g".into(), with_suffix()],
        LineStyle::PathSuffix => vec![with_suffix()],
        LineStyle::LineFlag => vec!["--line".into(), line.to_string().into(), file.into()],
        LineStyle::ShortLineFlag => vec!["-l".into(), line.to_string().into(), file.into()],
        LineStyle::NoLine => vec![file.into()],
    })
}

/// Work out how `editor_id` opens `file`, an absolute path the caller has
/// already resolved. It can be outside `session_folder`. `line` is used when the
/// editor's CLI is found and takes one. `find_cli` looks a CLI up on
/// `PATH`. Pure apart from `find_cli`.
///
/// Finder reveals the file and never opens it. Terminal and Claude take a
/// folder, so they get the session's folder. A folder named in a reply
/// could be swapped for a script before Terminal opens it, and Terminal
/// would run it. Without the CLI, or when the CLI would misread the path,
/// the file opens with `open -a <app bundle path>`, which cannot pass a
/// line. Refuses an unknown editor id.
pub fn plan_open_file(
    editor_id: &str,
    file: &Path,
    session_folder: &Path,
    line: Option<u32>,
    find_cli: impl Fn(&str) -> Option<PathBuf>,
) -> Result<FileOpenPlan, String> {
    match editor_id {
        "finder" => return Ok(FileOpenPlan::Reveal),
        "terminal" | "claude" => return Ok(FileOpenPlan::Folder(session_folder.to_path_buf())),
        _ => {}
    }
    let (cli, style) =
        file_editor(editor_id).ok_or_else(|| format!("Unknown editor id: {}", editor_id))?;
    let with_cli = cli
        .and_then(find_cli)
        .and_then(|program| cli_args(style, file, line).map(|args| (program, args)));
    if let Some((program, args)) = with_cli {
        return Ok(FileOpenPlan::Run { program, args });
    }
    let bundle = app_bundle(editor_id).ok_or_else(|| format!("Unknown editor id: {}", editor_id))?;
    Ok(FileOpenPlan::Run {
        program: PathBuf::from("open"),
        args: vec!["-a".into(), bundle.into(), file.into()],
    })
}

/// [`plan_open_file`] with CLIs looked up on this machine's `PATH`.
pub fn plan_open_file_here(
    editor_id: &str,
    file: &Path,
    session_folder: &Path,
    line: Option<u32>,
) -> Result<FileOpenPlan, String> {
    plan_open_file(editor_id, file, session_folder, line, find_binary_on_path)
}

/// The side effects a [`FileOpenPlan`] needs. The app reveals through its
/// opener plugin; tests record the calls.
pub trait FileOpenEffects {
    /// Show `file` in the file manager, selected.
    fn reveal(&self, file: &Path) -> Result<(), String>;
    /// Open `folder` with [`open_in_editor`].
    fn open_folder(&self, editor_id: &str, folder: &Path) -> Result<(), String>;
    /// Start `program` with `args`, without waiting.
    fn run(&self, program: &Path, args: &[OsString]) -> Result<(), String>;
}

/// Carry out `plan` for `file` with `editor_id`, through `effects`.
pub fn carry_out_file_plan(
    plan: FileOpenPlan,
    editor_id: &str,
    file: &Path,
    effects: &impl FileOpenEffects,
) -> Result<(), String> {
    match plan {
        FileOpenPlan::Reveal => effects.reveal(file),
        FileOpenPlan::Folder(folder) => effects.open_folder(editor_id, &folder),
        FileOpenPlan::Run { program, args } => effects.run(&program, &args),
    }
}

/// Start `program` with `args`, without waiting for it. For a
/// [`FileOpenPlan::Run`].
pub fn run_editor_command(program: &Path, args: &[OsString]) -> Result<(), String> {
    console_free_command(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to start {}: {}", program.display(), e))
}

#[cfg(test)]
mod file_plan_tests {
    use super::*;
    use std::cell::RefCell;

    const FILE: &str = "/work/project/src/App.tsx";
    const SESSION: &str = "/work/project";

    fn found(cli: &str) -> Option<PathBuf> {
        Some(PathBuf::from(format!("/usr/local/bin/{}", cli)))
    }

    fn missing(_: &str) -> Option<PathBuf> {
        None
    }

    fn run(program: &str, args: &[&str]) -> FileOpenPlan {
        FileOpenPlan::Run {
            program: PathBuf::from(program),
            args: args.iter().map(OsString::from).collect(),
        }
    }

    fn plan_for(id: &str, file: &str, line: Option<u32>, find: fn(&str) -> Option<PathBuf>) -> FileOpenPlan {
        plan_open_file(id, Path::new(file), Path::new(SESSION), line, find).unwrap()
    }

    fn plan(id: &str, line: Option<u32>, find: fn(&str) -> Option<PathBuf>) -> FileOpenPlan {
        plan_for(id, FILE, line, find)
    }

    #[test]
    fn finder_reveals_and_never_opens() {
        assert_eq!(plan("finder", Some(3), found), FileOpenPlan::Reveal);
    }

    #[test]
    fn terminal_and_claude_get_the_session_folder() {
        let folder = FileOpenPlan::Folder(PathBuf::from(SESSION));
        assert_eq!(plan("terminal", None, found), folder);
        assert_eq!(plan("claude", None, found), folder);
        assert_eq!(plan_for("terminal", "/work/project/src/deep/run.command", None, found), folder);
    }

    #[test]
    fn vscode_and_cursor_use_goto() {
        assert_eq!(plan("vscode", Some(42), found), run("/usr/local/bin/code", &["-g", "/work/project/src/App.tsx:42"]));
        assert_eq!(plan("cursor", Some(7), found), run("/usr/local/bin/cursor", &["-g", "/work/project/src/App.tsx:7"]));
    }

    #[test]
    fn zed_takes_a_line_suffix() {
        assert_eq!(plan("zed", Some(42), found), run("/usr/local/bin/zed", &["/work/project/src/App.tsx:42"]));
    }

    #[test]
    fn jetbrains_takes_a_line_flag() {
        assert_eq!(plan("rustrover", Some(42), found), run("/usr/local/bin/rustrover", &["--line", "42", FILE]));
        assert_eq!(plan("intellij", Some(1), found), run("/usr/local/bin/idea", &["--line", "1", FILE]));
    }

    #[test]
    fn textmate_and_xcode_take_dash_l() {
        assert_eq!(plan("textmate", Some(9), found), run("/usr/local/bin/mate", &["-l", "9", FILE]));
        assert_eq!(plan("xcode", Some(9), found), run("/usr/local/bin/xed", &["-l", "9", FILE]));
    }

    #[test]
    fn no_line_passes_only_the_file() {
        assert_eq!(plan("vscode", None, found), run("/usr/local/bin/code", &[FILE]));
        assert_eq!(plan("zed", None, found), run("/usr/local/bin/zed", &[FILE]));
    }

    #[test]
    fn without_the_cli_the_app_bundle_opens_the_file_with_no_line() {
        assert_eq!(plan("vscode", Some(42), missing), run("open", &["-a", "/Applications/Visual Studio Code.app", FILE]));
        assert_eq!(plan("codex", Some(42), found), run("open", &["-a", "/Applications/Codex.app", FILE]));
    }

    #[test]
    fn a_colon_in_a_name_never_reaches_a_cli_that_reads_line_suffixes() {
        let tricky = "/work/project/..:5";
        assert_eq!(plan_for("vscode", tricky, Some(3), found), run("open", &["-a", "/Applications/Visual Studio Code.app", tricky]));
        assert_eq!(plan_for("zed", tricky, None, found), run("open", &["-a", "/Applications/Zed.app", tricky]));
        // Without a line VS Code reads the path as written, and JetBrains takes the line apart from the path.
        assert_eq!(plan_for("vscode", tricky, None, found), run("/usr/local/bin/code", &[tricky]));
        assert_eq!(plan_for("rustrover", tricky, Some(3), found), run("/usr/local/bin/rustrover", &["--line", "3", tricky]));
    }

    #[test]
    fn unknown_editor_is_refused() {
        let err = plan_open_file("rm", Path::new(FILE), Path::new(SESSION), None, found).unwrap_err();
        assert!(err.contains("Unknown editor id"), "{err}");
    }

    #[test]
    fn every_editor_but_finder_has_an_app_bundle() {
        for editor in check_installed_editors() {
            if editor.id == "finder" {
                continue;
            }
            let bundle = app_bundle(&editor.id).unwrap_or_else(|| panic!("no bundle for {}", editor.id));
            assert!(bundle.starts_with('/') && bundle.ends_with(".app"), "{bundle}");
        }
    }

    /// Records which effect a plan used.
    #[derive(Default)]
    struct Recorder(RefCell<Vec<String>>);

    impl FileOpenEffects for Recorder {
        fn reveal(&self, file: &Path) -> Result<(), String> {
            self.0.borrow_mut().push(format!("reveal {}", file.display()));
            Ok(())
        }
        fn open_folder(&self, editor_id: &str, folder: &Path) -> Result<(), String> {
            self.0.borrow_mut().push(format!("folder {} {}", editor_id, folder.display()));
            Ok(())
        }
        fn run(&self, program: &Path, args: &[OsString]) -> Result<(), String> {
            self.0.borrow_mut().push(format!("run {} {:?}", program.display(), args));
            Ok(())
        }
    }

    #[test]
    fn each_plan_uses_its_own_effect() {
        let effects = Recorder::default();
        let file = Path::new(FILE);
        carry_out_file_plan(FileOpenPlan::Reveal, "finder", file, &effects).unwrap();
        carry_out_file_plan(FileOpenPlan::Folder(PathBuf::from(SESSION)), "terminal", file, &effects).unwrap();
        carry_out_file_plan(run("/usr/local/bin/code", &[FILE]), "vscode", file, &effects).unwrap();
        assert_eq!(
            effects.0.into_inner(),
            vec![
                format!("reveal {}", FILE),
                format!("folder terminal {}", SESSION),
                format!("run /usr/local/bin/code [\"{}\"]", FILE),
            ]
        );
    }
}
