use serde::{Deserialize, Serialize};

/// A script the user saved. Stored in the project's scripts file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedScript {
    /// Stable identifier, generated on first save.
    pub id: String,
    /// Display name. May be empty: the script is then shown by its command.
    pub name: String,
    /// The command line, run as written by the user's shell. It only ever
    /// comes from the user, through the app's form.
    pub command: String,
    /// The folder it runs in, relative to the project folder, with `/`
    /// between parts. Empty for the project folder itself.
    #[serde(default)]
    pub subdirectory: String,
    #[serde(default)]
    pub created_at: String,
}

/// What the form sends to save a script. A blank `id` makes a new one.
#[derive(Debug, Clone, Deserialize)]
pub struct ScriptDraft {
    pub id: String,
    pub name: String,
    pub command: String,
    pub subdirectory: String,
}

/// Where a script in the list comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptOrigin {
    Saved,
    Found,
}

/// One row of a project's script list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptEntry {
    pub origin: ScriptOrigin,
    /// The saved script's id. `None` for a found one.
    pub id: Option<String>,
    /// The saved name, the name in the project's file, or the command.
    pub name: String,
    /// The whole command line, as the terminal runs it.
    pub command: String,
    /// What the project's file says the command runs, when it says so. From
    /// the repository, so it is only shown, never run.
    pub detail: Option<String>,
    /// The project file a found script comes from, such as `Makefile`.
    pub file: Option<String>,
    pub subdirectory: String,
    /// The absolute folder it runs in.
    pub folder: String,
}

/// A project's scripts, read in one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptList {
    /// Saved scripts first, in the order they were added, then found ones by file.
    pub scripts: Vec<ScriptEntry>,
    /// Found scripts the user hid.
    pub hidden: Vec<ScriptEntry>,
    /// Why a project file could not be read, one message per file, and which
    /// saved scripts have a folder that leads out of the project.
    pub problems: Vec<String>,
}
