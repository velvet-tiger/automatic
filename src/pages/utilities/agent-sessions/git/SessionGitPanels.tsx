import { useEffect, useMemo, useRef, useState } from "react";
import { AlertCircle, CheckCircle2, Loader2, X } from "lucide-react";
import { ChangesetView } from "../../../workspace/projects/git/ChangesetView";
import { CommitBox } from "../../../workspace/projects/git/CommitBox";
import { parseIntegrateOutcome, parseNothing, parseSessionMergePreview } from "../../../workspace/projects/git/gitTypes";
import { shortHash } from "../../../workspace/projects/git/logic";
import { TrustNotice } from "../../../workspace/projects/git/TrustNotice";
import { useGitRead } from "../../../workspace/projects/git/useGitRead";
import { useGitWrite } from "../../../workspace/projects/git/useGitWrite";
import { commitsText, integrateNotice, previewLines } from "../../../workspace/projects/git/writeLogic";
import { commitFiles, mergeAskNote, sessionFilesToStage } from "./sessionGitLogic";
import { AskInstead, LINK, PLAIN, PRIMARY } from "./panelParts";
import { SetMergePanel } from "./SetMergePanel";
import { useOptionalSessionGit, type SessionGit, type SessionGitOrigin } from "./SessionGit";
import { PanelMoveBox, useOptionalTaskMoves } from "../task/PanelMoveBox";

/**
 * When a panel opens: read the session's git state again, so it does not
 * show a stale list, and mark `origin` as where its results show.
 */
function useOpenAt(git: SessionGit, origin: SessionGitOrigin): void {
  const start = useRef(() => {
    git.reread();
    git.claim(origin);
  });
  useEffect(() => start.current(), []);
}

/** The trust notice for the session's checkout, when it is not trusted for git actions. */
export function SessionTrustNotice({ git }: { git: SessionGit }) {
  if (git.trust === null || git.trust.trusted) return null;
  return (
    <TrustNotice
      project={git.projectKey}
      session={git.sessionId}
      trust={git.trust}
      onTrusted={git.reread}
      area="this session's folder"
      className=""
    />
  );
}

/**
 * The session's commit box: its changed files, each staged with a check
 * box, then the Git area's own commit box. When it opens, it stages the
 * session's files once and then writes a message with AI, so a commit
 * needs one click. Files that were already changed when the session
 * started are marked and never staged for the user. They come from
 * `beforeSession`, else the Next Step bar's last read; before any read
 * every file is staged, and the bulk button says so. `onAsk` sends the
 * Commit message to the agent instead. `origin` is where it shows.
 */
export function SessionCommitBox({
  origin,
  beforeSession,
  onAsk,
  onDone,
}: {
  origin: SessionGitOrigin;
  beforeSession?: readonly string[];
  onAsk?: () => void;
  onDone: () => void;
}) {
  const git = useOptionalSessionGit();
  if (git === null) return null;
  if (git.repositories.length > 0) return <RepositoriesCommitPanel git={git} origin={origin} onAsk={onAsk} onDone={onDone} />;
  return <CommitPanel git={git} origin={origin} beforeSession={beforeSession ?? git.beforeSession} onAsk={onAsk} onDone={onDone} />;
}

/** The commit box of a session that works on several repositories: one message, and a commit in each one ticked. */
function RepositoriesCommitPanel({ git, origin, onAsk, onDone }: { git: SessionGit; origin: SessionGitOrigin; onAsk?: () => void; onDone: () => void }) {
  useOpenAt(git, origin);
  const before = useMemo(() => new Map(git.repositories.map((r) => [r.name, r.beforeSession])), [git.repositories]);
  return (
    <div role="region" aria-label="Commit this session's changes" className="space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar p-2.5 text-[12px]">
      <ChangesetView
        projectKey={git.projectKey}
        session={git.sessionId}
        repositories={git.repositories.map((r) => r.name)}
        beforeSession={before}
        tick={git.version}
        onChanged={git.changed}
      />
      <div className="flex items-center gap-3">
        <AskInstead onAsk={onAsk} />
        <span className="flex-1" />
        <button type="button" onClick={onDone} className={PLAIN}>
          Close
        </button>
      </div>
    </div>
  );
}

