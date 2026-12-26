import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AlertCircle, CheckCircle2, Circle, FolderGit2, GitPullRequest, Loader2, RefreshCw, XCircle } from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { useAgentSessionsEnabled } from "../../lib/agentSessionsSetting";
import { isArchivedSession, isSetAside, mostUrgentState, sessionState, type SessionSummary } from "../../lib/agentSessions";
import SessionDot from "../../pages/utilities/agent-sessions/SessionDot";
import { useSessionList } from "../../pages/utilities/agent-sessions/useSessionList";
import {
  ALL_PULLS,
  defaultReasons,
  filterPulls,
  mergeProjectPulls,
  ownerGroups,
  pickFromValue,
  pickValue,
  pullsInScope,
  REASONS,
  reviewSessionsFor,
  samePull,
  authorSessionFor,
  scopeId,
  shortAge,
  toggleReason,
  type InboxFilter,
  type OwnerGroup,
  type PullScope,
} from "./logic";
import { clearInbox, refreshInbox, useInboxState, usePullRequestsViewOpen } from "./inboxStore";
import { usePullRequestedToOpen } from "./openPull";
import { openProjectPulls, refreshProjectPulls, useProjectPulls } from "./projectPullsStore";
import PullDetailPane from "./PullDetailPane";
import { pullFingerprint } from "./pullPageStore";
import {
  clearToken,
  getStatus,
  saveToken,
  signInGone,
  type ChecksState,
  type GitHubStatus,
  type PullSummary,
  type ReviewDecision,
} from "./types";

const NO_SESSIONS: readonly SessionSummary[] = [];

/** How often the "Updated" label redraws. */
const AGE_TICK_MS = 60 * 1000;

const DECISION_LABEL: Record<ReviewDecision, string | null> = {
  APPROVED: "Approved",
  CHANGES_REQUESTED: "Changes requested",
  REVIEW_REQUIRED: "Review required",
  UNKNOWN: null,
};

/**
 * The Pull Requests page: every open github.com pull request that involves
 * the signed-in user, on the left, and the chosen one's detail on the
 * right. `onOpenSession` shows a project's Sessions area, after "Review
 * with agent" opened the new session. `scope` limits the list to pull
 * requests tagged with its projects, and the project picker to those
 * projects. A project scope hides the picker. No scope shows everything.
 * A change of scope closes the open pull request. `scopeNotice` shows in
 * place of the list while the scope's projects are unread, or could not be
 * read.
 *
 * With `takesOpenRequests`, the page also opens the pull requests other
 * screens ask for (see `requestOpenPull`), such as a link in a session's
 * chat. These may be outside the list or the scope. Only the Workspace's
 * Pull Requests area sets it, so one page takes each request.
 *
 * A project scope lists every open pull request in the project's
 * repositories instead, whoever it involves, from the project's own list
 * (see `projectPullsStore`) merged with the inbox. Its reason chips start
 * off, and only narrow the list.
 *
 * The inbox comes from the shared inbox store. Opening the page shows the
 * last stored list at once, as the account that fetched it, while the
 * sign-in is checked behind it. It loads the inbox only when none is stored.
 * A project's own list loads as its page opens. The background refresh
 * keeps both fresh, at the rate set in Settings > Workspace.
 */
