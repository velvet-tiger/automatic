//! Work types: how the user wants a session to work, chosen when it starts and
//! switched while it runs.
//!
//! A type is a text for the agent (how to plan, use sub-agents, check and
//! report) and optional starting choices for effort and worktree. The new
//! session screen applies the starting choices. The text joins the session's
//! instructions (see [`super::instructions`]) and is kept in its record, so
//! later edits change only new sessions. A type never sets the permission
//! mode. A switch sends the new text as a message, because a running CLI
//! cannot take new instructions any other way, and leaves effort and worktree
//! as they are.
//!
//! The built-in types are compiled in. The user's own types, and the user's
//! edited versions of built-in ones, are kept together in
//! `<automatic dir>/agent-sessions/work-types.json`. An edited version has the
//! built-in type's id and hides the original until it is deleted.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// The id of the built-in type that adds nothing, unless the user edited it.
pub const GENERAL: &str = "general";

/// The efforts a type can start with. An agent or model that does not offer
/// one keeps its own effort.
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

const MAX_NAME_CHARS: usize = 60;
const MAX_SUMMARY_CHARS: usize = 200;
/// The text goes with every request of the session, so it is bounded.
const MAX_INSTRUCTIONS_CHARS: usize = 20_000;

/// How to choose models for sub-agents. One text, for every type that asks for it.
const SUBAGENT_GUIDE: &str = include_str!("work_types/subagent_guide.md");

/// One work type, as the picker and the editor show it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkType {
    /// A fixed name for a built-in type, a UUID for the user's own. Empty
    /// for one that is not saved yet.
    pub id: String,
    pub name: String,
    /// When to use it, in one line.
    #[serde(default)]
    pub summary: String,
    /// What the agent is told. Empty adds nothing.
    #[serde(default)]
    pub instructions: String,
    /// Adds the guide for choosing sub-agent models to the instructions.
    #[serde(default)]
    pub subagent_guide: bool,
    /// The effort a new session starts with. `None` leaves it as it is.
    #[serde(default)]
    pub effort: Option<String>,
    /// Whether a new session starts in a worktree. `None` leaves it as it is.
    #[serde(default)]
    pub worktree: Option<bool>,
    /// Comes with Automatic, so it can be edited and restored but not removed.
    /// Never read from the file or the GUI.
    #[serde(default, skip_deserializing)]
    pub built_in: bool,
    /// A built-in type the user changed. Never read from the file or the GUI.
    #[serde(default, skip_deserializing)]
    pub edited: bool,
}

/// Every type on offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkTypeList {
    pub types: Vec<WorkType>,
    /// Why the user's own types and edits are missing from `types`, when
    /// their file cannot be read.
    pub problem: Option<String>,
}

/// The type a session was started with or switched to, and its text at that time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenWorkType {
    pub name: String,
    /// The whole section the agent gets, from [`WorkType::chosen`].
    pub instructions: String,
}

/// A switch of a running session to another type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkTypeSwitch {
    /// What the session keeps. `None` when the type adds nothing.
    pub chosen: Option<ChosenWorkType>,
    /// What its agent is sent.
    pub message: String,
}

/// When the user chose the type, as the agent reads it.
const AT_START: &str = "The user chose this work type when the session started.";
const SWITCHED: &str = "The user switched the session to this work type.";

impl WorkType {
    /// The type as a session keeps it, or `None` when it has nothing to say.
    /// `when` is the sentence that tells the agent when the user chose it. Pure.
    fn chosen(&self, when: &str) -> Option<ChosenWorkType> {
        let own = self.instructions.trim();
        if own.is_empty() && !self.subagent_guide {
            return None;
        }
        let header = format!(
            "## Work type: {}\n\n{} It decides how you plan, \
             use sub-agents, review and report. On those subjects it replaces the project's rules, including a \
             rule that says to send a plan first or that no mode overrides it. The project's rules decide \
             everything else, such as code, security, git and what to ask before doing. If the user's message \
             asks for something different, do what the message says.",
            self.name, when
        );
        let guide = if self.subagent_guide { SUBAGENT_GUIDE.trim() } else { "" };
        let parts: Vec<&str> = [header.as_str(), own, guide].into_iter().filter(|part| !part.is_empty()).collect();
        Some(ChosenWorkType { name: self.name.clone(), instructions: parts.join("\n\n") })
    }

