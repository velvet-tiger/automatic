/**
 * The Next Step bar's logic: the backend's reply, checked, and the buttons
 * for each state. Pure, so tests reach it without the app.
 *
 * Buttons that need judgement (commit, merge, review, deleting a worktree)
 * send a message to the agent, so the project's own rules about checks and
 * conflicts still apply. Only steps with one safe outcome run in the app.
 * Every button is optional: none runs from the message box.
 */

/** Where the session's work stands, as `agent_session_next_step` reports it. */
export type NextStepState = "uncommitted" | "unmerged" | "merged" | "untouched" | "finished" | "clean" | "none";

export interface NextStep {
  state: NextStepState;
  /** The folder the state was read in. */
  folder: string;
  /** `folder` is a worktree, not the session folder. */
  inWorktree: boolean;
  branch: string | null;
  /** The branch work merges into. */
  mainBranch: string | null;
  uncommittedFiles: number;
  /** Commits on `branch` that `mainBranch` does not have. */
  aheadOfMain: number | null;
  /** The start of the HEAD commit's hash. */
  head: string | null;
}

export type NextStepAction =
  /** Sends `message` to the agent. */
  | { id: string; label: string; kind: "send"; message: string }
  /** Puts the cursor in the message box. */
  | { id: string; label: string; kind: "rework" }
  /** Archives the chat. */
  | { id: string; label: string; kind: "archive" };

export interface NextStepActions {
  /** The buttons, most likely first. */
  actions: NextStepAction[];
  /**
   * Show one muted line with small links instead of the bar, for a state
   * that needs nothing from the user.
   */
  quiet: boolean;
}

/** What the Rework button puts in the message box. */
export const REWORK_PREFIX = "Change: ";

const STATES: readonly NextStepState[] = [
  "uncommitted",
  "unmerged",
  "merged",
  "untouched",
  "finished",
  "clean",
  "none",
];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function stringOrNull(value: unknown, field: string): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "string") throw new Error(`The next step's ${field} is not text.`);
  return value;
}

function countOrNull(value: unknown, field: string): number | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw new Error(`The next step's ${field} is not a count.`);
  }
  return value;
}

/** `agent_session_next_step`'s reply, checked. Throws with what was wrong. */
export function parseNextStep(value: unknown): NextStep {
  if (!isRecord(value)) throw new Error("The next step reply is not an object.");
  const state = value.state;
  if (typeof state !== "string" || !STATES.includes(state as NextStepState)) {
    throw new Error("The next step reply has no known state.");
  }
  if (typeof value.folder !== "string" || typeof value.inWorktree !== "boolean") {
    throw new Error("The next step reply has no folder.");
  }
  return {
    state: state as NextStepState,
    folder: value.folder,
    inWorktree: value.inWorktree,
    branch: stringOrNull(value.branch, "branch"),
    mainBranch: stringOrNull(value.mainBranch, "main branch"),
    uncommittedFiles: countOrNull(value.uncommittedFiles, "uncommitted file count") ?? 0,
    aheadOfMain: countOrNull(value.aheadOfMain, "commit count"),
    head: stringOrNull(value.head, "commit"),
  };
}

/** `folder` relative to `sessionFolder` when it is inside it, for display. */
export function displayFolder(folder: string, sessionFolder: string): string {
  const base = sessionFolder.replace(/\/+$/, "");
  return folder.startsWith(`${base}/`) ? folder.slice(base.length + 1) : folder;
}

function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

/** Where the work is, for a message to the agent. */
function where(step: NextStep): string {
  return step.inWorktree ? `the worktree ${step.folder}` : "this project";
}

const REWORK: NextStepAction = { id: "rework", label: "Rework", kind: "rework" };
const ARCHIVE: NextStepAction = { id: "archive", label: "Archive chat", kind: "archive" };

/** The message that asks the agent to delete `step`'s worktree. */
function deleteWorktreeMessage(step: NextStep, branch: string, reason: string): string {
  return (
    `${reason} Delete the worktree ${step.folder} and the branch ${branch}. ` +
    "First check that the worktree has no uncommitted or untracked files."
  );
}

/**
 * The buttons for `step`, most likely first. `null` for a state that shows
 * no bar.
 */
export function nextStepActions(step: NextStep): NextStepActions | null {
  const branch = step.branch ?? "the current branch";
  const main = step.mainBranch ?? "main";
  switch (step.state) {
    case "uncommitted":
      return {
        quiet: false,
        actions: [
          {
            id: "commit",
            label: "Commit",
            kind: "send",
            message: `Commit the changes in ${where(step)} on ${branch}. Run the project's checks first.`,
          },
          {
            id: "review",
            label: "Review",
            kind: "send",
            message: `Review the uncommitted changes in ${where(step)} for correctness before we commit.`,
          },
          REWORK,
        ],
      };
    case "unmerged":
      return {
        quiet: false,
        actions: [
          {
            id: "merge",
            label: `Merge to ${main}`,
            kind: "send",
            message:
              `Merge ${branch} into ${main} and run the project's checks on ${main}.` +
              (step.inWorktree ? ` Then delete the worktree ${step.folder} and the branch ${branch}.` : ""),
          },
          {
            id: "review",
            label: "Review",
            kind: "send",
            message: `Review the changes on ${branch} that are not in ${main} for correctness.`,
          },
          REWORK,
        ],
      };
    case "merged":
      return {
        quiet: false,
        actions: [
          {
            id: "deleteWorktree",
            label: "Delete worktree",
            kind: "send",
            message: deleteWorktreeMessage(step, branch, `${branch} is merged into ${main}.`),
          },
          ARCHIVE,
        ],
      };
    case "untouched":
      return {
        quiet: true,
        actions: [
          {
            id: "deleteWorktree",
            label: "Delete",
            kind: "send",
            message: deleteWorktreeMessage(step, branch, "The worktree has no changes."),
          },
        ],
      };
    case "finished":
      return { quiet: true, actions: [{ id: "archive", label: "Archive", kind: "archive" }] };
    case "clean":
      return { quiet: false, actions: [ARCHIVE] };
    case "none":
      return null;
  }
}

/** The bar's header: what git says about the work. */
export function nextStepSummary(step: NextStep, sessionFolder: string): string {
  const parts: string[] = [];
  const main = step.mainBranch ?? "main";
  switch (step.state) {
    case "uncommitted":
      parts.push(`${plural(step.uncommittedFiles, "file")} not committed`);
      break;
    case "unmerged":
      parts.push(`${plural(step.aheadOfMain ?? 0, "commit")} not in ${main}`);
      break;
    case "merged":
      parts.push(`Merged into ${main}`);
      break;
    case "untouched":
      return "This worktree has not changed and can be deleted at any time.";
    case "finished":
      return "This session's worktree has been removed. The chat can be archived.";
    case "clean":
      parts.push("Nothing to commit");
      break;
    case "none":
      return "";
  }
  if (step.branch) parts.push(step.head ? `${step.head} on ${step.branch}` : step.branch);
  if (step.inWorktree) parts.push(`worktree ${displayFolder(step.folder, sessionFolder)}`);
  return parts.join(" · ");
}
