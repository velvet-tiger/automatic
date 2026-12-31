import { useState, type ReactNode } from "react";
import { PushPanel, usePushFlow } from "../../../workspace/projects/git/NetworkActions";
import { useGitWrite } from "../../../workspace/projects/git/useGitWrite";
import { pushingText, pushLabel } from "../../../workspace/projects/git/writeLogic";
import { Act, Actions } from "../rail/ui";
import { RepositoriesGitActions } from "./RepositoriesGitActions";
import type { SessionGit, SessionGitOrigin } from "./SessionGit";
import { SessionCommitBox, SessionGitResult, SessionMergePanel, SessionTrustNotice } from "./SessionGitPanels";
import { askCommitBlock, onMainBlock, railGitBlocks, sessionPush, type GitTask } from "./sessionGitLogic";

/**
 * Commit, Commit manually…, Merge to main… and Push for one session,
 * while the Git plugin is on. The rail and the chat's git cards both show
 * them. Commit asks the agent, in the same words as the Next Step bar.
 * Commit manually… opens Automatic's commit box with the session's files
 * staged and a message written. Merge to main… opens the merge panel,
 * which reads the merge and says why it cannot run, so the button is off
 * only on main itself or while a git action runs, as in the Next Step
 * bar. Commit and Push are off, with the reason as their tooltip, when
 * they have nothing to do, and also while the folder is not trusted or a
 * git action runs. Must sit inside a `PushFlowProvider`, which holds this
 * place's push steps.
 *
 * A session that works on several repositories has these for all of them,
 * with a Push for each. See `RepositoriesGitActions`.
 *
 * @param git the session's git actions
 * @param origin where results show; each place passes its own
 * @param primary the button drawn in the brand colour
 * @param extra more buttons after Push
 */
export function SessionGitActions({
  git,
  origin,
  primary = "commit",
  extra,
}: {
  git: SessionGit;
  origin: SessionGitOrigin;
  primary?: GitTask;
  extra?: ReactNode;
}) {  if (git.repositories.length > 0) return <RepositoriesGitActions git={git} origin={origin} primary={primary} extra={extra} />;
  return <CheckoutGitActions git={git} origin={origin} primary={primary} extra={extra} />;
}

/** The actions for a session with one checkout. */
function CheckoutGitActions({ git, origin, primary, extra }: { git: SessionGit; origin: SessionGitOrigin; primary: GitTask; extra?: ReactNode }) {

  const write = useGitWrite();
  const flow = usePushFlow();
  const [open, setOpen] = useState<"commit" | "merge" | null>(null);
  const status = git.status;
  const mergeBlock = onMainBlock(status?.branch ?? null, git.mainBranch);
  const main = git.mainBranch ?? "main";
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
        <Act asksAgent primary={primary === "commit"} onClick={ask} disabled={askBlock !== null} title={askBlock ?? "Asks the agent to commit this session's changes"}>
          Commit
        </Act>
        <Act onClick={() => toggle("commit")} disabled={blocks.commit !== null} title={blocks.commit ?? undefined} aria-expanded={open === "commit"}>
          Commit manually…
        </Act>
        <Act primary={primary === "merge"} onClick={() => toggle("merge")} disabled={blocks.merge !== null} title={blocks.merge ?? undefined} aria-expanded={open === "merge"}>
          Merge to {main}…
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