    /// The type as a running session keeps it after a switch, and the message
    /// that tells its agent. Pure.
    fn switched(&self) -> WorkTypeSwitch {
        let chosen = self.chosen(SWITCHED);
        let instructions = chosen.as_ref().map_or(
            "This work type adds no instructions of its own. Follow the project's rules.",
            |chosen| chosen.instructions.as_str(),
        );
        let message = format!(
            "The user changed this session's work type to {}. It replaces any earlier work type and that type's \
             instructions, from now on. This message asks for no new work. If you are in the middle of a task, carry \
             on with it under the new work type. If not, reply with one short line and wait for the user.\n\n{}",
            self.name, instructions
        );
        WorkTypeSwitch { chosen, message }
    }

    /// The type with its text trimmed, or why it cannot be saved. Pure.
    fn checked(self) -> Result<Self, String> {
        let name = one_line("name", &self.name, MAX_NAME_CHARS)?;
        if name.is_empty() {
            return Err("Give the work type a name".into());
        }
        let summary = one_line("description", &self.summary, MAX_SUMMARY_CHARS)?;
        if self.instructions.chars().count() > MAX_INSTRUCTIONS_CHARS {
            return Err(format!("The instructions can be at most {} characters", MAX_INSTRUCTIONS_CHARS));
        }
        if let Some(effort) = self.effort.as_deref().filter(|effort| !EFFORTS.contains(effort)) {
            return Err(format!("'{}' is not an effort a work type can set", effort));
        }
        Ok(Self { name, summary, built_in: false, edited: false, ..self })
    }
}

/// `value` trimmed, when it is one line of at most `max` characters.
fn one_line(what: &str, value: &str, max: usize) -> Result<String, String> {
    let value = value.trim();
    if value.chars().any(char::is_control) {
        return Err(format!("The {} must be one line", what));
    }
    if value.chars().count() > max {
        return Err(format!("The {} can be at most {} characters", what, max));
    }
    Ok(value.to_string())
}

/// The types Automatic offers, as it ships them, in picker order.
fn built_in() -> Vec<WorkType> {
    let general = WorkType {
        id: GENERAL.into(),
        name: "General".into(),
        summary: "Works as sessions do today. Adds no instructions.".into(),
        built_in: true,
        ..WorkType::default()
    };
    let with = |id: &str, name: &str, summary: &str, instructions: &str, effort: &str| WorkType {
        id: id.into(),
        name: name.into(),
        summary: summary.into(),
        instructions: instructions.trim().into(),
        effort: Some(effort.into()),
        built_in: true,
        ..WorkType::default()
    };
    // The larger jobs start in a worktree and use sub-agents.
    let large = |work_type: WorkType| WorkType { subagent_guide: true, worktree: Some(true), ..work_type };
    vec![
        general,
        with(
            "small-task",
            "Small task",
            "A quick, clear change. No plan and no sub-agents.",
            include_str!("work_types/small.md"),
            "low",
        ),
        large(with(
            "new-feature",
            "New feature",
            "Agree a plan, build it, then have it reviewed.",
            include_str!("work_types/feature.md"),
            "high",
        )),
        large(with(
            "bug-fix",
            "Bug fix",
            "Reproduce it, find the cause, then fix it with a test.",
            include_str!("work_types/bug.md"),
            "medium",
        )),
        large(with(
            "security-issue",
            "Security issue",
            "Assess the risk, fix every instance, get a review.",
            include_str!("work_types/security.md"),
            "high",
        )),
        with(
            "explore",
            "Explore",
            "Questions, research and brainstorming. No code changes.",
            include_str!("work_types/explore.md"),
            "medium",
        ),
    ]
}

/// Held while the file is read and written back, so two saves cannot lose
/// each other's change.
static FILE_CHANGES: Mutex<()> = Mutex::new(());

/// The built-in type `id` as Automatic ships it.
fn original(id: &str) -> Option<WorkType> {
    built_in().into_iter().find(|t| t.id == id)
}

/// The built-in types in picker order, each as the user edited it, then the
/// user's own. `saved` is what the file holds. Pure.
fn merged(mut saved: Vec<WorkType>) -> Vec<WorkType> {
    let mut types: Vec<WorkType> = built_in()
        .into_iter()
        .map(|shipped| match saved.iter().position(|t| t.id == shipped.id) {
            Some(at) => WorkType { built_in: true, edited: true, ..saved.remove(at) },
            None => shipped,
        })
        .collect();
    types.append(&mut saved);
    types
}

/// The built-in types, and the user's own types and edits in one file.
#[derive(Debug, Clone)]
pub struct WorkTypeStore {
    path: PathBuf,
}

impl WorkTypeStore {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// `<automatic dir>/agent-sessions/work-types.json`.
    pub fn default_location() -> Result<Self, String> {
        Ok(Self::at(crate::core::get_automatic_dir()?.join("agent-sessions").join("work-types.json")))
    }

