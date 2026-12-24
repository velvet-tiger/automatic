import { uiText } from "../../../../lib/i18n";
import { useState } from "react";
import { AlertCircle } from "lucide-react";
import { useInstalledEditors } from "../../../../lib/useInstalledEditors";
import {
  parseIntegrateOutcome,
  parseIntegratePreview,
  parseMarkOutcome,
  parseNothing,
  type ConflictFile,
  type IntegrateAction,
  type IntegrateOutcome,
  type OperationState,
} from "./gitTypes";
import { shortHash } from "./logic";
import { Box, ErrorLine, LoadingLine } from "./parts";
import { useGitRead } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { ActionButton, ConfirmPanel, RowMenu, type MenuItem } from "./writeParts";
import {
  AGENT_ASK_TITLE,
  agentPrompt,
  bannerHint,
  bannerTitle,
  canContinue,
  commitsText,
  integrateNotice,
  OPERATION_NAME,
  previewLines,
  sidesNote,
  strandText,
} from "./writeLogic";
import type { GitLinks } from "./links";

const PLAIN_BUTTON = "shrink-0 h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover disabled:opacity-40";

/** Show what a merge, rebase, cherry-pick, revert or continue did, as a warning when it stopped on conflicts. */
export function useOutcomeNotice(): (outcome: IntegrateOutcome) => void {
  const write = useGitWrite();
  return (outcome) => write.setNotice(integrateNotice(outcome), outcome.kind === "stopped" ? "warn" : "ok");
}

/**
 * The banner for a merge, rebase, cherry-pick or revert in progress,
 * whoever started it: what stopped and on how many files, which side is
 * "mine" during a rebase, and Abort and Continue. Continue is on only when
 * no file is left in conflict, and makes the commit with git's prepared
 * message. "Ask an agent to resolve" shows while agent sessions are on.
 */
export function ConflictBanner({ state, links }: { state: OperationState; links: GitLinks }) {
  const write = useGitWrite();
  const showOutcome = useOutcomeNotice();
  const [aborting, setAborting] = useState(false);
  const [asking, setAsking] = useState(false);
  const name = OPERATION_NAME[state.operation];
  const word = name.toLowerCase();
  const sides = sidesNote(state);
  const blocked = state.unsupported ?? undefined;
  const ready = canContinue(state);
  const abort = async () => {
    const result = await write.run(`Aborting the ${word}`, "git_abort", { operation: state.operation }, parseNothing);
    if (result.ok) {
      setAborting(false);
      write.setNotice(`Aborted the ${word}. Everything is back as it was before it started.`);
    }
  };
  const proceed = () =>
    void write.run(`Continuing the ${word}`, "git_continue", { operation: state.operation }, parseIntegrateOutcome).then((r) => r.ok && showOutcome(r.value));
  const skip = () =>
    void write.run(`Skipping this commit of the ${word}`, "git_skip", { operation: state.operation }, parseIntegrateOutcome).then((r) => r.ok && showOutcome(r.value));
  // Abort puts the branch back. A rebase Automatic started from the
  // Branches tab switched to the branch it rebases, and that stays.
  const afterAbort =
    state.operation === "rebase" && state.branch !== null
      ? `${state.branch} goes back to how it was before the rebase, and stays checked out.`
      : "The branch and the working tree go back to how they were before it started.";
  const askAgent = links.askAgent;
  const ask = () => {
    if (askAgent === undefined) return;
    setAsking(true);
    askAgent({ title: AGENT_ASK_TITLE.resolve, prompt: agentPrompt("resolve", state), edits: true })
      .then((note) => note !== null && write.setNotice(note, "warn"))
      .catch((e: unknown) => write.setNotice(`Could not start an agent session: ${e instanceof Error ? e.message : String(e)}`, "warn"))
      .finally(() => setAsking(false));
  };
  return (
    <div role="region" aria-label={uiText("Operation in progress")} className="mx-4 mt-3 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-[12px] text-text-base">
      <div className="flex items-start gap-2 flex-wrap">
        <AlertCircle size={13} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
        <span className="flex-1 min-w-0">
          <b className="font-medium">{bannerTitle(state)}</b> {bannerHint(state)}
          {sides !== null && <span className="block mt-1 text-text-muted">{sides}</span>}
          {state.truncated && <span className="block mt-1 text-text-muted">{uiText("Only the first 2,000 conflicted files show.")}</span>}
        </span>
        {askAgent !== undefined && state.conflicts.length > 0 && (
          <button type="button" onClick={ask} disabled={asking} className={PLAIN_BUTTON}>
            {uiText("Ask an agent to resolve")}
          </button>
        )}
        {state.empty && blocked === undefined && (
          <ActionButton onClick={skip} title={uiText("Leaves this commit out and goes on")}>
            {uiText("Skip commit")}
          </ActionButton>
        )}
        <ActionButton onClick={() => setAborting(true)} disabled={blocked !== undefined} title={blocked}>
          {uiText("Abort")} {word}
        </ActionButton>
        <ActionButton
          tone="primary"
          onClick={proceed}
          disabled={!ready}
          title={blocked ?? (ready ? uiText("Makes the commit with git's prepared message") : state.empty ? uiText("There is nothing to commit. Skip this commit or abort.") : uiText("Resolve every conflict first"))}
        >
          {uiText("Continue")} {word}
        </ActionButton>
      </div>
      {aborting && (
        <ConfirmPanel label={uiText("Abort the {0}", word)} confirm={`Abort ${word}`} onConfirm={() => void abort()} onCancel={() => setAborting(false)}>
          <p className="text-text-base">
            {uiText("Abort the")} {word}? {afterAbort} {uiText("Conflicts you resolved are lost.")}
          </p>
        </ConfirmPanel>
      )}
    </div>
  );
}

