import { useState } from "react";
import { reviewChangesInstruction } from "../../../../lib/contextRail";
import { PushFlowProvider, PushPanel, usePushFlow } from "../../../workspace/projects/git/NetworkActions";
import { useGitWrite } from "../../../workspace/projects/git/useGitWrite";
import { pushingText, pushLabel } from "../../../workspace/projects/git/writeLogic";
import { useOptionalSessionGit, type SessionGit } from "../git/SessionGit";
import { readValue } from "../../../workspace/projects/git/useGitRead";
import { SessionCommitBox, SessionGitResult, SessionMergePanel, SessionTrustNotice, useSessionMergePreview } from "../git/SessionGitPanels";
import { mergeBlockText, mergePreviewWanted, onMainBlock, railGitBlocks, sessionPush } from "../git/sessionGitLogic";
import { useRail } from "./RailContext";
import { Act, Actions, Item, List, Muted, Note, Sub } from "./ui";

/** Commits the panel lists. */
const COMMITS_SHOWN = 5;

/**
 * The git state the session works in: branch, uncommitted files, ahead and
 * behind, and the last commits. A session in a worktree shows its worktree,
 * read by the backend from the session record; any other session shows the
 * project folder. While the Git plugin is on, it also commits, merges into
 * main and pushes there, and links to the project's Git area.
 */
export function GitPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const sessionGit = useOptionalSessionGit();
  const { git, worktree } = rail;
  const askReview = () => {
    rail.insert(reviewChangesInstruction(worktree !== null));
    onDone?.();
  };

  return (
    <>
      {worktree && (
        <Note>
          This session runs in the worktree <span className="font-mono">{worktree.folder}</span> on{" "}
          <span className="font-mono">{worktree.branch}</span>.
        </Note>
      )}
      {git.status === "loading" && <Muted>Reading the git history</Muted>}
      {git.status === "none" && <Muted>This folder is not a git repository, or git is not installed.</Muted>}
      {git.status === "failed" && <Note tone="error">Could not read the git history: {git.error}</Note>}
      {git.status === "loaded" && (
        <>
          <List label="Repository">
            <Item title={git.activity.repo.branch ?? "Detached HEAD"} mono detail={repoLine(git.activity.repo)} />
          </List>
          {sessionGit === null ? (
            <Actions>
              <Act onClick={askReview}>Ask the agent to review these changes</Act>
            </Actions>
          ) : (
            <PushFlowProvider>
              <GitActions sessionGit={sessionGit} onAskReview={askReview} />
            </PushFlowProvider>
          )}
          {git.activity.commits.length > 0 && (
            <>
              <Sub>Recent commits</Sub>
              <List label="Recent commits">
                {git.activity.commits.slice(0, COMMITS_SHOWN).map((c) => (
                  <Item key={c.hash} title={c.subject} detail={`${c.author} · ${new Date(c.timestamp).toLocaleString()}`} />
                ))}
              </List>
            </>
          )}
        </>
      )}
      {sessionGit?.openGitArea && (
        <Actions>
          <button
            type="button"
            onClick={() => {
              sessionGit.openGitArea?.();
              onDone?.();
            }}
            className="text-[11px] text-brand hover:underline"
          >
            Open the Git area →
          </button>
        </Actions>
      )}
    </>
  );
}

/**
 * Commit…, Merge into main…, Push and "Ask the agent to review", for the
 * Git plugin. Each git button is off, with the reason as its tooltip,
 * while the folder is not trusted, while a git action runs, or when it has
 * nothing to do. Commit and Merge open the same boxes as the Next Step bar.
 */
function GitActions({ sessionGit, onAskReview }: { sessionGit: SessionGit; onAskReview: () => void }) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const [open, setOpen] = useState<"commit" | "merge" | null>(null);
  const status = sessionGit.status;
  // The preview runs merge-tree, so it is read ahead only for a session
  // branch that is not main; otherwise the merge panel reads it on open.
  const branch = status?.branch ?? null;
  const known = mergePreviewWanted(branch, sessionGit.mainBranch);
  const mergeRead = useSessionMergePreview(sessionGit, known);
  const merge = known ? readValue(mergeRead) : null;
  const mergeBlock = known
    ? mergeBlockText(merge?.preview ?? null, mergeRead.status === "failed" ? mergeRead.error : null)
    : onMainBlock(branch, sessionGit.mainBranch);
  const main = merge?.preview.current ?? sessionGit.mainBranch ?? "main";
  const blocks = railGitBlocks({ trusted: sessionGit.trust?.trusted ?? null, running: write.running, status, mergeBlock });
  const toggle = (panel: "commit" | "merge") => setOpen((current) => (current === panel ? null : panel));
  const push = () => {
    if (status === null) return;
    sessionGit.claim("rail");
    flow.push({ ...sessionPush(status), remote: null, label: pushingText(status) });
  };

  return (
    <div className="space-y-1.5">
      <div className="px-2">
        <SessionTrustNotice git={sessionGit} />
      </div>
      <Actions>
        <Act primary onClick={() => toggle("commit")} disabled={blocks.commit !== null} title={blocks.commit ?? undefined} aria-expanded={open === "commit"}>
          Commit…
        </Act>
        <Act onClick={() => toggle("merge")} disabled={blocks.merge !== null} title={blocks.merge ?? undefined} aria-expanded={open === "merge"}>
          Merge into {main}…
        </Act>
        <Act onClick={push} disabled={blocks.push !== null} title={blocks.push ?? undefined}>
          {status === null ? "Push" : pushLabel(status)}
        </Act>
        <Act onClick={onAskReview}>Ask the agent to review</Act>
      </Actions>
      <div className="px-2 space-y-1.5">
        {open === "commit" && <SessionCommitBox origin="rail" onDone={() => setOpen(null)} />}
        {open === "merge" && <SessionMergePanel origin="rail" onDone={() => setOpen(null)} />}
        <PushPanel projectKey={sessionGit.projectKey} session={sessionGit.sessionId} className="" />
        <SessionGitResult origin="rail" />
      </div>
    </div>
  );
}

/** Uncommitted files, then ahead and behind the upstream, as one line. */
function repoLine(repo: { uncommitted_files: number; ahead: number | null; behind: number | null; upstream: string | null }): string {
  const parts = [`${repo.uncommitted_files} uncommitted file${repo.uncommitted_files === 1 ? "" : "s"}`];
  if (repo.upstream && repo.ahead !== null && repo.behind !== null) {
    parts.push(`${repo.ahead} ahead, ${repo.behind} behind ${repo.upstream}`);
  } else {
    parts.push("no upstream");
  }
  return parts.join(" · ");
}
