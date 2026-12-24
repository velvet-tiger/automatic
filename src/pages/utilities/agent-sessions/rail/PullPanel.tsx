import { uiText } from "../../../../lib/i18n";
import { refreshInbox } from "../../../../plugins/github-prs/inboxStore";
import { fixConflictsInstruction, pullStateParts } from "../../../../plugins/github-prs/logic";
import { requestOpenPull } from "../../../../plugins/github-prs/openPull";
import type { PullSummary } from "../../../../plugins/github-prs/types";
import { useRail } from "./RailContext";
import { Act, Actions, Item, List, Muted, Note } from "./ui";

/**
 * The open pull requests from this session's worktree branch, from the
 * shared pull request list: each one's state, Open, which shows it on the
 * Pull Requests page, and for a pull request with conflicts, a button that
 * asks the agent to resolve them. Refresh reads the list from GitHub again.
 */
export function PullPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { pulls, worktree } = rail;

  const open = (pull: PullSummary) => {
    requestOpenPull({ repo: pull.repo, number: pull.number });
    onDone?.();
  };
  const fixConflicts = (pull: PullSummary) => {
    rail.insert(fixConflictsInstruction(pull));
    onDone?.();
  };

  return (
    <>
      {pulls.error && <Note tone="error">{uiText("Could not read the pull requests:")} {pulls.error}</Note>}
      {!pulls.loaded && pulls.loading && <Muted>{uiText("Reading the pull requests")}</Muted>}
      {!pulls.loaded && !pulls.loading && !pulls.error && (
        <Muted>{uiText("The pull request list has not loaded yet. Sign in to GitHub on the Pull Requests page, or refresh.")}</Muted>
      )}
      {pulls.loaded && pulls.list.length === 0 && (
        <Muted>
          {uiText("No open pull request comes from the branch")}{" "}
          <span className="font-mono">{worktree?.branch ?? uiText("of this session")}</span>.
        </Muted>
      )}
      {pulls.list.length > 0 && (
        <List label={uiText("Pull requests")}>
          {pulls.list.map((pull) => (
            <Item
              key={`${pull.repo}#${pull.number}`}
              title={`#${pull.number} ${pull.title}`}
              detail={[pull.repo, ...pullStateParts(pull)].join(" · ")}
            >
              <Act onClick={() => open(pull)}>{uiText("Open")}</Act>
            </Item>
          ))}
        </List>
      )}
      <Actions>
        {pulls.list
          .filter((pull) => pull.mergeable === "CONFLICTING")
          .map((pull) => (
            <Act key={`${pull.repo}#${pull.number}`} onClick={() => fixConflicts(pull)}>
              {uiText("Ask the agent to fix the conflicts")}{pulls.list.length > 1 ? uiText(" in #{0}", pull.number) : ""}
            </Act>
          ))}
        <Act onClick={() => void refreshInbox({ logged: true })} disabled={pulls.loading}>
          {pulls.loading ? uiText("Refreshing…") : uiText("Refresh")}
        </Act>
      </Actions>
    </>
  );
}
