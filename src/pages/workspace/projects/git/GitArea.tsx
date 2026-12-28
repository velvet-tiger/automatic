import { useCallback, useState, type ReactNode } from "react";
import { AlertCircle, CheckCircle2, GitBranch, Loader2, WrapText, X } from "lucide-react";
import ChangesTab from "./ChangesTab";
import HistoryTab from "./HistoryTab";
import { BranchesTab, StashesTab, TagsTab } from "./RefTabs";
import { RemotesTab } from "./RemotesTab";
import { HeaderActions, PushFlowProvider, PushPanel } from "./NetworkActions";
import { parseGitStatus, parseGitTrust, parseOperationState, parseProjectRepositories, type GitStatus } from "./gitTypes";
import { ConflictBanner } from "./OperationViews";
import ToolsTab from "./ToolsTab";
import { ChangesetView } from "./ChangesetView";
import { linksForRepository, type GitLinks } from "./links";
import { RepositoryProvider } from "./repository";
import { shownRepositories, useRepositoryChoice } from "./repositoryChoice";
import { RepositoryPicker } from "./RepositoryPicker";
import { branchText, changeCount, fetchedText, GIT_TABS, openingGitTab, operationText, orderedGitTabs, REFRESH_INTERVAL_MS, type GitTab } from "./logic";
import { ErrorLine, LoadingLine, Pill } from "./parts";
import { readValue, useGitRead } from "./useGitRead";
import { useRefreshTick } from "./useRefreshTick";
import { GitWriteProvider, useGitWrite } from "./useGitWrite";
import { TrustNotice } from "./TrustNotice";
import { setTextWrap, useTextWrap } from "./textWrap";
import { hasChanges, progressText } from "./writeLogic";

const NO_LINKS: GitLinks = {};

/**
 * A project's Git area. A project folder that is a repository shows that
 * repository. One that holds several offers a picker: one repository shows
 * in full, and several show their changes together, with one commit box.
 */
export default function GitArea({ projectKey, links = NO_LINKS }: { projectKey: string; links?: GitLinks }) {
  const ticks = useRefreshTick(REFRESH_INTERVAL_MS);
  const [version, setVersion] = useState(0);
  const bump = useCallback(() => setVersion((v) => v + 1), []);
  const read = useGitRead("git_repositories", { project: projectKey }, parseProjectRepositories, projectKey, ticks);
  const [chosen, choose] = useRepositoryChoice(projectKey);
  const found = readValue(read);

  if (read.status === "loading") {
    return (
      <div className="flex-1 bg-bg-base">
        <LoadingLine>Reading the repository</LoadingLine>
      </div>
    );
  }
  // When the list could not be read, the project folder's own read says why.
  if (found === null || found.projectIsRepository || found.repositories.length === 0) return <RepositoryArea projectKey={projectKey} links={links} />;

  const shown = shownRepositories(found.repositories, chosen);
  const picker = <RepositoryPicker available={found.repositories} chosen={shown} onChange={choose} />;
  const only = shown.length === 1 ? shown[0]! : null;
  if (only !== null) {
    // Keyed, so nothing of one repository shows or acts under another's name.
    return (
      <RepositoryProvider key={only} name={only}>
        <RepositoryArea projectKey={projectKey} links={linksForRepository(links, only)} picker={picker} />
      </RepositoryProvider>
    );
  }
  return (
    <div className="flex-1 min-w-0 h-full overflow-y-auto custom-scrollbar bg-bg-base p-4 space-y-3">
      <div className="flex items-center gap-3">
        {picker}
        <span className="text-[12px] text-text-muted">Open one repository to see its history, branches and diffs.</span>
      </div>
      {read.status === "failed" && <ErrorLine>Could not refresh the list of repositories: {read.error}</ErrorLine>}
      <ChangesetView key={projectKey} projectKey={projectKey} repositories={shown} tick={ticks + version} onChanged={bump} onOpen={(name) => choose([name])} />
    </div>
  );
}

