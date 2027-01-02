/**
 * The Next Step bar's logic: the backend's reply, checked, and the buttons
 * for each state. Pure, so tests reach it without the app.
 *
 * Buttons that need judgement (commit, merge, explain, deleting a
 * worktree) send a message to the agent, so the project's own rules about
 * checks and conflicts still apply. Only steps with one safe outcome run in
 * the app. Every button is optional: none runs from the message box.
 *
 * Files that were already uncommitted when the session started, and that
 * the session has not changed, are not the session's work. The bar does
 * not count them, and the messages tell the agent to leave them alone.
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
  /** Uncommitted files that are the session's work. */
  uncommittedFiles: number;
  /**
   * Uncommitted files that were already uncommitted when the session
   * started and that the session has not changed, relative to `folder`.
   */
  beforeSessionFiles: string[];
  /** Commits on `branch` that `mainBranch` does not have. */
  aheadOfMain: number | null;
  /**
   * Commits made since the session started, in the session folder. Null in
   * a worktree, and when the starting commit is unknown.
   */
  sessionCommits: number | null;
  /** The start of the HEAD commit's hash. */
  head: string | null;
  /**
   * For a session that works on several repositories, each one's own step.
   * The fields above then sum them up. Missing for any other session.
   */
  repositories?: RepositoryStep[];
  /**
   * For such a session in the project folder, the `beforeSessionFiles` of
   * each repository it left alone. Those are not in `repositories`.
   */
  leftAlone?: Readonly<Record<string, string[]>>;
}

/** The next step of one repository of a session. */
export interface RepositoryStep extends Omit<NextStep, "repositories" | "leftAlone"> {
  name: string;
  /** Git could not be read there, so the step says nothing, not even which files are from before the session. */
  unread?: boolean;
}

/** A button that sends `message` to the agent. */
export interface NextStepSend {
  id: string;
  label: string;
  kind: "send";
  message: string;
  /**
   * Other ways to do the same step, shown in a menu beside the button. The
   * button itself runs the first of them.
   */
  choices?: NextStepChoice[];
}

/** One entry in a button's menu: a message to the agent, Automatic's own commit box, or its merge queue. */
export type NextStepChoice = NextStepSend | NextStepGit | NextStepQueue;

/**
 * A button that opens Automatic's own commit box or merge preview, while
 * the Git plugin is on. `ask` is the message the button sends otherwise,
 * offered there as "Ask the agent instead".
 */
export interface NextStepGit {
  id: string;
  label: string;
  kind: "commitBox" | "mergePreview";
  ask: NextStepSend;
  /** Other ways to do the same step, in a menu beside the button. */
  choices?: NextStepChoice[];
}

/** A button that adds the session to the project's merge queue. See `mergeQueue.ts`. */
export interface NextStepQueue {
  id: string;
  label: string;
  kind: "mergeQueue";
  /** Archive the chat once its branch is merged. */
  archiveAfter: boolean;
  /** Other ways to do the same step, in a menu beside the button. */
  choices?: NextStepQueue[];
}

export type NextStepAction =
  | NextStepSend
  | NextStepGit
  | NextStepQueue
  /** Archives the chat. */
  | { id: string; label: string; kind: "archive" }
  /** Archives the chat once the merge queue has merged its branch. */
  | { id: string; label: string; kind: "archiveWhenDone" };

export interface NextStepActions {
  /** The buttons, most likely first. */
  actions: NextStepAction[];
  /**
   * Show one muted line with small links instead of the bar, for a state
   * that needs nothing from the user.
   */
  quiet: boolean;
}

/** The bar's header, split so the file count can be a link to the Changes panel. */
export interface NextStepSummary {
  /** The file count, such as "2 files". Null when the header has none. */
  files: string | null;
  /** The rest of the header, after `files` when there is one. */
  text: string;
  /** Where the work is, for the states that name it. Shown after `text`. */
  detail: NextStepDetail | null;
  /** Done, still to do, or nothing either way. Colours the bar. */
  tone: NextStepTone;
}

