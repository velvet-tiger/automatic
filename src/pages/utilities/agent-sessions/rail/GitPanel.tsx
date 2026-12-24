import { uiText } from "../../../../lib/i18n";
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
  const { git, worktree } = rail;
  const askReview = () => {
    rail.insert(reviewChangesInstruction(worktree !== null));
    onDone?.();
  };

  return (
    <>
      {worktree && (
        <Note>
          {uiText("This session runs in the worktree")} <span className="font-mono">{worktree.folder}</span> {uiText("on")}{" "}
          <span className="font-mono">{worktree.branch}</span>.
        </Note>
      )}
      {git.status === "loading" && <Muted>{uiText("Reading the git history")}</Muted>}
      {git.status === "none" && <Muted>{uiText("This folder is not a git repository, or git is not installed.")}</Muted>}
      {git.status === "failed" && <Note tone="error">{uiText("Could not read the git history:")} {git.error}</Note>}
      {git.status === "loaded" && (
        <>
          <List label={uiText("Repository")}>
            <Item title={git.activity.repo.branch ?? uiText("Detached HEAD")} mono detail={repoLine(git.activity.repo)} />
          </List>
          {sessionGit === null ? (
            <Actions>
              <Act onClick={askReview}>{uiText("Ask the agent to review these changes")}</Act>
            </Actions>
          ) : (
            <PushFlowProvider>
              <SessionGitActions git={sessionGit} origin="rail" extra={<Act onClick={askReview}>{uiText("Ask the agent to review")}</Act>} />
            </PushFlowProvider>
          )}
          {git.activity.commits.length > 0 && (
            <>
              <Sub>{uiText("Recent commits")}</Sub>
              <List label={uiText("Recent commits")}>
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
            {uiText("Open the Git area →")}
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