function CommitPanel({
  git,
  origin,
  beforeSession,
  onAsk,
  onDone,
}: {
  git: SessionGit;
  origin: SessionGitOrigin;
  beforeSession: readonly string[] | null;
  onAsk?: () => void;
  onDone: () => void;
}) {
  const write = useGitWrite();
  useOpenAt(git, origin);
  const status = git.status;
  const files = status === null ? [] : commitFiles(status, beforeSession ?? []);
  // Unknown files from before the session: the bulk button names every file.
  const known = beforeSession !== null;
  const toStage = known ? sessionFilesToStage(files) : files.filter((f) => !f.staged).map((f) => f.path);
  const busy = !write.canWrite || write.running !== null;
  const stage = (paths: string[], on: boolean) =>
    write.run(on ? "Staging" : "Unstaging", on ? "git_stage" : "git_unstage", { paths }, parseNothing);

  // Stage the session's files once, as soon as git may run, then let the
  // commit box write a message for what is staged.
  const [prepared, setPrepared] = useState(false);
  const preparing = useRef(false);
  useEffect(() => {
    if (preparing.current || status === null || busy) return;
    preparing.current = true;
    if (toStage.length === 0) {
      setPrepared(true);
      return;
    }
    void stage(toStage, true).then(() => setPrepared(true));
  });

  return (
    <div role="region" aria-label="Commit this session's changes" className="space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar p-2.5 text-[12px]">
      <SessionTrustNotice git={git} />
      {git.statusError !== null && <p className="text-[11px] text-danger">Could not read the changes: {git.statusError}</p>}
      {status === null && git.statusError === null && <p className="text-[11px] text-text-muted">Reading the changes</p>}
      {status !== null && files.length === 0 && <p className="text-[11px] text-text-muted">Nothing to commit.</p>}
      {files.length > 0 && (
        <>
          <ul aria-label="Changed files" className="max-h-40 overflow-y-auto custom-scrollbar rounded-md border border-border-strong/40 bg-bg-input">
            {files.map((f) => (
              <li key={f.path} className="flex items-center gap-2 px-2 py-1 border-b border-border-strong/40 last:border-b-0">
                <input
                  type="checkbox"
                  checked={f.staged}
                  disabled={busy}
                  aria-label={`Stage ${f.path}`}
                  onChange={(e) => void stage([f.path], e.target.checked)}
                  className="accent-brand"
                />
                <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-text-base">{f.path}</span>
                {f.beforeSession && <span className="shrink-0 text-[10px] text-text-muted">from before</span>}
              </li>
            ))}
          </ul>
          <div className="flex items-center gap-2 flex-wrap">
            {toStage.length > 0 && (
              <button type="button" onClick={() => void stage(toStage, true)} disabled={busy} title={write.blockedReason ?? undefined} className={PLAIN}>
                {known ? `Stage this session's files (${toStage.length})` : `Stage all (${toStage.length})`}
              </button>
            )}
            {files.some((f) => f.beforeSession) && (
              <span className="text-[11px] text-text-muted">Files from before the session are not staged for you.</span>
            )}
          </div>
        </>
      )}
      {status !== null && <CommitBox projectKey={git.projectKey} session={git.sessionId} status={status} autoWrite={prepared} onCommitted={onDone} />}
      <div className="flex items-center gap-3">
        <AskInstead onAsk={onAsk} />
        <span className="flex-1" />
        <button type="button" onClick={onDone} className={PLAIN}>
          Close
        </button>
      </div>
    </div>
  );
}

/**
 * The merge preview before "Merge to main": the folder it runs in (where
 * the main branch is checked out), the commits that come in, and the
 * files predicted to conflict. It is refused, with the reason, when that
 * folder has uncommitted changes or is not trusted. `onAsk` sends the old
 * Merge message to the agent instead, with a note on the refusal or the
 * predicted conflicts once the preview has been read.
 */