/** The commit, branch and worktree a header names. */
export interface NextStepDetail {
  /** The start of the HEAD commit's hash. */
  head: string | null;
  branch: string | null;
  /** The worktree, relative to the session folder when inside it. Null outside a worktree. */
  worktree: string | null;
}

export type NextStepTone = "done" | "pending" | "idle";

/** The whole header as one line of plain text, such as "Merged into main · 50a2b9ea on fix/x · worktree wt". */
export function summaryLine(summary: NextStepSummary): string {
  const parts = [`${summary.files ?? ""}${summary.text}`];
  const detail = summary.detail;
  if (detail?.branch) parts.push(detail.head ? `${detail.head} on ${detail.branch}` : detail.branch);
  if (detail?.worktree) parts.push(`worktree ${detail.worktree}`);
  return parts.join(" · ");
}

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

function pathList(value: unknown): string[] {
  if (value === null || value === undefined) return [];
  if (!Array.isArray(value) || !value.every((path) => typeof path === "string")) {
    throw new Error("The next step's list of files from before the session is not a list of paths.");
  }
  return value;
}

/** `agent_session_next_step`'s reply, checked. Throws with what was wrong. */
export function parseNextStep(value: unknown): NextStep {
  const step = parseOneStep(value);
  const repositories = isRecord(value) ? value.repositories : undefined;
  const leftAlone = parseLeftAlone(value);
  if (repositories === undefined) return { ...step, ...leftAlone };
  if (!Array.isArray(repositories)) throw new Error("The next step's repositories are not a list.");
  return {
    ...step,
    repositories: repositories.map((entry: unknown) => {
      if (!isRecord(entry) || typeof entry.name !== "string") throw new Error("A repository in the next step has no name.");
      return { name: entry.name, ...(entry.unread === true ? { unread: true } : {}), ...parseOneStep(entry) };
    }),
    ...leftAlone,
  };
}

/** The files from before the session in repository `name`, or null while they are not known. */
export function beforeSessionIn(step: NextStep | null, name: string): readonly string[] | null {
  const found = step?.repositories?.find((r) => r.name === name);
  if (found !== undefined) return found.unread === true ? null : found.beforeSessionFiles;
  return step?.leftAlone?.[name] ?? null;
}

/** The files from before the session in each repository it left alone. */
function parseLeftAlone(value: unknown): Pick<NextStep, "leftAlone"> {
  const found = isRecord(value) ? value.leftAlone : undefined;
  if (found === undefined) return {};
  if (!isRecord(found)) throw new Error("The next step's untouched repositories are not a list by name.");
  return { leftAlone: Object.fromEntries(Object.entries(found).map(([name, files]) => [name, pathList(files)])) };
}

function parseOneStep(value: unknown): NextStep {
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
    beforeSessionFiles: pathList(value.beforeSessionFiles),
    aheadOfMain: countOrNull(value.aheadOfMain, "commit count"),
    sessionCommits: countOrNull(value.sessionCommits, "session commit count"),
    head: stringOrNull(value.head, "commit"),
  };
}

/**
 * `step` once `branch` is merged into `into`, without reading git: the
 * branch has nothing left to merge. Uncommitted files are still to commit.
 * The same object when the merge is not of `step`'s branch into its main
 * branch, or `step` had nothing to merge. Mirrors `classify` in the backend.
 */
export function stepAfterMerge(step: NextStep, branch: string, into: string): NextStep {
  if (step.branch !== branch || step.mainBranch !== into) return step;
  if (step.state === "uncommitted") return { ...step, aheadOfMain: 0 };
  if (step.state !== "unmerged") return step;
  return { ...step, state: step.inWorktree ? "merged" : "clean", aheadOfMain: 0 };
}

/** `folder` relative to `sessionFolder` when it is inside it, for display. */
export function displayFolder(folder: string, sessionFolder: string): string {
  const base = sessionFolder.replace(/\/+$/, "");
  return folder.startsWith(`${base}/`) ? folder.slice(base.length + 1) : folder;
}