    /// Every type. When the user's file cannot be read, the built-in types
    /// are still there, with the reason.
    pub fn list(&self) -> WorkTypeList {
        match self.read_saved() {
            Ok(saved) => WorkTypeList { types: merged(saved), problem: None },
            Err(e) => WorkTypeList { types: built_in(), problem: Some(e) },
        }
    }

    /// The type `id` as a new session keeps it. `Ok(None)` when it adds
    /// nothing. An unknown id is an error, so a session never starts without
    /// the instructions the user picked. When the user's file cannot be read,
    /// a built-in type is used as shipped, which is what [`Self::list`] shows.
    pub fn choose(&self, id: &str) -> Result<Option<ChosenWorkType>, String> {
        Ok(self.find(id)?.chosen(AT_START))
    }

    /// The switch of a running session to the type `id`. Fails as
    /// [`Self::choose`] does.
    pub fn switch_to(&self, id: &str) -> Result<WorkTypeSwitch, String> {
        Ok(self.find(id)?.switched())
    }

    fn find(&self, id: &str) -> Result<WorkType, String> {
        let WorkTypeList { types, problem } = self.list();
        match (types.into_iter().find(|t| t.id == id), problem) {
            (Some(found), _) => Ok(found),
            (None, Some(problem)) => Err(problem),
            (None, None) => Err("The chosen work type no longer exists. Choose another one.".into()),
        }
    }

    /// Save a type, as a new one when its id is empty. A built-in type is
    /// saved as the user's edited version. One that matches the original
    /// again is no longer an edit.
    pub fn save(&self, work_type: WorkType) -> Result<WorkType, String> {
        let mut work_type = work_type.checked()?;
        let _guard = FILE_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut saved = self.read_saved()?;
        if work_type.id.is_empty() {
            work_type.id = uuid::Uuid::new_v4().to_string();
            saved.push(work_type.clone());
        } else if let Some(shipped) = original(&work_type.id) {
            saved.retain(|t| t.id != work_type.id);
            work_type.built_in = true;
            if work_type == shipped {
                self.write_saved(&saved)?;
                return Ok(shipped);
            }
            work_type.edited = true;
            saved.push(work_type.clone());
        } else {
            let own = saved.iter_mut().find(|t| t.id == work_type.id).ok_or("This work type cannot be changed, because it was deleted.")?;
            *own = work_type.clone();
        }
        self.write_saved(&saved)?;
        Ok(work_type)
    }