export function SessionMergePanel({
  origin,
  onAsk,
  onDone,
}: {
  origin: SessionGitOrigin;
  onAsk?: (note: string | null) => void;
  onDone: () => void;
}) {
  const git = useOptionalSessionGit();
  if (git === null) return null;
  if (git.repositories.length > 0) return <RepositoriesMergePanel git={git} origin={origin} onAsk={onAsk} onDone={onDone} />;
  return <MergePanel git={git} origin={origin} onAsk={onAsk} onDone={onDone} />;
}

/**
 * The session's "Merge to main" preview, read again with the session's
 * git state. `enabled` false reads nothing.
 */
export function useSessionMergePreview(git: SessionGit, enabled = true) {
  return useGitRead(
    enabled ? "git_session_merge_preview" : null,
    { project: git.projectKey, session: git.sessionId },
    parseSessionMergePreview,
    `${git.projectKey}\n${git.sessionId}`,
    git.version,
  );
}

function RepositoriesMergePanel({ git, origin, onAsk, onDone }: { git: SessionGit; origin: SessionGitOrigin; onAsk?: (note: string | null) => void; onDone: () => void }) {
  useOpenAt(git, origin);
  return <SetMergePanel git={git} origin={origin} onAsk={onAsk} onDone={onDone} />;
}

function MergePanel({
  git,
  origin,
  onAsk,
  onDone,
}: {
  git: SessionGit;
  origin: SessionGitOrigin;
  onAsk?: (note: string | null) => void;
  onDone: () => void;
}) {
  const write = useGitWrite();
  useOpenAt(git, origin);
  const read = useSessionMergePreview(git);
  const moveTask = useOptionalTaskMoves()?.box?.moveTask;
  // "Ask the agent instead" sends the tick, so its box shows here too.
  const close = (
    <>
      <PanelMoveBox origin={origin} />
      <div className="flex items-center gap-3">
        <AskInstead onAsk={onAsk === undefined ? undefined : () => onAsk(null)} />
        <span className="flex-1" />
        <button type="button" onClick={onDone} className={PLAIN}>
          Cancel
        </button>
      </div>
    </>
  );
  const frame = "space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar p-2.5 text-[12px]";
  if (read.status === "loading") {
    return (
      <div role="region" aria-label="Merge to main" className={frame}>
        <p className="flex items-center gap-1.5 text-[11px] text-text-muted">
          <Loader2 size={11} className="animate-spin" aria-hidden="true" />
          Reading what the merge would do
        </p>
        {close}
      </div>
    );
  }
  if (read.status === "failed") {
    return (
      <div role="region" aria-label="Merge to main" className={frame}>
        <p role="alert" className="text-[12px] text-text-base">{read.error}</p>
        {close}
      </div>
    );
  }
  const { folder, preview } = read.value;
  const nothing = preview.total === 0;
  const uncommitted = git.status !== null && git.status.staged.length + git.status.unstaged.length + git.status.untracked.length > 0;
  // The merge runs in the main checkout with that folder's trust, which
  // the preview's reason covers; this session's folder trust does not count.
  const off = write.running !== null || preview.blocked !== null || nothing;
  const more = preview.total - preview.commits.length;
  const note = mergeAskNote(preview, folder);
  const merge = () =>
    void write
      .run(`Merging ${preview.branch} into ${preview.current}`, "git_session_merge", { branchHead: preview.branchHead, mainHead: preview.currentHead, ...(moveTask && { moveTask }) }, parseIntegrateOutcome, { trustCheckedElsewhere: true })
      .then((r) => {
        if (!r.ok) return;
        write.setNotice(integrateNotice(r.value), r.value.kind === "stopped" ? "warn" : "ok");
        onDone();
      });

  return (
    <div role="region" aria-label="Merge to main" className={frame}>
      <p className="text-[11px] text-text-muted">
        Runs in <span className="font-mono break-all">{folder}</span>, where {preview.current} is checked out.
      </p>
      {previewLines(preview).map((line) => (
        <p key={line} className="text-text-base">
          {line}
        </p>
      ))}
      {preview.conflicts !== null && preview.conflicts.length > 0 && (
        <ul aria-label="Predicted conflicts" className="font-mono text-[11px] text-danger">
          {preview.conflicts.map((path) => (
            <li key={path}>{path}</li>
          ))}
        </ul>
      )}
      {preview.commits.length > 0 && (
        <ul aria-label="Commits that come in" className="max-h-32 overflow-y-auto custom-scrollbar rounded-md border border-border-strong/40 bg-bg-input">
          {preview.commits.map((c) => (
            <li key={c.hash} className="flex items-center gap-2 px-2 py-1 border-b border-border-strong/40 last:border-b-0">
              <span className="font-mono text-[11px] text-text-muted">{shortHash(c.hash)}</span>
              <span className="min-w-0 flex-1 truncate text-text-base">{c.subject}</span>
            </li>
          ))}
        </ul>
      )}
      {more > 0 && <p className="text-[11px] text-text-muted">and {commitsText(more)} more.</p>}
      {uncommitted && <p className="text-[11px] text-warning">This session has changes that are not committed. They are not part of the merge.</p>}
      {preview.blocked !== null && (
        <p role="alert" className="text-[11px] text-warning">
          {preview.blocked}
        </p>
      )}
      <PanelMoveBox origin={origin} />
      <div className="flex items-center gap-3">
        <AskInstead onAsk={onAsk === undefined ? undefined : () => onAsk(note)} prominent={note !== null} />
        <span className="flex-1" />
        <button type="button" onClick={onDone} className={PLAIN}>
          Cancel
        </button>
        <button
          type="button"
          onClick={merge}
          disabled={off}
          title={preview.blocked ?? (nothing ? "There is nothing to merge" : undefined)}
          className={PRIMARY}
        >
          Merge into {preview.current}
        </button>
      </div>
    </div>
  );
}

