import { invoke } from "@tauri-apps/api/core";

/** One row of a project's script list. Mirrors `ScriptEntry` in `plugins/scripts/types.rs`. */
export interface ScriptEntry {
  /** Saved by the user, or found in one of the project's files. */
  origin: "saved" | "found";
  /** The saved script's id. Null for a found one. */
  id: string | null;
  /** The saved name, the name in the project's file, or the command. */
  name: string;
  /** The whole command line, as the terminal runs it. */
  command: string;
  /** What the project's file says the command runs. Shown only. */
  detail: string | null;
  /** The project file a found script comes from, such as `Makefile`. */
  file: string | null;
  /** The folder it runs in, relative to the project. Empty for the project folder. */
  subdirectory: string;
  /** The absolute folder it runs in. */
  folder: string;
}

/** A project's scripts, read in one folder. */
export interface ScriptList {
  /** Saved scripts first, then found ones by file. */
  scripts: ScriptEntry[];
  /** Found scripts the user hid. */
  hidden: ScriptEntry[];
  /** Why a project file could not be read, and which saved scripts have a folder that leads out of the project. */
  problems: string[];
}

/** What the form saves. A blank `id` adds a script. */
export interface ScriptDraft {
  id: string;
  name: string;
  command: string;
  subdirectory: string;
}

/** The scripts of `project`, read in `folder`, or in the project folder when null. */
export function listProjectScripts(project: string, folder: string | null): Promise<ScriptList> {
  return invoke<ScriptList>("list_project_scripts", { project, folder });
}

/** Rejects with the reason when a script must not run in `subdirectory` of `folder`, or of the project folder when null. */
export async function checkProjectScriptFolder(project: string, folder: string | null, subdirectory: string): Promise<void> {
  await invoke("check_project_script_folder", { project, folder, subdirectory });
}

/** Save the user's own script. Rejects with the reason when it cannot be saved. */
export async function saveProjectScript(project: string, script: ScriptDraft): Promise<void> {
  await invoke("save_project_script", { project, script });
}

/** Delete a saved script. */
export function deleteProjectScript(project: string, id: string): Promise<void> {
  return invoke<void>("delete_project_script", { project, id });
}

/** Hide the found script that runs `command`, or show it again. */
export function setProjectScriptHidden(project: string, command: string, hidden: boolean): Promise<void> {
  return invoke<void>("set_project_script_hidden", { project, command, hidden });
}

/** A key for a row, unique in its list. */
export function scriptKey(script: ScriptEntry): string {
  return script.id ?? `found:${script.command}`;
}

/** The scripts under one heading: the user's own, or one project file's. */
export interface ScriptGroup {
  title: string;
  scripts: ScriptEntry[];
}

/** The heading of the user's own scripts. */
export const SAVED_GROUP = "Saved";

/** `scripts` under one heading per source, in list order. */
export function groupScripts(scripts: readonly ScriptEntry[]): ScriptGroup[] {
  const groups = new Map<string, ScriptEntry[]>();
  for (const script of scripts) {
    const title = script.origin === "saved" ? SAVED_GROUP : script.file ?? "Other";
    groups.set(title, [...(groups.get(title) ?? []), script]);
  }
  return [...groups].map(([title, entries]) => ({ title, scripts: entries }));
}

/** Asks the agent to run `script`. For the message box; nothing is sent. */
export function scriptInstruction(script: ScriptEntry): string {
  const where = script.subdirectory === "" ? "" : ` in ${script.subdirectory}`;
  return `Run \`${script.command}\`${where} and tell me the result.`;
}
