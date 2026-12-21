import { useState, type ReactNode } from "react";
import { PushPanel, usePushFlow } from "../../../workspace/projects/git/NetworkActions";
import { readValue } from "../../../workspace/projects/git/useGitRead";
import { useGitWrite } from "../../../workspace/projects/git/useGitWrite";
import { pushingText, pushLabel } from "../../../workspace/projects/git/writeLogic";
import { Act, Actions } from "../rail/ui";
import type { SessionGit, SessionGitOrigin } from "./SessionGit";
import { SessionCommitBox, SessionGitResult, SessionMergePanel, SessionTrustNotice, useSessionMergePreview } from "./SessionGitPanels";
import { askCommitBlock, mergeBlockText, mergePreviewWanted, onMainBlock, railGitBlocks, sessionPush, type GitTask } from "./sessionGitLogic";

/**
 * Commit, Commit manually…, Merge into main… and Push for one session,
 * while the Git plugin is on. The rail and the chat's git cards both show
 * them. Commit asks the agent, in the same words as the Next Step bar.
 * Commit manually… opens Automatic's commit box with the session's files
 * staged and a message written. Each button is off, with the reason as
 * its tooltip, when it has nothing to do; the buttons that run git are
 * also off while the folder is not trusted or a git action runs. Must sit
 * inside a `PushFlowProvider`, which holds this place's push steps.
 *
 * @param git the session's git actions
 * @param origin where results show; each place passes its own
 * @param primary the button drawn in the brand colour
 * @param extra more buttons after Push
 * @param previewMerge read the merge preview before Merge is opened, so
 *   the button can say why it is off. It runs merge-tree, so each chat
 *   card asks for it only when merging is its step.
 */
export function SessionGitActions({
  git,
  origin,
  primary = "commit",
  extra,
  previewMerge = true,
}: {
  git: SessionGit;
  origin: SessionGitOrigin;
  primary?: GitTask;
  extra?: ReactNode;
  previewMerge?: boolean;
}) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const [open, setOpen] = useState<"commit" | "merge" | null>(null);
  const status = git.status;
  // The preview runs merge-tree, so it is read ahead only for a session
  // branch that is not main; otherwise the merge panel reads it on open.
  const branch = status?.branch ?? null;
  const known = previewMerge && mergePreviewWanted(branch, git.mainBranch);
  const mergeRead = useSessionMergePreview(git, known);
  const merge = known ? readValue(mergeRead) : null;
  const mergeBlock = known
    ? mergeBlockText(merge?.preview ?? null, mergeRead.status === "failed" ? mergeRead.error : null, git.askMerge !== null)
    : onMainBlock(branch, git.mainBranch);
  const main = merge?.preview.current ?? git.mainBranch ?? "main";
  const blocks = railGitBlocks({ trusted: git.trust?.trusted ?? null, running: write.running, status, mergeBlock });
  const askBlock = askCommitBlock(status, git.askCommit !== null);
  const ask = () => {
    setOpen(null);
    git.askCommit?.();
  };
  const askMerge =
    git.askMerge === null
      ? undefined
      : (note: string | null) => {
          setOpen(null);
          git.askMerge?.(note);
        };
  const toggle = (panel: "commit" | "merge") => setOpen((current) => (current === panel ? null : panel));
  const push = () => {
    if (status === null) return;
    git.claim(origin);
    flow.push({ ...sessionPush(status), remote: null, label: pushingText(status) });
  };

  return (
    <div className="space-y-1.5">
      <div className="px-2">
        <SessionTrustNotice git={git} />
      </div>
      <Actions>
        <Act primary={primary === "commit"} onClick={ask} disabled={askBlock !== null} title={askBlock ?? "Asks the agent to commit this session's changes"}>
          Commit
        </Act>
        <Act onClick={() => toggle("commit")} disabled={blocks.commit !== null} title={blocks.commit ?? undefined} aria-expanded={open === "commit"}>
          Commit manually…
        </Act>
        <Act primary={primary === "merge"} onClick={() => toggle("merge")} disabled={blocks.merge !== null} title={blocks.merge ?? undefined} aria-expanded={open === "merge"}>
          Merge into {main}…
        </Act>
        <Act primary={primary === "push"} onClick={push} disabled={blocks.push !== null} title={blocks.push ?? undefined}>
          {status === null ? "Push" : pushLabel(status)}
        </Act>
        {extra}
      </Actions>
      <div className="px-2 space-y-1.5">
        {open === "commit" && <SessionCommitBox origin={origin} onAsk={git.askCommit === null ? undefined : ask} onDone={() => setOpen(null)} />}
        {open === "merge" && <SessionMergePanel origin={origin} onAsk={askMerge} onDone={() => setOpen(null)} />}
        <PushPanel projectKey={git.projectKey} session={git.sessionId} className="" />
        <SessionGitResult origin={origin} />
      </div>
    </div>
  );
}