/**
 * A folder short enough for one line: its last two parts after "…/" when
 * it has more. The bar shows the full folder on hover.
 */
export function shortFolder(folder: string): string {
  const parts = folder.split("/").filter((part) => part !== "");
  return parts.length > 2 ? `…/${parts.slice(-2).join("/")}` : folder;
}

function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

/** Where the work is, for a message to the agent. */
function where(step: NextStep): string {
  return step.inWorktree ? `the worktree ${step.folder}` : "this project";
}

/** Files named in a message before the rest are counted. */
const NAMED_FILES = 20;

/**
 * Characters escaped in a quoted path beyond what JSON escapes: the
 * backtick, which would end the code span, and characters that break or
 * reorder a line (DEL, C1 controls, line and paragraph separators, and
 * bidirectional controls).
 */
const UNSAFE_IN_PATH = /[`\u007f-\u009f\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g;

/**
 * `path` as one quoted data item: a JSON string in a code span. File names
 * come from the repository and can hold any text, so each one is quoted
 * and escaped. It then cannot end the list or read as an instruction.
 */
export function quotePath(path: string): string {
  const json = JSON.stringify(path).replace(UNSAFE_IN_PATH, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
  return `\`${json}\``;
}

/** `paths`, each quoted, cut short after NAMED_FILES. */
export function fileList(paths: string[]): string {
  const named = paths.slice(0, NAMED_FILES).map(quotePath).join(", ");
  const more = paths.length - NAMED_FILES;
  return more > 0 ? `${named}, and ${plural(more, "more file")}` : named;
}

/**
 * The sentence that lists the files from before the session as data.
 * `intro` says what to do with them. Empty when there are none.
 */
function pathsToLeave(step: NextStep, intro: string): string {
  if (step.beforeSessionFiles.length === 0) return "";
  return (
    ` ${intro} They were already uncommitted when the session started. ` +
    `Each is a JSON string: ${fileList(step.beforeSessionFiles)}.`
  );
}

/** Whether `step` is clean on the main branch after the session made commits there. */
function doneOnMain(step: NextStep): boolean {
  return (
    step.state === "clean" &&
    (step.sessionCommits ?? 0) > 0 &&
    step.branch !== null &&
    step.branch === step.mainBranch
  );
}

/**
 * Archive is offered in every state with a bar, whatever the branch. Work
 * merged into a branch other than the main one, or kept on purpose, must not
 * block it. Archiving keeps a worktree that has changes and a branch that is
 * not merged, so nothing is lost.
 */
const ARCHIVE: NextStepAction = { id: "archive", label: "Archive chat", kind: "archive" };

/** Archive as a small link in a quiet note. */
const QUIET_ARCHIVE: NextStepAction = { id: "archive", label: "Archive", kind: "archive" };

/** The message that asks the agent to delete `step`'s worktree. */
function deleteWorktreeMessage(step: NextStep, branch: string, reason: string): string {
  return (
    `${reason} Delete the worktree ${step.folder} and the branch ${branch}. ` +
    "First check that the worktree has no uncommitted or untracked files."
  );
}

/**
 * The Merge button for an unmerged branch. It merges with a merge commit,
 * and its menu also offers a squash merge.
 */
function mergeAction(step: NextStep, branch: string, main: string): NextStepSend {
  const cleanUp = step.inWorktree ? ` Then delete the worktree ${step.folder} and the branch ${branch}.` : "";
  const merge = mergeRequest(step);
  const squash: NextStepSend = {
    id: "squash",
    label: "Squash and merge",
    kind: "send",
    message:
      `Squash-merge ${branch} into ${main} as one commit, with a message that sums up the branch's commits.` +
      (step.inWorktree
        ? `${cleanUp} Git will not see a squashed branch as merged, so confirm that ${main} has its changes before you force-delete it.`
        : ""),
  };
  return { ...merge, label: `Merge to ${main}`, choices: [merge, squash] };
}

/**
 * The plain "Merge" request to the agent for `step`'s branch, with a merge
 * commit. The Next Step bar, the rail and the chat's git cards all send it.
 */