export default function PullRequests({
  onOpenSession,
  scope,
  scopeNotice,
  takesOpenRequests = false,
}: {
  onOpenSession: (projectKey: string) => void;
  scope?: PullScope;
  scopeNotice?: { kind: "loading" } | { kind: "error"; message: string };
  takesOpenRequests?: boolean;
}) {
  const [status, setStatus] = useState<GitHubStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const stored = useInboxState();
  const [filter, setFilter] = useState<InboxFilter>(() => ({ reasons: defaultReasons(scope), pick: ALL_PULLS }));
  const [selected, setSelected] = useState<{ repo: string; number: number } | null>(null);
  const agentsEnabled = useAgentSessionsEnabled() === true;
  // The PR page is outside the Sessions area, so it reads the list itself.
  const sessions = useSessionList(agentsEnabled).sessions ?? NO_SESSIONS;

  // The open pull request belongs to the scope it was picked in, so a new
  // scope (another project or group) closes it. The chips are the user's
  // choice, so they carry over between groups. A project's page starts with
  // its own, so they reset on the way into or out of one.
  const currentScopeId = scopeId(scope);
  const inProject = scope?.kind === "project";
  const [shownScope, setShownScope] = useState({ id: currentScopeId, inProject });
  if (shownScope.id !== currentScopeId) {
    setShownScope({ id: currentScopeId, inProject });
    setSelected(null);
    if (inProject || shownScope.inProject) setFilter((f) => ({ ...f, reasons: defaultReasons(scope) }));
  }

  // The detail pane shows the pull request even when the list or scope
  // does not hold it, so a group's page can take requests too. It waits
  // while the scope is unread: the read changes the scope, which would
  // close the pull request it had just opened.
  const requested = usePullRequestedToOpen(takesOpenRequests && scopeNotice === undefined);
  const [shownRequest, setShownRequest] = useState<typeof requested>(null);
  if (requested !== shownRequest) {
    setShownRequest(requested);
    if (requested !== null) setSelected({ repo: requested.repo, number: requested.number });
  }

  // A sign-in check that failed without GitHub rejecting the token, such
  // as with no network, keeps showing the stored list as its account. So
  // does a check that has not answered yet, as it asks GitHub, which can
  // take seconds.
  const unconfirmed = status !== null && status.login === null && !signInGone(status);
  const login = status?.login ?? (unconfirmed || status === null ? (stored.inbox?.login ?? null) : null);
  const signedIn = login !== null;
  // A list fetched as another account is not shown.
  const inbox = signedIn && stored.inbox?.login === login ? stored.inbox : null;

  const projectKey = scope?.kind === "project" ? scope.key : null;
  const project = useProjectPulls(projectKey);
  const projectList = signedIn && project.list?.login === login ? project.list : null;
  const loading = stored.loading || project.loading;
  // Both lists often fail for one reason, such as no network.
  const errors = [...new Set([stored.error, project.error].filter((e) => e !== null))];

  usePullRequestsViewOpen();

  // Refreshes from this page are the user's, so they show in the Task Log.
  const loadInbox = useCallback(() => {
    void refreshInbox({ logged: true });
  }, []);

  /** Load every list the page shows. */
  const refresh = useCallback(() => {
    loadInbox();
    if (projectKey !== null) void refreshProjectPulls(projectKey);
  }, [loadInbox, projectKey]);

  /**
   * Show a new sign-in state. When the sign-in is gone, forget the stored
   * list, which belongs to the account that left.
   */
  const applyStatus = useCallback((next: GitHubStatus) => {
    if (signInGone(next)) clearInbox();
    setStatus(next);
  }, []);

  const readStatus = useCallback(async () => {
    try {
      setStatusError(null);
      applyStatus(await getStatus());
    } catch (e: unknown) {
      setStatusError(String(e));
    }
  }, [applyStatus]);

  useEffect(() => {
    void readStatus();
  }, [readStatus]);

  useEffect(() => {
    if (signedIn && projectKey !== null) openProjectPulls(projectKey);
  }, [signedIn, projectKey]);

  // The project's list was dropped while its page shows, such as after an
  // account change. A failed load has an error, so this cannot loop.
  const projectDropped = project.list === null && !project.loading && project.error === null;
  useEffect(() => {
    if (signedIn && projectKey !== null && projectDropped) void refreshProjectPulls(projectKey);
  }, [signedIn, projectKey, projectDropped]);

  // Load the inbox only when none is stored. Otherwise the stored one
  // shows, and the background refresh keeps it fresh.
  const inboxMissing = stored.inbox === null;
  useEffect(() => {
    if (signedIn && inboxMissing) loadInbox();
  }, [signedIn, inboxMissing, loadInbox]);

  // A list from another account, the project's included, means the sign-in
  // changed: read it again and load the lists, once for each pair of
  // accounts, so a sign-in that cannot be read again does not loop. The
  // pair resets once the accounts agree.
  const mismatchHandled = useRef<string | null>(null);
  useEffect(() => {
    if (!signedIn) return;
    const other = [stored.inbox?.login, project.list?.login].find((l) => l !== undefined && l !== login);
    if (other === undefined) {
      if (stored.inbox !== null) mismatchHandled.current = null;
      return;
    }
    const pair = `${other}\n${login}`;
    if (mismatchHandled.current === pair) return;
    mismatchHandled.current = pair;
    void readStatus();
    refresh();
  }, [signedIn, login, stored.inbox, project.list, refresh, readStatus]);

  // A list that loaded after an unconfirmed sign-in check shows that
  // GitHub answers again, so read the sign-in again to clear the warning.
  // Only a successful refresh moves `loadedAt`, so this cannot loop.
  const loadedAt = latestOf(stored.refreshedAt, project.refreshedAt);
  const confirmedAt = useRef(loadedAt);
  useEffect(() => {
    if (loadedAt === confirmedAt.current) return;
    confirmedAt.current = loadedAt;
    if (unconfirmed) void readStatus();
  }, [loadedAt, unconfirmed, readStatus]);

  // The stored list's account differs from the sign-in, or the sign-in
  // check failed: Refresh reads the sign-in again as well.
  const statusStale = unconfirmed || statusError !== null || (stored.inbox !== null && stored.inbox.login !== login);

  const inScope = useMemo(() => {
    if (projectKey === null) return inbox ? pullsInScope(inbox.pulls, scope) : [];
    return mergeProjectPulls(
      projectKey,
      inbox && { list: inbox, loadedAt: stored.refreshedAt ?? 0 },
      projectList && {
        list: projectList,
        loadedAt: project.refreshedAt ?? 0,
        requestedAt: project.requestedAt ?? 0,
      },
    );
  }, [inbox, scope, projectKey, projectList, stored.refreshedAt, project.refreshedAt, project.requestedAt]);

  const projectOptions = useMemo(
    () => pickerOptions(ownerGroups(inbox?.projects ?? [], inScope, scope)),
    [inbox, inScope, scope],
  );

  // A pick the scope no longer holds, such as after a change of group,
  // shows every pull request in scope.
  const pickedValue = pickValue(filter.pick);
  const pickValid = projectOptions.some((o) => o.value === pickedValue);
  const pick = pickValid ? filter.pick : ALL_PULLS;

  const shown = useMemo(
    () => filterPulls(inScope, { reasons: filter.reasons, pick }),
    [inScope, filter.reasons, pick],
  );

  // The open pull request's list entry, so its page loads again when the entry changes.
  // On a project's page that is the merged row, which the pane's data follows.
  const listed = projectKey === null ? (inbox?.pulls ?? []) : inScope;
  const selectedSummary = selected ? listed.find((p) => samePull(p, selected)) : undefined;
  const selectedFingerprint = selectedSummary ? pullFingerprint(selectedSummary) : null;

  const unreadable = projectList ? [...projectList.unreadable, ...projectList.unreadableFolders] : [];
  const skipped = projectList?.skippedCount ?? 0;
  // A cut-off inbox leaves gaps on a project's page only in what the chips know.
  const truncated =
    projectList === null
      ? inbox?.truncated === true
      : projectList.truncated || (inbox?.truncated === true && filter.reasons.length > 0);
  // The page is as old as the oldest list it shows.
  const refreshedAt =
    projectKey === null
      ? inbox && stored.refreshedAt
      : projectList && (inbox ? earliestOf(stored.refreshedAt, project.refreshedAt) : project.refreshedAt);
  const emptyNote =
    projectKey === null
      ? inbox && { kind: "text" as const, text: "No pull requests match." }
      : projectEmptyNote({
          loading,
          failed: errors.length > 0,
          // With an unreadable folder, a repository may be there after all.
          noRepository: projectList !== null && projectList.repositoryCount === 0 && unreadable.length === 0,
          complete: inbox !== null && projectList !== null && unreadable.length === 0 && skipped === 0,
          truncated,
          hidden: inScope.length > 0,
        });
  const loadingList =
    (projectKey === null ? inbox === null && loading : projectList === null && project.loading) ||
    (shown.length === 0 && emptyNote?.kind === "loading");

  if (login === null) {
    // Without a stored list there is nothing to show until the check answers.
    if (status === null) {
      return (
        <div className="flex-1 h-full flex items-center justify-center text-[12px] text-text-muted bg-bg-base">
          {statusError ? (
            <span className="text-danger">{statusError}</span>
          ) : (
            <>
              <Loader2 size={14} className="animate-spin mr-2" />
              Checking your GitHub sign-in…
            </>
          )}
        </div>
      );
    }
    return <SignIn status={status} onChanged={applyStatus} onRecheck={() => getStatus(true)} />;
  }

  return (
    <div className="flex-1 h-full flex min-w-0 min-h-0 bg-bg-base">
      <div className="w-[380px] shrink-0 flex flex-col border-r border-border-strong/40 min-h-0">
        <div className="px-4 pt-4 pb-3 space-y-3 border-b border-border-strong/40">
          <div className="flex items-center gap-2">
            <GitPullRequest size={15} className="text-text-muted" />
            <h1 className="text-[14px] font-semibold text-text-base flex-1">Pull Requests</h1>
            <UpdatedAge refreshedAt={refreshedAt} />
            <button
              onClick={() => {
                if (statusStale) void readStatus();
                refresh();
              }}
              disabled={loading}
              aria-label="Refresh"
              title="Refresh"
              className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base"
            >
              <RefreshCw size={13} className={loading ? "animate-spin" : ""} />
            </button>
          </div>
          {status !== null ? (
            <Account status={{ ...status, login }} onChanged={applyStatus} />
          ) : (
            statusError === null && (
              <div className="flex items-center text-[11px] text-text-muted">
                <Loader2 size={11} className="animate-spin mr-1.5" />
                Checking your GitHub sign-in…
              </div>
            )
          )}
          <div className="flex flex-wrap gap-1.5">
            {REASONS.map((r) => {
              const on = filter.reasons.includes(r.value);
              return (
                <button
                  key={r.value}
                  aria-pressed={on}
                  onClick={() => setFilter((f) => ({ ...f, reasons: toggleReason(f.reasons, r.value) }))}
                  className={`px-2 py-0.5 rounded-full text-[11px] border ${
                    on
                      ? "bg-brand/15 border-brand/40 text-text-base"
                      : "border-border-strong/40 text-text-muted hover:text-text-base"
                  }`}
                >
                  {r.label}
                </button>
              );
            })}
          </div>
          {scope?.kind !== "project" && (
            <FooterSelect
              label="Project"
              icon={<FolderGit2 size={12} />}
              value={pickValid ? pickedValue : ""}
              options={projectOptions}
              onChange={(next) => setFilter((f) => ({ ...f, pick: pickFromValue(next) }))}
              className="text-[12px] text-text-muted"
            />
          )}
        </div>

        {unconfirmed && (
          <div className="flex items-start gap-2 px-4 py-2 text-[12px] text-warning border-b border-border-strong/40">
            <AlertCircle size={13} className="mt-0.5 shrink-0" />
            <span className="break-words">
              Could not check your GitHub sign-in, so this is the last list that loaded. {status?.problem}
            </span>
          </div>
        )}
        {statusError && (
          <div className="flex items-start gap-2 px-4 py-2 text-[12px] text-danger border-b border-border-strong/40">
            <AlertCircle size={13} className="mt-0.5 shrink-0" />
            <span className="break-words">Could not check your GitHub sign-in. {statusError}</span>
          </div>
        )}
        {errors.map((error) => (
          <div
            key={error}
            className="flex items-start gap-2 px-4 py-2 text-[12px] text-danger border-b border-border-strong/40"
          >
            <AlertCircle size={13} className="mt-0.5 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        ))}
        {unreadable.length > 0 && (
          <div className="flex items-start gap-2 px-4 py-2 text-[12px] text-warning border-b border-border-strong/40">
            <AlertCircle size={13} className="mt-0.5 shrink-0" />
            <span className="min-w-0 break-words">Could not read the pull requests in {nameSome(unreadable)}.</span>
          </div>
        )}
        {projectList !== null && skipped > 0 && (
          <div className="flex items-start gap-2 px-4 py-2 text-[12px] text-warning border-b border-border-strong/40">
            <AlertCircle size={13} className="mt-0.5 shrink-0" />
            <span className="min-w-0 break-words">
              Not every repository was read. This project has {projectList.repositoryCount} GitHub repositories, and
              Automatic reads {projectList.repositoryCount - skipped} of them.
            </span>
          </div>
        )}
        {truncated && (
          <p className="px-4 py-2 text-[11px] text-text-muted border-b border-border-strong/40">
            Only the most recent pull requests are shown.
          </p>
        )}

        <ul className="flex-1 overflow-y-auto custom-scrollbar">
          {scopeNotice?.kind === "loading" && (
            <li className="flex items-center justify-center py-10 text-[12px] text-text-muted">
              <Loader2 size={14} className="animate-spin mr-2" />
              Reading the projects…
            </li>
          )}
          {scopeNotice?.kind === "error" && (
            <li className="flex items-start gap-2 px-4 py-4 text-[12px] text-danger">
              <AlertCircle size={13} className="mt-0.5 shrink-0" />
              <span className="break-words">{scopeNotice.message}</span>
            </li>
          )}
          {scopeNotice === undefined && loadingList && (
            <li className="flex items-center justify-center py-10 text-[12px] text-text-muted">
              <Loader2 size={14} className="animate-spin mr-2" />
              Loading pull requests…
            </li>
          )}
          {scopeNotice === undefined && shown.length === 0 && emptyNote?.kind === "text" && (
            <li className="py-10 text-center text-[12px] text-text-muted">{emptyNote.text}</li>
          )}
          {scopeNotice === undefined && shown.map((pull) => (
            <PullRow
              key={`${pull.repo}#${pull.number}`}
              pull={pull}
              active={selected?.repo === pull.repo && selected.number === pull.number}
              onSelect={() => setSelected({ repo: pull.repo, number: pull.number })}
              reviews={agentsEnabled ? reviewSessionsFor(pull, sessions) : NO_SESSIONS}
              author={agentsEnabled ? authorSessionFor(pull, sessions) : null}
            />
          ))}
        </ul>
      </div>

      {selected && login ? (
        <PullDetailPane
          key={`${selected.repo}#${selected.number}`}
          login={login}
          repo={selected.repo}
          number={selected.number}
          fingerprint={selectedFingerprint}
          agentsEnabled={agentsEnabled}
          onChanged={refresh}
          onOpenSession={onOpenSession}
          scope={scope}
          sessions={sessions}
        />
      ) : (
        <div className="flex-1 flex items-center justify-center text-[12px] text-text-muted">
          Choose a pull request to see it here.
        </div>
      )}
    </div>
  );
}

/** How many names a line lists before it counts the rest. */
const NAMES_SHOWN = 5;

/** `names` as a list, such as "a, b and 3 more". */
function nameSome(names: readonly string[]): string {
  const rest = names.length - NAMES_SHOWN;
  return rest > 0 ? `${names.slice(0, NAMES_SHOWN).join(", ")} and ${rest} more` : names.join(", ");
}

/** The later of two times, either of which may be missing. */
function latestOf(a: number | null, b: number | null): number | null {
  return a === null || b === null ? (a ?? b) : Math.max(a, b);
}

/** The earlier of two times, either of which may be missing. */
function earliestOf(a: number | null, b: number | null): number | null {
  return a === null || b === null ? (a ?? b) : Math.min(a, b);
}

/**
 * What a project's page says when no row shows. It says there are none only
 * when both lists loaded in full. `failed` means a refresh failed.
 * `noRepository` means the project's folder holds no known github.com
 * repository, so nothing was read. `complete` means both lists are held and
 * every repository was read. `hidden` means the chips hide rows. Null when
 * another line on the page already explains the gap.
 */
function projectEmptyNote({
  loading,
  failed,
  noRepository,
  complete,
  truncated,
  hidden,
}: {
  loading: boolean;
  failed: boolean;
  noRepository: boolean;
  complete: boolean;
  truncated: boolean;
  hidden: boolean;
}): { kind: "loading" } | { kind: "text"; text: string } | null {
  if (loading) return { kind: "loading" };
  if (hidden) {
    return { kind: "text", text: complete && !failed ? "No pull requests match." : "The filters hide the pull requests that loaded." };
  }
  if (failed) return null;
  if (noRepository) return { kind: "text", text: "No GitHub repository was found in this project's folder." };
  return complete && !truncated ? { kind: "text", text: "No open pull requests in this project." } : null;
}

/**
 * The project picker's choices: "All projects", then each GitHub owner as
 * a bold choice with its projects indented under it. With one owner or
 * none, the owner rows are left out and the projects list flat, as there
 * is nothing to group.
 */
function pickerOptions(groups: readonly OwnerGroup[]): { value: string; label: string; group?: boolean; indent?: boolean }[] {
  const all = { value: pickValue(ALL_PULLS), label: "All projects" };
  const project = (key: string, name: string, indent: boolean) => ({
    value: pickValue({ kind: "project", key }),
    label: name,
    indent,
  });
  if (groups.length <= 1) return [all, ...(groups[0]?.projects ?? []).map((p) => project(p.key, p.name, false))];
  return [
    all,
    ...groups.flatMap((g) => [
      { value: pickValue({ kind: "owner", owner: g.owner }), label: g.owner, group: true },
      ...g.projects.map((p) => project(p.key, p.name, true)),
    ]),
  ];
}

/**
 * When the shown list loaded, such as "Updated 4m ago". Redraws each
 * minute. Shows nothing before a list has loaded.
 */
function UpdatedAge({ refreshedAt }: { refreshedAt: number | null }) {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (refreshedAt === null) return;
    const timer = setInterval(() => setNow(new Date()), AGE_TICK_MS);
    return () => clearInterval(timer);
  }, [refreshedAt]);
  if (refreshedAt === null) return null;
  const when = new Date(refreshedAt);
  const age = shortAge(when.toISOString(), now);
  return (
    <span className="text-[11px] text-text-muted" title={`Updated ${when.toLocaleString()}`}>
      {age === "0m" ? "Updated just now" : `Updated ${age} ago`}
    </span>
  );
}

function ChecksIcon({ state }: { state: ChecksState | null }) {
  if (state === "SUCCESS") return <CheckCircle2 size={12} className="text-success" aria-label="Checks passed" />;
  if (state === "FAILURE" || state === "ERROR") return <XCircle size={12} className="text-danger" aria-label="Checks failed" />;
  if (state === "PENDING" || state === "EXPECTED") return <Circle size={12} className="text-warning" aria-label="Checks running" />;
  return null;
}

/**
 * One pull request in the list. `reviews` are its agent review sessions:
 * when there are any, an "Agent review" tag shows, with the dot of the most
 * urgent running one. `author` is the session that opened it, if any: a
 * "Opened by session" tag shows, with its dot while it is not archived, paused or on hold.
 */
function PullRow({
  pull,
  active,
  onSelect,
  reviews,
  author,
}: {
  pull: PullSummary;
  active: boolean;
  onSelect: () => void;
  reviews: readonly SessionSummary[];
  author: SessionSummary | null;
}) {
  const decision = pull.reviewDecision ? DECISION_LABEL[pull.reviewDecision] : null;
  const reviewState = mostUrgentState(reviews.filter((s) => !isSetAside(s)).map(sessionState));
  const authorState =
    author && !isSetAside(author) && !isArchivedSession(author) ? mostUrgentState([sessionState(author)]) : null;
  return (
    <li>
      <button
        onClick={onSelect}
        className={`w-full text-left px-4 py-2.5 border-b border-border-strong/40 space-y-1 ${
          active ? "bg-bg-sidebar" : "hover:bg-bg-sidebar/60"
        }`}
      >
        <div className="flex items-center gap-1.5 text-[11px] text-text-muted">
          <span className="truncate">
            {pull.repo} #{pull.number}
          </span>
          <ChecksIcon state={pull.checks} />
          <span className="ml-auto shrink-0">{shortAge(pull.updatedAt)}</span>
        </div>
        <div className="flex items-start gap-2">
          {pull.author?.avatarUrl && (
            <img src={pull.author.avatarUrl} alt={pull.author.login} className="w-4 h-4 rounded-full mt-0.5 shrink-0" />
          )}
          <span className="text-[12.5px] text-text-base leading-snug">{pull.title}</span>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 text-[10.5px]">
          {pull.isDraft && <span className="px-1.5 rounded bg-bg-input text-text-muted">Draft</span>}
          {decision && <span className="px-1.5 rounded bg-bg-input text-text-muted">{decision}</span>}
          {author && (
            <span data-author-session title={author.title ?? undefined} className="px-1.5 rounded bg-bg-input text-text-muted">
              {authorState !== null && (
                <span className="mr-1">
                  <SessionDot state={authorState} />
                </span>
              )}
              Opened by session
            </span>
          )}
          {reviews.length > 0 && (
            <span data-agent-review className="px-1.5 rounded bg-bg-input text-text-muted">
              {reviewState !== null && (
                <span className="mr-1">
                  <SessionDot state={reviewState} />
                </span>
              )}
              Agent review
            </span>
          )}
          {pull.projects.map((p) => (
            <span key={`${p.key}/${p.repository ?? ""}`} className="px-1.5 rounded bg-brand/10 text-text-base">
              {p.name}
            </span>
          ))}
        </div>
      </button>
    </li>
  );
}

const SOURCE_LABEL = { gh: "GitHub CLI", token: "saved token", none: "" } as const;

function Account({ status, onChanged }: { status: GitHubStatus; onChanged: (s: GitHubStatus) => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const disconnect = async () => {
    setBusy(true);
    setError(null);
    try {
      onChanged(await clearToken());
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="text-[11px] text-text-muted">
      Signed in as <span className="text-text-base">{status.login}</span> through the {SOURCE_LABEL[status.source]}.
      {status.source === "token" && (
        <button onClick={() => void disconnect()} disabled={busy} className="ml-2 text-brand hover:underline">
          Disconnect
        </button>
      )}
      {error && <p className="text-danger">{error}</p>}
    </div>
  );
}

function SignIn({
  status,
  onChanged,
  onRecheck,
}: {
  status: GitHubStatus;
  onChanged: (s: GitHubStatus) => void;
  onRecheck: () => Promise<GitHubStatus>;
}) {
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const recheck = async () => {
    setBusy(true);
    setError(null);
    try {
      onChanged(await onRecheck());
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const next = await saveToken(token);
      setToken("");
      onChanged(next);
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex-1 h-full overflow-y-auto custom-scrollbar p-8 bg-bg-base">
      <div className="max-w-xl mx-auto space-y-5">
        <div className="flex items-start gap-4">
          <div className="p-3 rounded-xl bg-brand/10 border border-brand/20 shrink-0">
            <GitPullRequest size={20} className="text-brand" />
          </div>
          <div>
            <h1 className="text-2xl font-semibold text-text-base mb-2">Pull Requests</h1>
            <p className="text-text-muted text-[13px] leading-relaxed">
              Connect to GitHub to see the open pull requests that involve you.
            </p>
          </div>
        </div>

        {status.problem && (
          <div className="flex items-start gap-2 text-[12px] text-danger">
            <AlertCircle size={13} className="mt-0.5 shrink-0" />
            <span>{status.problem}</span>
          </div>
        )}

        <div className="bg-bg-input border border-border-strong/40 rounded-lg p-4 space-y-2">
          <p className="text-[13px] text-text-base font-medium">Use the GitHub CLI</p>
          <p className="text-[12px] text-text-muted">
            {status.ghInstalled
              ? "Sign in to the GitHub CLI in a terminal, then choose Check again."
              : "Install the GitHub CLI and sign in from a terminal, then choose Check again."}
          </p>
          <div className="flex items-center gap-2">
            <code className="inline-block text-[12px] px-3 py-1.5 rounded-md bg-bg-base border border-border-strong/40 text-text-base font-mono">
              gh auth login
            </code>
            <button
              onClick={() => void recheck()}
              disabled={busy}
              className="px-3 py-1.5 rounded-md text-[12px] border border-border-strong/40 text-text-base hover:bg-surface-hover disabled:opacity-40"
            >
              Check again
            </button>
          </div>
        </div>

        <div className="bg-bg-input border border-border-strong/40 rounded-lg p-4 space-y-2">
          <p className="text-[13px] text-text-base font-medium">Or use a personal access token</p>
          <p className="text-[12px] text-text-muted">
            The token needs read access to pull requests. To review and merge, it also needs write access. Automatic
            keeps it in your system keychain.
          </p>
          <div className="flex gap-2">
            <input
              type="password"
              aria-label="Personal access token"
              autoComplete="off"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              placeholder="github_pat_…"
              className="flex-1 rounded-md bg-bg-base border border-border-strong/40 px-3 py-1.5 text-[12px] text-text-base focus:outline-none"
            />
            <button
              onClick={() => void save()}
              disabled={busy || token.trim() === ""}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40"
            >
              {busy && <Loader2 size={12} className="animate-spin" />}
              Save
            </button>
          </div>
          {error && <p className="text-[12px] text-danger">{error}</p>}
        </div>
      </div>
    </div>
  );
}