/** Why a side's button is off or what it does: a side without a version deleted the file. */
function sideTitle(has: boolean, who: string): string {
  return has ? `Keeps ${who} version of the file and marks it resolved` : `${who === "my" ? "Mine" : "Theirs"} deleted this file, so this deletes it and marks it resolved`;
}

/**
 * A conflicted file's actions: Keep mine, Keep theirs, Open in editor and
 * Mark resolved. Mark resolved asks first while the file still holds
 * conflict markers.
 */
export function ConflictActions({ state, file }: { state: OperationState; file: ConflictFile }) {
  const write = useGitWrite();
  const { editors } = useInstalledEditors();
  const [markers, setMarkers] = useState<number | null>(null);
  const operation = state.operation;
  // Automatic leaves this operation to the terminal, so every file action is off.
  const off = state.unsupported !== null;
  const offTitle = state.unsupported ?? undefined;
  const keep = (side: "ours" | "theirs") =>
    void write.run(`Keeping ${side === "ours" ? "mine" : "theirs"} for ${file.path}`, "git_keep_side", { operation, path: file.path, side }, parseNothing);
  const mark = async (confirmed: boolean) => {
    const result = await write.run(`Marking ${file.path} resolved`, "git_mark_resolved", { operation, path: file.path, confirmed }, parseMarkOutcome);
    if (!result.ok) return;
    if (result.value.kind === "hasMarkers") setMarkers(result.value.lines);
    else setMarkers(null);
  };
  const editorItems: MenuItem[] =
    editors.length === 0
      ? [{ label: uiText("No editor found"), onSelect: () => {}, disabledReason: "Automatic found no editor it can open files in" }]
      : editors.map((editor) => ({
          label: editor.label,
          write: true,
          onSelect: () => void write.run(`Opening ${file.path}`, "git_open_file", { path: file.path, editorId: editor.id }, parseNothing),
        }));
  return (
    <>
      <span className="flex items-center gap-1 flex-wrap justify-end">
        <ActionButton onClick={() => keep("ours")} label={uiText("Keep mine for {0}", file.path)} disabled={off} title={offTitle ?? sideTitle(file.ours, "my")}>
          {uiText("Keep mine")}
        </ActionButton>
        <ActionButton onClick={() => keep("theirs")} label={uiText("Keep theirs for {0}", file.path)} disabled={off} title={offTitle ?? sideTitle(file.theirs, "their")}>
          {uiText("Keep theirs")}
        </ActionButton>
        <RowMenu label={uiText("Open {0} in editor", file.path)} text="Open in editor" items={editorItems} />
        <ActionButton onClick={() => void mark(false)} label={uiText("Mark {0} resolved", file.path)} disabled={off} title={offTitle}>
          {uiText("Mark resolved")}
        </ActionButton>
      </span>
      {markers !== null && (
        <div className="basis-full">
        <ConfirmPanel label={uiText("Mark {0} resolved", file.path)} confirm="Mark resolved anyway" tone="primary" onConfirm={() => void mark(true)} onCancel={() => setMarkers(null)}>
          <p className="text-text-base">
            <span className="font-mono">{file.path}</span> {uiText("still has")} {markers === 1 ? uiText("1 conflict marker line") : uiText("{0} conflict marker lines", markers)}{uiText(", or is too large to check. Mark it resolved anyway? The markers would be committed.")}
          </p>
        </ConfirmPanel>
        </div>
      )}
    </>
  );
}