export function mergeRequest(step: NextStep): NextStepSend {
  if (repositoriesOf(step).length > 0) return mergeEachRequest(withCommits(repositoriesOf(step)));
  const branch = step.branch ?? "the current branch";
  const main = step.mainBranch ?? "main";
  const cleanUp = step.inWorktree ? ` Then delete the worktree ${step.folder} and the branch ${branch}.` : "";
  return {
    id: "merge",
    label: "Merge",
    kind: "send",
    message: `Merge ${branch} into ${main}.${cleanUp}`,
  };
}

/** The repositories of `step`, when the session works on several. */
function repositoriesOf(step: NextStep): RepositoryStep[] {
  return step.repositories ?? [];
}

/**
 * The repositories in `steps` as a list for a message to the agent: each
 * one's folder and branch, and the branch it merges into. Names come from
 * the project folder, so they are quoted as data.
 */
function repositoryList(steps: readonly RepositoryStep[]): string {
  return steps
    .map((r) => {
      const into = r.mainBranch !== null && r.mainBranch !== r.branch ? `, main branch ${quotePath(r.mainBranch)}` : "";
      return `\n- ${quotePath(r.name)}: folder ${quotePath(r.folder)}, branch ${quotePath(r.branch ?? "none")}${into}`;
    })
    .join("");
}

/** The repositories in `steps` with uncommitted work, or with commits to merge. */
const withChanges = (steps: readonly RepositoryStep[]) => steps.filter((r) => r.state === "uncommitted");
const withCommits = (steps: readonly RepositoryStep[]) =>
  steps.filter((r) => r.state === "unmerged" || (r.state === "uncommitted" && (r.aheadOfMain ?? 0) > 0));

/** Whether `step` has commits on a branch of its own that are not merged. Without them no press of Merge can change a task. */
export function hasCommitsToMerge(step: NextStep): boolean {
  const steps: readonly Omit<NextStep, "repositories" | "leftAlone">[] = repositoriesOf(step).length > 0 ? withCommits(repositoriesOf(step)) : [step];
  return steps.some(
    (r) => r.branch !== null && r.branch !== r.mainBranch && (r.state === "unmerged" || (r.state === "uncommitted" && (r.aheadOfMain ?? 0) > 0)),
  );
}

/** Whether the message of `action` asks the agent for a merge that Automatic can follow. A squash leaves no commit to look for. */
export function asksToMerge(action: Pick<NextStepSend, "id">): boolean {
  return action.id === "merge" || action.id === "commitMerge";
}

/** The files from before the session in each of `steps`, for the agent to leave alone. */
function repositoryFilesToLeave(steps: readonly RepositoryStep[]): string {
  return steps
    .filter((r) => r.beforeSessionFiles.length > 0)
    .map((r) => `\n${pathsToLeave(r, `In ${quotePath(r.name)}, leave these file paths untouched.`).trim()}`)
    .join("");
}

/** The opening of a commit message over several repositories. */
function commitEachText(steps: readonly RepositoryStep[]): string {
  return (
    "Commit this session's changes in each of these repositories, with a commit of its own in each. " +
    `Commit only the files this session changed, and leave any other uncommitted files alone.${repositoryList(steps)}`
  );
}

/** What every merge over several repositories asks for. */
const MERGE_EACH =
  "Before you merge anything, check that every one of them can merge without conflicts. If one cannot, merge none and tell me why. " +
  "Keep the worktrees and the branches: archiving this chat removes them.";

function mergeEachRequest(steps: readonly RepositoryStep[]): NextStepSend {
  return {
    id: "merge",
    label: "Merge",
    kind: "send",
    message: `Merge this session's branch into the main branch in each of these repositories. ${MERGE_EACH}${repositoryList(steps)}`,
  };
}

