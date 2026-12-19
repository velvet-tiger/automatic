import { useState } from "react";
import { AlertCircle, GitBranch, SquareTerminal } from "lucide-react";
import { useOptionalTerminal } from "../../../../components/terminal/TerminalContext";
import ChangesTab from "./ChangesTab";
import HistoryTab from "./HistoryTab";
import { BranchesTab, RemotesTab, StashesTab, TagsTab } from "./RefTabs";
import { parseGitStatus, type GitStatus } from "./gitTypes";
import type { GitLinks } from "./links";
import { branchText, changeCount, fetchedText, GIT_TABS, operationText, REFRESH_INTERVAL_MS, type GitTab } from "./logic";
import { ErrorLine, LoadingLine, Pill } from "./parts";
import { readValue, useGitRead } from "./useGitRead";
import { useRefreshTick } from "./useRefreshTick";

/**
 * A project's Git area: the repository's branch and upstream, and tabs for
 * its changes, branches, remotes, history, stashes and tags. Read-only. It
 * reads the repository when it opens, when the window gains focus, and on
 * an interval while it shows. `links` lead to the project's sessions and
 * pull requests, where those features are on.
 */
export default function GitArea({ projectKey, links = {} }: { projectKey: string; links?: GitLinks }) {
  const tick = useRefreshTick(REFRESH_INTERVAL_MS);
  const [tab, setTab] = useState<GitTab>("changes");
  const read = useGitRead("git_status", { project: projectKey }, parseGitStatus, projectKey, tick);
  const status = readValue(read);

  if (read.status === "loading") {
    return (
      <div className="flex-1 bg-bg-base">
        <LoadingLine>Reading the repository</LoadingLine>
      </div>
    );
  }
  if (status === null) {
    return (
      <div className="flex-1 bg-bg-base p-6">
        {read.status === "failed" ? (
          <ErrorLine>Could not read the repository: {read.error}</ErrorLine>
        ) : (
          <p className="text-[13px] text-text-muted">This project's folder is not in a git repository, or git is not installed.</p>
        )}
      </div>
    );
  }

  const changes = changeCount(status);
  return (
    <div className="flex-1 min-w-0 h-full flex flex-col bg-bg-base">
      <RepoHeader status={status} />
      {read.status === "failed" && <ErrorLine>Could not refresh the repository: {read.error}</ErrorLine>}
      {status.operation !== null && (
        <div className="mx-4 mt-3 flex items-start gap-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base">
          <AlertCircle size={13} className="mt-0.5 shrink-0 text-warning" aria-hidden="true" />
          <span>{operationText(status.operation)}</span>
        </div>
      )}
      <div role="tablist" aria-label="Git" className="flex gap-1 px-4 mt-3 border-b border-border-strong/40">
        {GIT_TABS.map(({ id, label }) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            onClick={() => setTab(id)}
            className={`-mb-px flex items-center gap-1.5 px-3 py-1.5 text-[12px] font-medium border-b-2 ${
              tab === id ? "border-brand text-text-base" : "border-transparent text-text-muted hover:text-text-base"
            }`}
          >
            {label}
            {id === "changes" && changes > 0 && (
              <span className="min-w-4 px-1 rounded-full bg-bg-input text-[10px] text-text-muted tabular-nums">{changes}</span>
            )}
          </button>
        ))}
      </div>
      <div role="tabpanel" aria-label={GIT_TABS.find((t) => t.id === tab)?.label} className="flex-1 min-h-0 p-4">
        {tab === "changes" && <ChangesTab projectKey={projectKey} status={status} tick={tick} />}
        {tab === "branches" && <BranchesTab projectKey={projectKey} tick={tick} links={links} />}
        {tab === "remotes" && <RemotesTab projectKey={projectKey} tick={tick} links={links} />}
        {tab === "history" && <HistoryTab projectKey={projectKey} status={status} tick={tick} />}
        {tab === "stashes" && <StashesTab projectKey={projectKey} tick={tick} />}
        {tab === "tags" && <TagsTab projectKey={projectKey} tick={tick} />}
      </div>
    </div>
  );
}

/** The branch, its upstream with what there is to push and pull, the last fetch, and a Terminal button. */
function RepoHeader({ status }: { status: GitStatus }) {
  const terminal = useOptionalTerminal();
  return (
    <div className="flex items-center gap-3 flex-wrap px-4 pt-4">
      <span className="inline-flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-border-strong/50 bg-bg-input font-mono text-[12px] text-text-base">
        <GitBranch size={13} className="text-text-muted" aria-hidden="true" />
        {branchText(status)}
      </span>
      {status.upstream === null ? (
        status.branch !== null && <span className="text-[12px] text-text-muted">No upstream</span>
      ) : (
        <span className="flex items-center gap-1.5 text-[12px] text-text-muted">
          tracks <b className="font-mono font-medium text-text-base">{status.upstream}</b>
          {status.upstreamGone ? (
            <Pill tone="warn">upstream gone</Pill>
          ) : (
            <>
              {(status.ahead ?? 0) > 0 && <Pill tone="info">{status.ahead} to push</Pill>}
              {(status.behind ?? 0) > 0 && <Pill tone="warn">{status.behind} to pull</Pill>}
              {(status.ahead ?? 0) === 0 && (status.behind ?? 0) === 0 && <Pill tone="ok">up to date</Pill>}
            </>
          )}
        </span>
      )}
      <span className="text-[11px] text-text-muted">{fetchedText(status.lastFetchSecs, Date.now())}</span>
      <span className="flex-1" />
      {terminal !== null && (
        <button
          type="button"
          onClick={() => terminal.newTab()}
          title="Open a terminal tab in this folder"
          className="inline-flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-border-strong/50 bg-bg-input text-[12px] text-text-base hover:bg-surface-hover"
        >
          <SquareTerminal size={13} aria-hidden="true" />
          Terminal
        </button>
      )}
    </div>
  );
}