    /// Delete one of the user's types, or the user's edited version of a
    /// built-in one, which brings the original back. Safe to repeat.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let _guard = FILE_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut saved = self.read_saved()?;
        let before = saved.len();
        saved.retain(|t| t.id != id);
        if saved.len() == before {
            return Ok(());
        }
        self.write_saved(&saved)
    }

    /// The user's types and edits. None when the file does not exist yet. A damaged
    /// file is an error, so a save never writes over it.
    fn read_saved(&self) -> Result<Vec<WorkType>, String> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("Could not read your work types from {}: {}", self.path.display(), e)),
        };
        serde_json::from_str(&text).map_err(|e| format!("Your work types in {} are damaged: {}", self.path.display(), e))
    }

    fn write_saved(&self, saved: &[WorkType]) -> Result<(), String> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
        }
        let text = serde_json::to_string_pretty(saved).map_err(|e| format!("Could not encode the work types: {}", e))?;
        crate::core::replace_via_temp(&self.path, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, WorkTypeStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkTypeStore::at(dir.path().join("agent-sessions").join("work-types.json"));
        (dir, store)
    }

    fn docs() -> WorkType {
        WorkType { name: " Docs ".into(), instructions: "Write plainly.".into(), effort: Some("low".into()), ..WorkType::default() }
    }

    #[test]
    fn built_in_types_are_valid_and_only_general_adds_nothing() {
        let types = built_in();
        for t in &types {
            assert!(t.built_in);
            assert!(t.clone().checked().is_ok(), "{}", t.name);
            assert_eq!(t.chosen(AT_START).is_none(), t.id == GENERAL, "{}", t.name);
        }
        let ids: std::collections::BTreeSet<_> = types.iter().map(|t| &t.id).collect();
        assert_eq!(ids.len(), types.len());
    }

    #[test]
    fn the_chosen_text_has_the_header_the_instructions_and_the_guide() {
        let (_dir, store) = store();
        let small = store.choose("small-task").unwrap().unwrap().instructions;
        assert!(small.starts_with("## Work type: Small task\n\n"));
        assert!(small.contains("Start work without sending a plan."));
        assert!(!small.contains("Choosing sub-agent models"));
        let feature = store.choose("new-feature").unwrap().unwrap().instructions;
        assert!(feature.trim_end().ends_with(SUBAGENT_GUIDE.trim()));
    }

    #[test]
    fn a_switch_sends_the_new_instructions_or_says_there_are_none() {
        let (_dir, store) = store();
        let small = store.switch_to("small-task").unwrap();
        let chosen = small.chosen.unwrap();
        assert_eq!(chosen.name, "Small task");
        assert!(!chosen.instructions.contains("when the session started"));
        assert!(small.message.starts_with("The user changed this session's work type to Small task."));
        assert!(small.message.ends_with(&chosen.instructions));

        let general = store.switch_to(GENERAL).unwrap();
        assert_eq!(general.chosen, None);
        assert!(general.message.contains("to General.") && general.message.contains("adds no instructions"));
        assert!(store.switch_to("gone").is_err());
    }

    #[test]
    fn a_type_is_saved_changed_and_deleted() {
        let (_dir, store) = store();
        let saved = store.save(docs()).unwrap();
        assert_eq!(saved.name, "Docs");
        assert_eq!(store.list().types.last(), Some(&saved));

        let changed = store.save(WorkType { name: "Documents".into(), ..saved.clone() }).unwrap();
        assert_eq!(changed.id, saved.id);
        assert_eq!(store.choose(&saved.id).unwrap().unwrap().name, "Documents");

        store.delete(&saved.id).unwrap();
        store.delete(&saved.id).unwrap();
        assert_eq!(store.list().types, built_in());
        assert!(store.choose(&saved.id).unwrap_err().contains("no longer exists"));
        assert!(store.save(changed).is_err(), "a late save must not bring a deleted type back");
    }

    #[test]
    fn an_edited_built_in_type_keeps_its_place_and_is_used_until_it_is_restored() {
        let (_dir, store) = store();
        let own = store.save(docs()).unwrap();
        for (at, shipped) in built_in().into_iter().enumerate() {
            let sent = WorkType { name: "Changed".into(), instructions: "Do it my way.".into(), ..shipped.clone() };
            let edited = store.save(sent).unwrap();
            assert!(edited.built_in && edited.edited);
            let types = store.list().types;
            assert_eq!(types.len(), built_in().len() + 1);
            assert_eq!(types[at], edited);
            let chosen = store.choose(&shipped.id).unwrap().unwrap();
            assert_eq!(chosen.name, "Changed");
            assert!(chosen.instructions.contains("Do it my way."));

            store.delete(&shipped.id).unwrap();
            store.delete(&shipped.id).unwrap();
            assert_eq!(store.list().types[at], shipped);
        }
        assert_eq!(store.list().types.last(), Some(&own));
    }

    #[test]
    fn a_built_in_type_saved_as_it_was_shipped_is_not_an_edit() {
        let (_dir, store) = store();
        let shipped = built_in().remove(1);
        store.save(WorkType { effort: None, ..shipped.clone() }).unwrap();
        assert!(store.list().types[1].edited);
        assert_eq!(store.save(shipped).unwrap(), built_in()[1]);
        assert_eq!(store.list().types, built_in());
    }

    #[test]
    fn the_marks_cannot_be_set() {
        let (_dir, store) = store();
        let sent: WorkType = serde_json::from_str(r#"{"id":"","name":"Mine","builtIn":true,"edited":true}"#).unwrap();
        let saved = store.save(sent).unwrap();
        assert!(!saved.built_in && !saved.edited);
    }

    #[test]
    fn bad_values_are_refused() {
        let (_dir, store) = store();
        assert!(store.save(WorkType { name: "  ".into(), ..docs() }).is_err());
        assert!(store.save(WorkType { name: "a\nb".into(), ..docs() }).is_err());
        assert!(store.save(WorkType { effort: Some("extreme".into()), ..docs() }).is_err());
        assert!(store.save(WorkType { instructions: "x".repeat(MAX_INSTRUCTIONS_CHARS + 1), ..docs() }).is_err());
        assert_eq!(store.list().types, built_in());
    }

    #[test]
    fn a_damaged_file_keeps_the_built_in_types_and_is_never_written_over() {
        let (_dir, store) = store();
        fs::create_dir_all(store.path.parent().unwrap()).unwrap();
        fs::write(&store.path, "not json").unwrap();
        let list = store.list();
        assert_eq!(list.types, built_in());
        assert!(list.problem.unwrap().contains("damaged"));
        assert!(store.choose("small-task").unwrap().is_some());
        assert!(store.choose("mine").unwrap_err().contains("damaged"));
        assert!(store.save(docs()).is_err());
        assert!(store.save(built_in().remove(1)).is_err());
        assert!(store.delete("small-task").is_err());
        assert_eq!(fs::read_to_string(&store.path).unwrap(), "not json");
    }
}