/** The buttons for a session that works on several repositories. Archiving removes its worktrees, so there is no button to delete them. */
function repositoriesActions(step: NextStep): NextStepActions | null {
  const steps = repositoriesOf(step);
  const explain = (what: string, before: string, list: readonly RepositoryStep[]): NextStepSend => ({
    id: "explain",
    label: "Explain changes",
    kind: "send",
    message:
      `Explain what ${what} in each of these repositories do and why, in plain words, and how they fit together. ` +
      `Say what I should check before I ${before}. Do not change any files.${repositoryList(list)}`,
  });
  switch (step.state) {
    case "uncommitted": {
      const changed = withChanges(steps);
      const commit = commitRequest(step);
      const branched = changed.every((r) => r.branch !== null && r.branch !== r.mainBranch);
      const leave = repositoryFilesToLeave(changed);
      const commitAndMerge: NextStepSend = {
        id: "commitMerge",
        label: "Commit and merge",
        kind: "send",
        message: `${commitEachText(changed)}\n\nThen merge the branch into the main branch in every repository of this session that has commits to merge. ${MERGE_EACH}${leave}`,
      };
      const commitAndPr: NextStepSend = {
        id: "commitPr",
        label: "Commit and open PRs",
        kind: "send",
        message:
          `${commitEachText(changed)}\n\nThen push each branch and open one pull request per repository into its main branch, ` +
          "with a title and description that sum up the branch's commits. Link the pull requests to each other. " +
          `If a repository has no remote, or you cannot open a pull request, stop after its commit and tell me why.${leave}`,
      };
      return {
        quiet: false,
        actions: [
          branched ? { ...commit, choices: [commit, commitAndMerge, commitAndPr] } : commit,
          explain("this session's uncommitted changes", "commit", changed),
          ARCHIVE,
        ],
      };
    }
    case "unmerged": {
      const ahead = withCommits(steps);
      return {
        quiet: false,
        actions: [{ ...mergeEachRequest(ahead), label: `Merge to ${step.mainBranch ?? "main branches"}` }, explain("the commits that are not merged yet", "merge", ahead), ARCHIVE],
      };
    }
    case "merged":
    case "clean":
      return { quiet: false, actions: [ARCHIVE] };
    case "untouched":
    case "finished":
      return { quiet: true, actions: [QUIET_ARCHIVE] };
    case "none":
      return null;
  }
}

/** What one repository's line in the bar says after its name, such as "2 files not committed". */
export function repositoryStepText(step: RepositoryStep): string {
  if (step.state === "none") return "Automatic cannot tell where its work stands";
  if (step.state === "untouched") return "No changes";
  if (step.state === "finished") return "Worktree removed";
  const { files, text } = nextStepSummary(step, step.folder);
  return `${files ?? ""}${text}`;
}

/** The opening of every commit message: commit the session's own files, after the checks. */
function commitFirstText(step: NextStep, branch: string): string {
  return (
    `Commit this session's changes in ${where(step)} on ${branch}. ` +
    "Commit only the files this session changed, and leave any other uncommitted files alone."
  );
}

/**
 * The plain "Commit" request to the agent for `step`'s folder and branch,
 * naming the files from before the session to leave alone. The Next Step
 * bar, the rail and the chat's git cards all send it.
 */
export function commitRequest(step: NextStep): NextStepSend {
  if (repositoriesOf(step).length > 0) {
    const changed = withChanges(repositoriesOf(step));
    return { id: "commit", label: "Commit", kind: "send", message: commitEachText(changed) + repositoryFilesToLeave(changed) };
  }
  const message = commitFirstText(step, step.branch ?? "the current branch") + pathsToLeave(step, "Leave these file paths untouched.");
  return { id: "commit", label: "Commit", kind: "send", message };
}

/**
 * The Commit button for uncommitted work. On a branch other than the main
 * one, its menu also offers to commit and merge, or to commit and open a
 * pull request. On the main branch, or an unknown branch, it is a plain
 * button, because there is nothing to merge into.
 */
