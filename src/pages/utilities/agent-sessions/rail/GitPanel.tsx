import { reviewChangesInstruction } from "../../../../lib/contextRail";
import { useRail } from "./RailContext";
import { Act, Actions, Item, List, Muted, Note, Sub } from "./ui";

/** Commits the panel lists. */
const COMMITS_SHOWN = 5;

/**
 * The git state the session works in: branch, uncommitted files, ahead and
 * behind, and the last commits. A session in a worktree shows its worktree,
 * read by the backend from the session record; any other session shows the
 * project folder.
 */
export function GitPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { git, worktree } = rail;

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
          <Actions>
            <Act
              onClick={() => {
                rail.showChanges();
                onDone?.();
              }}
            >
              Show what changed
            </Act>
            <Act
              onClick={() => {
                rail.insert(reviewChangesInstruction(worktree !== null));
                onDone?.();
              }}
            >
              Ask the agent to review these changes
            </Act>
          </Actions>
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