/**
 * One repository of the Git area: the repository's branch and upstream, and tabs for
 * its changes, branches, remotes, history, stashes, tags and tools. A
 * merge, rebase, cherry-pick or revert in progress shows a banner with
 * Abort and Continue, and its conflicts lead the Changes tab. It reads the
 * repository when it opens, when the window gains focus, on an interval
 * while it shows, and after each git action. Git actions run only while
 * the folder is trusted for them; until then a notice offers to trust it.
 * `links` lead to the project's sessions and pull requests, where those
 * features are on. `picker` shows first in the header.
 */
function RepositoryArea({ projectKey, links = {}, picker = null }: { projectKey: string; links?: GitLinks; picker?: ReactNode }) {
  const ticks = useRefreshTick(REFRESH_INTERVAL_MS);
  // Bumped after each git action, so every read runs again.
  const [version, setVersion] = useState(0);
  const tick = ticks + version;
  const bump = useCallback(() => setVersion((v) => v + 1), []);
  // Null until the user picks a tab. The opening tab is fixed by the first
  // status read, so a later commit or edit does not move the user.
  const [picked, setPicked] = useState<GitTab | null>(null);
  const read = useGitRead("git_status", { project: projectKey }, parseGitStatus, projectKey, tick);
  const status = readValue(read);
  const trustRead = useGitRead("git_trust", { project: projectKey }, parseGitTrust, projectKey, tick);
  const trust = readValue(trustRead);
  // The operation in progress, read only while status says there is one.
  const inProgress = status?.operation ?? null;
  const operationRead = useGitRead(inProgress !== null ? "git_operation" : null, { project: projectKey }, parseOperationState, projectKey, tick);
  const operation = inProgress !== null ? readValue(operationRead) : null;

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
        {picker}
        {read.status === "failed" ? (
          <ErrorLine>Could not read the repository: {read.error}</ErrorLine>
        ) : (
          <p className="text-[13px] text-text-muted">This project's folder is not in a git repository, or git is not installed.</p>
        )}
      </div>
    );
  }

  const changes = changeCount(status);
  if (picked === null) setPicked(openingGitTab(changes));
  const tab = picked ?? openingGitTab(changes);
  return (
    <GitWriteProvider project={projectKey} canWrite={trust?.trusted === true} dirty={hasChanges(status)} onChanged={bump}>
      <PushFlowProvider>
      <div className="flex-1 min-w-0 h-full flex flex-col bg-bg-base">
        <RepoHeader projectKey={projectKey} status={status} tick={tick} picker={picker} />
        {read.status === "failed" && <ErrorLine>Could not refresh the repository: {read.error}</ErrorLine>}
        {trustRead.status === "failed" && <ErrorLine>Could not check whether this folder is trusted: {trustRead.error}</ErrorLine>}
        {trust !== null && !trust.trusted && <TrustNotice project={projectKey} trust={trust} onTrusted={bump} />}
        <ActionStatus />
        <PushPanel projectKey={projectKey} />
        {operation !== null ? (
          <ConflictBanner state={operation} links={links} />
        ) : (
          status.operation !== null && (
            <div className="mx-4 mt-3 flex items-start gap-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base">
              <AlertCircle size={13} className="mt-0.5 shrink-0 text-warning" aria-hidden="true" />
              <span>
                {operationText(status.operation)}
                {operationRead.status === "failed" ? ` Automatic could not read it: ${operationRead.error}` : " Reading it…"}
              </span>
            </div>
          )
        )}
        <div className="flex items-start gap-3 px-4 mt-3 border-b border-border-strong/40">
          <div role="tablist" aria-label="Git" className="flex gap-1">
            {orderedGitTabs(changes).map(({ id, label }) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={tab === id}
                onClick={() => setPicked(id)}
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
          <span className="flex-1" />
          <WrapTextButton />
        </div>
        <div role="tabpanel" aria-label={GIT_TABS.find((t) => t.id === tab)?.label} className="flex-1 min-h-0 p-4">
          {tab === "changes" && <ChangesTab projectKey={projectKey} status={status} tick={tick} operation={operation} />}
          {tab === "branches" && <BranchesTab projectKey={projectKey} status={status} tick={tick} links={links} />}
          {tab === "remotes" && <RemotesTab projectKey={projectKey} tick={tick} links={links} />}
          {tab === "history" && <HistoryTab projectKey={projectKey} status={status} tick={tick} links={links} />}
          {tab === "stashes" && <StashesTab projectKey={projectKey} status={status} tick={tick} />}
          {tab === "tags" && <TagsTab projectKey={projectKey} tick={tick} />}
          {tab === "tools" && <ToolsTab projectKey={projectKey} tick={tick} links={links} />}
        </div>
      </div>
      </PushFlowProvider>
    </GitWriteProvider>
  );
}

/** Turns wrapping of long commit text and diff lines on or off, for every project. */
function WrapTextButton() {
  const wrap = useTextWrap();
  return (
    <button
      type="button"
      aria-pressed={wrap}
      onClick={() => setTextWrap(!wrap)}
      title="Wrap long commit messages and diff lines, in every project"
      className={`shrink-0 inline-flex items-center gap-1.5 h-6 px-2 rounded-md border text-[11px] ${
        wrap ? "border-brand/50 bg-brand/15 text-text-base" : "border-border-strong/50 text-text-muted hover:text-text-base hover:bg-surface-hover"
      }`}
    >
      <WrapText size={12} aria-hidden="true" />
      Wrap text
    </button>
  );
}

/**
 * The git action running now, with its progress for a fetch, pull or push
 * and Cancel; the last one that failed; or the line the last one left.
 */
function ActionStatus() {
  const write = useGitWrite();
  if (write.running !== null) {
    const step = progressText(write.progress);
    const percent = write.progress?.percent ?? null;
    return (
      <div role="status" className="mx-4 mt-3 flex items-center gap-2 rounded-lg border border-brand/40 bg-brand/10 px-3 py-2 text-[12px] text-text-base">
        <Loader2 size={13} className="animate-spin text-brand" aria-hidden="true" />
        <span className="flex-1 min-w-0">
          <b className="font-medium">{write.running}</b>
          {step !== null ? <span className="text-text-muted"> · {step}</span> : "…"}
          {percent !== null && (
            <span role="progressbar" aria-label={write.progress?.phase} aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100} className="mt-1.5 block h-1 rounded-full bg-bg-input overflow-hidden">
              <span className="block h-full bg-brand" style={{ width: `${percent}%` }} />
            </span>
          )}
        </span>
        <button type="button" onClick={write.cancel} className="h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover">
          Cancel
        </button>
      </div>
    );
  }
  if (write.error === null && write.notice !== null) {
    return (
      <div
        role="status"
        className={`mx-4 mt-3 flex items-start gap-2 rounded-lg border px-3 py-2 text-[12px] text-text-base ${
          write.notice.tone === "warn" ? "border-warning/40 bg-warning/10" : "border-border-strong/40 bg-bg-input"
        }`}
      >
        {write.notice.tone === "warn" ? (
          <AlertCircle size={13} className="mt-0.5 shrink-0 text-warning" aria-hidden="true" />
        ) : (
          <CheckCircle2 size={13} className="mt-0.5 shrink-0 text-success" aria-hidden="true" />
        )}
        <span className="flex-1 min-w-0">{write.notice.text}</span>
        <button type="button" onClick={() => write.setNotice(null)} aria-label="Dismiss" className="shrink-0 text-text-muted hover:text-text-base">
          <X size={13} aria-hidden="true" />
        </button>
      </div>
    );
  }
  if (write.error === null) return null;
  return (
    <div role="alert" className="mx-4 mt-3 flex items-start gap-2 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-[12px] text-text-base">
      <AlertCircle size={13} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
      <pre className="flex-1 min-w-0 whitespace-pre-wrap break-words font-sans max-h-40 overflow-y-auto custom-scrollbar">{write.error}</pre>
      <button type="button" onClick={write.clearError} aria-label="Dismiss" className="shrink-0 text-text-muted hover:text-text-base">
        <X size={13} aria-hidden="true" />
      </button>
    </div>
  );
}

/** The branch, its upstream with what there is to push and pull, the last fetch, Fetch, Pull, Sync and Push. */
function RepoHeader({ projectKey, status, tick, picker }: { projectKey: string; status: GitStatus; tick: number; picker: ReactNode }) {
  return (
    <div className="flex items-center gap-3 flex-wrap px-4 pt-4">
      {picker}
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
      <HeaderActions projectKey={projectKey} status={status} tick={tick} />
    </div>
  );
}