function commitAction(step: NextStep, branch: string, main: string): NextStepSend {
  const commitFirst = commitFirstText(step, branch);
  const leave = pathsToLeave(step, "Leave these file paths untouched.");
  const commit = commitRequest(step);
  if (step.branch === null || step.branch === step.mainBranch) return commit;

  // Files from before the session stay uncommitted, so deleting the
  // worktree unchecked would lose them.
  const cleanUp = step.inWorktree
    ? ` Then delete the worktree ${step.folder} and the branch ${branch}. ` +
      "First check that the worktree has no uncommitted or untracked files. " +
      "If it has any, keep the worktree and the branch, and tell me which files are left."
    : "";
  const commitAndMerge: NextStepSend = {
    id: "commitMerge",
    label: `Commit and merge to ${main}`,
    kind: "send",
    message: `${commitFirst} Then merge ${branch} into ${main}.${cleanUp}${leave}`,
  };
  const commitAndPr: NextStepSend = {
    id: "commitPr",
    label: "Commit and open PR",
    kind: "send",
    message:
      `${commitFirst} Then push ${branch} and open a pull request from ${branch} into ${main}, ` +
      "with a title and description that sum up the branch's commits. " +
      `If the repository has no remote, or you cannot open a pull request, stop after the commit and tell me why.${leave}`,
  };
  return { ...commit, choices: [commit, commitAndMerge, commitAndPr] };
}

/**
 * The buttons for `step`, most likely first. `null` for a state that shows
 * no bar.
 */
export function nextStepActions(step: NextStep): NextStepActions | null {
  if (repositoriesOf(step).length > 0) return repositoriesActions(step);
  const branch = step.branch ?? "the current branch";
  const main = step.mainBranch ?? "main";
  switch (step.state) {
    case "uncommitted":
      return {
        quiet: false,
        actions: [
          commitAction(step, branch, main),
          {
            id: "explain",
            label: "Explain changes",
            kind: "send",
            message:
              "Explain what this session's uncommitted changes do and why, in plain words. " +
              "Say what I should check before I commit. Do not change any files." +
              pathsToLeave(step, "Leave these file paths out of the explanation."),
          },
          ARCHIVE,
        ],
      };
    case "unmerged":
      return {
        quiet: false,
        actions: [
          mergeAction(step, branch, main),
          {
            id: "explain",
            label: "Explain changes",
            kind: "send",
            message:
              `Explain what the commits on ${branch} that are not in ${main} do and why, in plain words. ` +
              "Say what I should check before I merge. Do not change any files.",
          },
          ARCHIVE,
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
          QUIET_ARCHIVE,
        ],
      };
    case "finished":
      return { quiet: true, actions: [QUIET_ARCHIVE] };
    case "clean":
      return { quiet: doneOnMain(step), actions: [ARCHIVE] };
    case "none":
      return null;
  }
}

/**
 * The bar's header: what git says about the session's work. Uncommitted and
 * unmerged work, and work done on the main branch, show counts only. The
 * other states name the commit and branch, and the worktree.
 */
export function nextStepSummary(step: NextStep, sessionFolder: string): NextStepSummary {
  const several = repositoriesOf(step).length > 0;
  const main = step.mainBranch ?? (several ? "their main branches" : "main");
  const plain = (tone: NextStepTone, text: string): NextStepSummary => ({ files: null, text, detail: null, tone });
  const named = (tone: NextStepTone, text: string): NextStepSummary => ({
    files: null,
    text,
    tone,
    detail: {
      head: step.head,
      branch: step.branch,
      worktree: step.inWorktree ? displayFolder(step.folder, sessionFolder) : null,
    },
  });
  switch (step.state) {
    case "uncommitted": {
      const ahead = step.aheadOfMain ?? 0;
      const unmerged = ahead > 0 && step.branch !== step.mainBranch ? ` · ${plural(ahead, "commit")} not in ${main}` : "";
      return { files: plural(step.uncommittedFiles, "file"), text: ` not committed${unmerged}`, detail: null, tone: "pending" };
    }
    case "unmerged":
      return plain("pending", `${plural(step.aheadOfMain ?? 0, "commit")} not in ${main}`);
    case "merged":
      return named("done", `Merged into ${main}`);
    case "untouched":
      return plain("idle", several ? "This session's worktrees have not changed." : "This worktree has not changed and can be deleted at any time.");
    case "finished":
      return plain("done", `This session's ${several ? "worktrees have" : "worktree has"} been removed. The chat can be archived.`);
    case "clean":
      if (doneOnMain(step)) return plain("done", `Done · ${plural(step.sessionCommits ?? 0, "commit")} in ${main}`);
      return named("idle", "Nothing to commit");
    case "none":
      return plain("idle", "");
  }
}