/**
 * The preview before "Merge into <current>" or "Rebase onto <current>":
 * the commits that come in and the files predicted to conflict, read with
 * merge-tree, which touches nothing. The action runs on exactly the
 * commits shown: either branch having moved since is refused.
 */
export function IntegratePanel({ projectKey, action, branch, onDone }: { projectKey: string; action: IntegrateAction; branch: string; onDone: () => void }) {
  const write = useGitWrite();
  const showOutcome = useOutcomeNotice();
  const read = useGitRead("git_integrate_preview", { project: projectKey, action, branch }, parseIntegratePreview, `${projectKey}\n${action}\n${branch}`);
  const verb = action === "merge" ? "Merge" : "Rebase";
  const label = action === "merge" ? `Merge ${branch}` : `Rebase ${branch}`;
  if (read.status === "loading") return <LoadingLine>{uiText("Reading what the")} {verb.toLowerCase()} {uiText("would do")}</LoadingLine>;
  if (read.status === "failed") {
    return (
      <div className="m-2">
        <ErrorLine>{uiText("Could not read what the")} {verb.toLowerCase()} {uiText("would do:")} {read.error}</ErrorLine>
        <button type="button" onClick={onDone} className={PLAIN_BUTTON}>
          {uiText("Close")}
        </button>
      </div>
    );
  }
  const preview = read.value;
  if (preview === null) return null;
  const run = () =>
    void write
      .run(
        action === "merge" ? `Merging ${branch} into ${preview.current}` : `Rebasing ${branch} onto ${preview.current}`,
        action === "merge" ? "git_merge_branch" : "git_rebase_branch",
        { branch, branchHead: preview.branchHead, currentHead: preview.currentHead },
        parseIntegrateOutcome,
      )
      .then((r) => {
        if (!r.ok) return;
        showOutcome(r.value);
        onDone();
      });
  const more = preview.total - preview.commits.length;
  const nothing = preview.total === 0;
  return (
    <div role="alertdialog" aria-label={label} className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
      {previewLines(preview).map((line) => (
        <p key={line} className="text-text-base">
          {line}
        </p>
      ))}
      {preview.conflicts !== null && preview.conflicts.length > 0 && (
        <ul aria-label={uiText("Predicted conflicts")} className="font-mono text-[11px] text-danger">
          {preview.conflicts.map((path) => (
            <li key={path}>{path}</li>
          ))}
        </ul>
      )}
      {preview.commits.length > 0 && (
        <Box>
          <ul aria-label={uiText("Commits that come in")} className="max-h-40 overflow-y-auto custom-scrollbar">
            {preview.commits.map((c) => (
              <li key={c.hash} className="flex items-center gap-2 px-2 py-1 border-b border-border-strong/40 last:border-b-0">
                <span className="font-mono text-text-muted">{shortHash(c.hash)}</span>
                <span className="min-w-0 flex-1 truncate text-text-base">{c.subject}</span>
                <span className="text-text-muted">{c.author}</span>
              </li>
            ))}
          </ul>
        </Box>
      )}
      {more > 0 && <p className="text-[11px] text-text-muted">{uiText("and")} {commitsText(more)} {uiText("more.")}</p>}
      {preview.strandedTotal > 0 && (
        <p role="note" className="text-[11px] text-warning">
          {strandText(preview.stranded, preview.strandedTotal, preview.branch)}
        </p>
      )}
      {preview.blocked !== null && <p className="text-[11px] text-warning">{preview.blocked}</p>}
      <p className="text-[11px] text-text-muted">{uiText("Hooks such as pre-merge-commit and post-rewrite do not run from the Git area. Run the")} {verb.toLowerCase()} {uiText("from the Terminal when you need them.")}</p>
      <div className="flex justify-end gap-2">
        <button type="button" onClick={onDone} className={PLAIN_BUTTON}>
          {uiText("Cancel")}
        </button>
        <ActionButton tone="primary" onClick={run} disabled={preview.blocked !== null || nothing} title={preview.blocked ?? undefined}>
          {verb}
        </ActionButton>
      </div>
    </div>
  );
}