/**
 * The git action running in the session, the last one that failed, or the
 * line the last one left, shown only at `origin`, where it started. A
 * merge that stopped on conflicts links to the Git area, where they are
 * resolved.
 */
export function SessionGitResult({ origin }: { origin: SessionGitOrigin }) {
  const git = useOptionalSessionGit();
  const write = useGitWrite();
  if (git === null || git.origin !== origin) return null;
  if (write.running !== null) {
    return (
      <p role="status" className="flex items-center gap-1.5 text-[11px] text-text-muted">
        <Loader2 size={11} className="animate-spin" aria-hidden="true" />
        {write.running}…
      </p>
    );
  }
  const shown = write.error ?? write.notice?.text ?? null;
  if (shown === null) return null;
  const failed = write.error !== null;
  const warn = failed || write.notice?.tone === "warn";
  const dismiss = () => (failed ? write.clearError() : write.setNotice(null));
  return (
    <div role={failed ? "alert" : "status"} className="flex items-start gap-1.5 text-[11px] text-text-base">
      {warn ? (
        <AlertCircle size={12} className={`mt-0.5 shrink-0 ${failed ? "text-danger" : "text-warning"}`} aria-hidden="true" />
      ) : (
        <CheckCircle2 size={12} className="mt-0.5 shrink-0 text-success" aria-hidden="true" />
      )}
      <span className="min-w-0 flex-1 whitespace-pre-wrap break-words">
        {shown}
        {warn && !failed && git.openGitArea !== null && (
          <>
            {" "}
            <button type="button" onClick={git.openGitArea} className={LINK}>
              Open the Git area
            </button>
          </>
        )}
      </span>
      <button type="button" onClick={dismiss} aria-label="Dismiss" className="shrink-0 text-text-muted hover:text-text-base">
        <X size={12} aria-hidden="true" />
      </button>
    </div>
  );
}