/**
 * Whether the session's direct git actions act on the folder `step` was
 * read in. They act on the worktree Automatic made for the session, else
 * the project folder. A worktree the agent made itself is neither, so its
 * buttons keep sending messages.
 */
export function directGitApplies(step: NextStep, sessionHasWorktree: boolean): boolean {
  return step.inWorktree === sessionHasWorktree;
}

/** The primary step a direct button replaces: what it sends, and the rest of its menu. */
function splitPrimary(action: NextStepSend): { ask: NextStepSend; choices: NextStepChoice[] | undefined } {
  const ask = primaryRequest(action);
  const rest = (action.choices ?? []).filter((c) => c.id !== action.id);
  return { ask, choices: rest.length > 0 ? rest : undefined };
}

/** What `action` itself sends to the agent, without its menu. */
function primaryRequest(action: NextStepSend): NextStepSend {
  const own = action.choices?.find((c): c is NextStepSend => c.id === action.id && c.kind === "send");
  return own ?? { ...action, choices: undefined };
}

/**
 * `actions` for the Git plugin. Commit still asks the agent, and its menu
 * gains "Commit manually…", which opens Automatic's own commit box. Merge
 * opens Automatic's merge preview, so its label gains "…" and matches the
 * chat card's and rail's "Merge to main…". Its other choices stay in the
 * menu for the agent. Every other button is unchanged, so each state
 * keeps one primary button. With `canMerge` false, Merge still asks the
 * agent, for a session with no worktrees of its own to merge.
 */
export function withDirectGit(actions: NextStepActions, canMerge = true): NextStepActions {
  return {
    ...actions,
    actions: actions.actions.map((action): NextStepAction => {
      if (action.kind !== "send") return action;
      if (action.id === "commit") return withManualCommit(action);
      if (action.id === "merge" && canMerge) return { id: action.id, label: `${action.label}…`, kind: "mergePreview", ...splitPrimary(action) };
      return action;
    }),
  };
}

/** The Commit button with "Commit manually…" second in its menu, after Commit itself. */
function withManualCommit(action: NextStepSend): NextStepSend {
  const ask = primaryRequest(action);
  const manual: NextStepGit = { id: "commitManually", label: "Commit manually…", kind: "commitBox", ask };
  const rest = (action.choices ?? []).filter((c) => c.id !== action.id);
  return { ...action, choices: [ask, manual, ...rest] };
}

/** Whether `action` is the Commit button with its menu, whichever choice it runs itself. */
export function isCommitMenu(action: NextStepAction): boolean {
  return "choices" in action && (action.choices ?? []).some((c) => c.id === "commit");
}

/**
 * `actions` with the Commit button running the menu entry with id
 * `choiceId`, the last one picked in the project. The menu stays the same.
 * Unchanged when nothing was picked, or when the menu does not offer it
 * now, such as a merge while on the main branch.
 */
export function withCommitChoice(actions: NextStepActions, choiceId: string | null): NextStepActions {
  return {
    ...actions,
    actions: actions.actions.map((action): NextStepAction => {
      if (!isCommitMenu(action) || !("choices" in action)) return action;
      const chosen = (action.choices as NextStepChoice[]).find((c) => c.id === choiceId);
      return chosen ? ({ ...chosen, choices: action.choices } as NextStepAction) : action;
    }),
  };
}

/**
 * Whether `actions` still offers a button or menu entry of `kind`, so a
 * commit box or merge preview it opened can stay open.
 */
export function offersKind(actions: NextStepActions, kind: NextStepGit["kind"]): boolean {
  return actions.actions.some((a) => a.kind === kind || ("choices" in a && (a.choices ?? []).some((c) => c.kind === kind)));
}