/**
 * The question before a cherry-pick or revert of one commit. A merge
 * commit needs the parent its change is measured against (git's
 * `--mainline`), so each parent gets its own button.
 */
export function PickPanel({
  action,
  hash,
  subject,
  parents,
  parentName,
  head,
  branch,
  onDone,
}: {
  action: "cherryPick" | "revert";
  hash: string;
  subject: string;
  parents: string[];
  parentName: (hash: string) => string;
  /** The current commit. Null when the branch has none. */
  head: string | null;
  /** The current branch. Null on a detached HEAD. */
  branch: string | null;
  onDone: () => void;
}) {
  const write = useGitWrite();
  const showOutcome = useOutcomeNotice();
  const verb = action === "cherryPick" ? "Cherry-pick" : "Revert";
  const command = action === "cherryPick" ? "git_cherry_pick" : "git_revert";
  const blocked = branch === null || head === null ? "HEAD is not on a branch. Switch to a branch first." : parents.length === 0 ? `This is the first commit, so it has no change to ${verb.toLowerCase()} on its own.` : null;
  const run = (mainline: number | null) =>
    void write.run(`${verb === "Revert" ? "Reverting" : "Cherry-picking"} ${shortHash(hash)}`, command, { hash, mainline, currentHead: head }, parseIntegrateOutcome).then((r) => {
      if (!r.ok) return;
      showOutcome(r.value);
      onDone();
    });
  const what =
    action === "cherryPick"
      ? `Apply the change of ${shortHash(hash)} "${subject}" to ${branch ?? "the current branch"} as a new commit?`
      : `Undo the change of ${shortHash(hash)} "${subject}" on ${branch ?? "the current branch"} with a new commit?`;
  return (
    <div role="alertdialog" aria-label={`${verb} ${shortHash(hash)}`} className="mt-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
      {blocked !== null ? <p className="text-warning">{blocked}</p> : <p className="text-text-base">{what}</p>}
      {blocked === null && parents.length > 1 && (
        <p className="text-text-muted">{uiText("This is a merge commit. Choose the parent its change is measured against. Parent 1 is usually the branch it was merged into.")}</p>
      )}
      <div className="flex justify-end gap-2 flex-wrap">
        <button type="button" onClick={onDone} className={PLAIN_BUTTON}>
          {uiText("Cancel")}
        </button>
        {blocked === null &&
          (parents.length > 1 ? (
            parents.map((parent, i) => (
              <ActionButton key={parent} tone="primary" onClick={() => run(i + 1)}>
                {verb} {uiText("against parent")} {i + 1}, {parentName(parent)}
              </ActionButton>
            ))
          ) : (
            <ActionButton tone="primary" onClick={() => run(null)}>
              {verb}
            </ActionButton>
          ))}
      </div>
      <p className="text-[11px] text-text-muted">{uiText("Hooks do not run from the Git area. If it stops on conflicts, resolve them in the Changes tab.")}</p>
    </div>
  );
}
