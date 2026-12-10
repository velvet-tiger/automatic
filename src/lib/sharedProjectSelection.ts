/**
 * The project the Projects and Workspace sections share. Each section
 * selects the project last picked in the other one when the user switches
 * over. Clearing a selection is not shared.
 */

/** A project picked in one section, and the section that picked it. */
export interface PickedProject {
  key: string;
  from: "projects" | "sessions";
}

/**
 * The project the Projects page opens when the user comes back to it: the
 * one last picked in Workspace if that is the newest pick, otherwise the
 * page's own last project (null when it was showing its list).
 */
export function projectToReopen(lastPicked: PickedProject | null, projectsPageKey: string | null): string | null {
  return lastPicked?.from === "sessions" ? lastPicked.key : projectsPageKey;
}

/** The project the Workspace should select, or null when its own last pick is newer. */
export function projectForWorkspace(lastPicked: PickedProject | null): string | null {
  return lastPicked?.from === "projects" ? lastPicked.key : null;
}
