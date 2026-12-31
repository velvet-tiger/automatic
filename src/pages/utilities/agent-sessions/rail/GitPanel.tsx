import { reviewChangesInstruction } from "../../../../lib/contextRail";
import { PushFlowProvider } from "../../../workspace/projects/git/NetworkActions";
import { useOptionalSessionGit } from "../git/SessionGit";
import { SessionGitActions } from "../git/SessionGitActions";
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
  const { git, worktree, repositories } = rail;
  const several = repositories.length > 0;
  const askReview = () => {
    rail.insert(reviewChangesInstruction(worktree !== null));
    onDone?.();
  };

  return (
    <>
      {worktree && (
        <Note>
          This session runs in {several ? "its own folder of worktrees" : "the worktree"} <span className="font-mono">{worktree.folder}</span> on{" "}
          <span className="font-mono">{worktree.branch}</span>.
        </Note>
      )}
      {git.status === "loading" && <Muted>Reading the git history</Muted>}
      {several && (
        <>
          <List label="Repositories of this session">
            {repositories.map((r) => (
              <Item key={r.name} title={r.name} mono detail={r.folder} />
            ))}
          </List>
          {sessionGit === null ? (
            <Actions>
              <Act asksAgent onClick={askReview}>Ask the agent to review these changes</Act>
            </Actions>
          ) : (
            <SessionGitActions git={sessionGit} origin="rail" extra={<Act asksAgent onClick={askReview}>Ask the agent to review</Act>} />
          )}
        </>
      )}
      {!several && git.status === "none" && <Muted>This folder is not a git repository, or git is not installed.</Muted>}
      {git.status === "failed" && <Note tone="error">Could not read the git history: {git.error}</Note>}
      {git.status === "loaded" && (
        <>
          <List label="Repository">
            <Item title={git.activity.repo.branch ?? "Detached HEAD"} mono detail={repoLine(git.activity.repo)} />
          </List>
          {sessionGit === null ? (
            <Actions>
              <Act asksAgent onClick={askReview}>Ask the agent to review these changes</Act>
            </Actions>
          ) : (
            <PushFlowProvider>
              <SessionGitActions git={sessionGit} origin="rail" extra={<Act asksAgent onClick={askReview}>Ask the agent to review</Act>} />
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
