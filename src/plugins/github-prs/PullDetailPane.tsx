import { uiText } from "../../lib/i18n";
import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import {
  AlertCircle,
  Bot,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Circle,
  ExternalLink,
  GitMerge,
  Loader2,
  MessageSquare,
  MinusCircle,
  XCircle,
} from "lucide-react";
import { MarkdownPreview } from "../../components/MarkdownPreview";
import { FooterSelect } from "../../components/FooterSelect";
import { openExternalUrl } from "../../lib/externalLinks";
import { TrustReview } from "../../pages/utilities/agent-sessions/NewSession";
import { MemoryDialog } from "../../pages/utilities/agent-sessions/rail/SaveMemoryDialog";
import { SelectionMenu } from "../../pages/utilities/agent-sessions/rail/SelectionMenu";
import { useProjectMemoryRecord } from "../../pages/utilities/agent-sessions/rail/useRailSources";
import { appendToMessage, quoteText } from "../../lib/contextRail";
import type { SessionSummary } from "../../lib/agentSessions";
import SessionStatus from "../../pages/utilities/agent-sessions/SessionStatus";
import { useAgentSessions } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import DiffBodyView from "../../pages/utilities/agent-sessions/changes/DiffBodyView";
import { parsePatch } from "../../pages/utilities/agent-sessions/changes/diffLayout";
import {
  canFixWithAgent,
  MERGE_LABELS,
  mergeQuestion,
  reviewProject,
  reviewSessionsFor,
  authorSessionFor,
  reviewStepLabel,
  type PullScope,
} from "./logic";
import { applyPullDetail, markPullMerged } from "./inboxStore";
import { openPull, usePullPage } from "./pullPageStore";
import {
  mergePull,
  submitReview,
  type CheckOutcome,
  type MergeMethod,
  type PullDetail,
  type PullFile,
  type PullFiles,
  type ProjectTag,
  type ReviewEvent,
} from "./types";
import { fixKey, forgetReviewRun, reviewKey } from "./reviewStore";
import { useReviewWithAgent } from "./useReviewWithAgent";

/** Marks the pull request text (description, review bodies) whose selection offers the selection menu. */
export const PULL_TEXT_ATTR = "data-pull-text";

/** The memory `source` for a memory saved from a pull request, such as `github-pr:acme/app#135`. */
export function pullMemorySource(repo: string, number: number): string {
  return `github-pr:${repo}#${number}`;
}

type Tab = "overview" | "files";

const OUTCOME_ICON: Record<CheckOutcome, { icon: typeof Circle; className: string; label: string }> = {
  success: { icon: CheckCircle2, className: "text-success", get label() { return uiText("Passed"); } },
  failure: { icon: XCircle, className: "text-danger", get label() { return uiText("Failed"); } },
  pending: { icon: Circle, className: "text-warning", get label() { return uiText("Running"); } },
  neutral: { icon: MinusCircle, className: "text-text-muted", get label() { return uiText("Neutral"); } },
  skipped: { icon: MinusCircle, className: "text-text-muted", get label() { return uiText("Skipped"); } },
};

const REVIEW_STATE_LABEL: Record<string, string> = {
  APPROVED: "Approved",
  CHANGES_REQUESTED: "Requested changes",
  COMMENTED: "Commented",
  DISMISSED: "Dismissed",
  PENDING: "Pending",
};

const sectionLabel = "text-[11px] font-semibold uppercase tracking-wide text-text-muted";
const panel = "bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden";
const button =
  "flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] border border-border-strong/40 text-text-base hover:bg-surface-hover disabled:opacity-40";
const primary =
  "flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40";

/**
 * The detail of one pull request: Overview (description, checks, reviews)
 * and Files (each file's diff, collapsible), with Review, plus Open on
 * GitHub, Review with agent and Merge in the header. `agentsEnabled` shows Review with agent,
 * for a repository that belongs to a project. When GitHub reports
 * conflicts, Merge is turned off and, with agents on, Fix with agent starts
 * a session that merges the base branch, resolves the conflicts and pushes.
 * `onChanged` runs after a review or merge, so the list refreshes. Before
 * that, the list's row takes the pull request's new state, and a merged
 * one leaves the list at once. With `scope`, Review with agent
 * starts in a project in scope when the pull request is tagged with one.
 * While agents are on, the agent review and fix sessions of the pull request in
 * `sessions` show under the buttons, each with its state and an Open
 * button that shows it in its project's Sessions area.
 *
 * The page comes from the cached pull request pages, so a preloaded one
 * shows at once. It loads again in the background when it is older than
 * its list entry (`fingerprint`, null outside the list) or a minute old.
 * `login` is the account the list was fetched as.
 *
 * The text is selectable. Text selected in the description or a review
 * offers the same menu as a session's chat: Save as memory and Open in new
 * session, in the project Review with agent would use (the second only
 * with agents on), and Quote in message, which quotes it in the review box
 * of an open pull request.
 *
 * Mount one per pull request (key it by `repo#number`), so a review, merge
 * or agent run still going when the user picks another pull request can
 * never report on, or act for, the new one. An agent run is kept in the
 * review store, so it shows again when the user comes back to its pull
 * request.
 */
export default function PullDetailPane({
  login,
  repo,
  number,
  fingerprint,
  agentsEnabled,
  onChanged,
  onOpenSession,
  scope,
  sessions,
}: {
  login: string;
  repo: string;
  number: number;
  fingerprint: string | null;
  agentsEnabled: boolean;
  onChanged: () => void;
  onOpenSession: (projectKey: string) => void;
  /** The projects the page is limited to. "Review with agent" prefers one of them. */
  scope?: PullScope;
  /** The saved agent sessions. The pane lists the ones that review this pull request. */
  sessions: readonly SessionSummary[];
}) {
  const page = usePullPage(login, repo, number);
  const detail = page?.detail ?? null;
  const files = page?.files ?? null;
  const error = page?.detailError ?? null;
  const filesError = page?.filesError ?? null;
  const [tab, setTab] = useState<Tab>("overview");
  const [notice, setNotice] = useState<string | null>(null);
  const agent = useReviewWithAgent(reviewKey(repo, number), onOpenSession);
  const fixer = useReviewWithAgent(fixKey(repo, number), onOpenSession, "fix");
  const closed = page?.detail ? page.detail.state !== "OPEN" : false;
  const { startDraft } = useAgentSessions();
  const paneRef = useRef<HTMLDivElement>(null);
  const reviewBoxRef = useRef<HTMLTextAreaElement>(null);
  // The review text lives here, so Quote in message can add to it.
  const [reviewBody, setReviewBody] = useState("");
  const [memoryText, setMemoryText] = useState<string | null>(null);

  // A merged or closed pull request needs no review or fix: each run's
  // messages, trust review and worktree record go.
  useEffect(() => {
    if (closed && agent.step === null) forgetReviewRun(reviewKey(repo, number));
  }, [closed, agent.step, repo, number]);
  useEffect(() => {
    if (closed && fixer.step === null) forgetReviewRun(fixKey(repo, number));
  }, [closed, fixer.step, repo, number]);

  useEffect(() => {
    void openPull(login, repo, number, fingerprint);
  }, [login, repo, number, fingerprint]);

  // The list's row follows each detail that loads, so a merge or review
  // shows there without waiting for a list refresh. A merged or closed
  // pull request leaves the list.
  useEffect(() => {
    if (detail) applyPullDetail(login, detail);
  }, [login, detail]);

  /** Load the whole page again now, such as after a review or a merge. */
  const reload = () => void openPull(login, repo, number, fingerprint, true);

  const afterChange = (message: string) => {
    setNotice(message);
    reload();
    onChanged();
  };

  const afterMerge = (message: string) => {
    markPullMerged(login, repo, number);
    afterChange(message);
  };

  if (error && !detail) {
    return (
      <div className="flex-1 p-6">
        <ErrorLine text={error} />
      </div>
    );
  }
  if (!detail) {
    return (
      <div className="flex-1 flex items-center justify-center text-[12px] text-text-muted">
        <Loader2 size={14} className="animate-spin mr-2" />
        {uiText("Loading the pull request…")}
      </div>
    );
  }

  const agentProject = reviewProject(detail.projects, scope);
  const open = detail.state === "OPEN";
  const reviews = reviewSessionsFor(detail, sessions);
  const author = authorSessionFor(detail, sessions);

  const quote = (text: string) => {
    setReviewBody((current) => appendToMessage(current, quoteText(text)));
    setTab("overview");
    reviewBoxRef.current?.focus();
  };
  const startSession = (project: ProjectTag) => (text: string) => {
    startDraft(project.key, text);
    onOpenSession(project.key);
  };

  return (
    // The app body is select-none, so the pull request opts back in.
    <div ref={paneRef} className="relative flex-1 flex flex-col min-w-0 min-h-0 select-text">
      <div className="px-6 pt-5 pb-3 border-b border-border-strong/40 space-y-2">
        <div className="text-[12px] text-text-muted">
          {detail.repo} #{detail.number} · {detail.headRef} → {detail.baseRef}
          {detail.isDraft && <span className="ml-2 px-1.5 rounded bg-bg-sidebar">{uiText("Draft")}</span>}
          {!open && <span className="ml-2 px-1.5 rounded bg-bg-sidebar">{detail.state === "MERGED" ? uiText("Merged") : uiText("Closed")}</span>}
        </div>
        <h2 className="text-[16px] font-semibold text-text-base">{detail.title}</h2>
        <HeaderActions
          key={detail.headRefOid}
          detail={detail}
          open={open}
          agent={agent}
          agentProject={agentsEnabled && open ? agentProject : null}
          fixer={fixer}
          fixProject={agentsEnabled && canFixWithAgent(detail) ? agentProject : null}
          onMerged={afterMerge}
          onStale={reload}
        />
        {agentsEnabled && author && (
          <LinkedSessions
            label={uiText("Opened by")}
            fallbackTitle="Session"
            sessions={[author]}
            projects={detail.projects}
            onOpenSession={onOpenSession}
          />
        )}
        {agentsEnabled && reviews.length > 0 && (
          <LinkedSessions
            label={uiText("Agent sessions")}
            fallbackTitle="Agent session"
            sessions={reviews}
            projects={detail.projects}
            onOpenSession={onOpenSession}
          />
        )}
        {error && <ErrorLine text={`Could not load the latest version, so this is the last one that loaded. ${error}`} />}
        {notice && <p className="text-[12px] text-success">{notice}</p>}
        {agentsEnabled && open && <AgentRunStatus run={agent} />}
        {agentsEnabled && open && <AgentRunStatus run={fixer} />}
        <div className="flex gap-1 pt-1" role="tablist">
          {(["overview", "files"] as Tab[]).map((t) => (
            <button
              key={t}
              role="tab"
              aria-selected={tab === t}
              onClick={() => setTab(t)}
              className={`px-3 py-1 rounded-md text-[12px] ${
                tab === t ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
              }`}
            >
              {t === "overview" ? uiText("Overview") : uiText("Files ({0})", detail.changedFiles)}
            </button>
          ))}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto custom-scrollbar px-6 py-4 space-y-5">
        {tab === "overview" ? (
          <>
            <Overview detail={detail} />
            {open && (
              <ReviewForm
                detail={detail}
                body={reviewBody}
                onBodyChange={setReviewBody}
                boxRef={reviewBoxRef}
                onSubmitted={(event) =>
                  afterChange(event === "APPROVE" ? "Approved." : event === "COMMENT" ? "Comment posted." : "Changes requested.")
                }
              />
            )}
          </>
        ) : (
          <FilesView files={files} error={filesError} />
        )}
      </div>
      <SelectionMenu
        container={paneRef}
        conversation={paneRef}
        blockAttr={PULL_TEXT_ATTR}
        onSave={agentProject ? setMemoryText : null}
        onQuote={open ? quote : null}
        onNewSession={agentsEnabled && agentProject ? startSession(agentProject) : null}
      />
      {memoryText !== null && agentProject && (
        <PullMemoryDialog
          text={memoryText}
          project={agentProject}
          source={pullMemorySource(detail.repo, detail.number)}
          onSaved={(key) => setNotice(uiText("Saved as memory in {0}: {1}", agentProject.name, key))}
          onClose={() => setMemoryText(null)}
        />
      )}
    </div>
  );
}

/** Save text from the pull request as a memory of `project`, checking the key against its memories. */
function PullMemoryDialog({
  text,
  project,
  source,
  onSaved,
  onClose,
}: {
  text: string;
  project: ProjectTag;
  source: string;
  onSaved: (key: string) => void;
  onClose: () => void;
}) {
  const [memories, reloadMemories] = useProjectMemoryRecord(project.key, true);
  return (
    <MemoryDialog
      text={text}
      onClose={onClose}
      target={{ projectKey: project.key, source, memories, reloadMemories, onSaved }}
    />
  );
}

type AgentRun = ReturnType<typeof useReviewWithAgent>;

/** An agent run's last error or notice, with Dismiss, and its trust review while one waits. */
function AgentRunStatus({ run }: { run: AgentRun }) {
  return (
    <>
      {(run.error || run.notice) && (
        <div className="flex items-start gap-3">
          <div className="flex-1 min-w-0 space-y-1">
            {run.error && <ErrorLine text={run.error} />}
            {run.notice && <p className="text-[12px] text-warning whitespace-pre-line">{run.notice}</p>}
          </div>
          <button className="text-[12px] text-text-muted hover:text-text-base" onClick={run.clearMessages}>
            {uiText("Dismiss")}
          </button>
        </div>
      )}
      {run.review && (
        <TrustReview
          trust={run.review}
          busy={run.busy}
          onTrust={() => void run.trustAndStart()}
          onCancel={run.cancelTrust}
        />
      )}
    </>
  );
}

/**
 * The header button row: Open on GitHub, Review with agent (when
 * `agentProject` is set) and, on the right, Fix with agent (when
 * `fixProject` is set), the merge method and Merge.
 * Merge warnings, errors and the confirm step show under the row.
 * Merge shows only for an open pull request the viewer can merge.
 */
function HeaderActions({
  detail,
  open,
  agent,
  agentProject,
  fixer,
  fixProject,
  onMerged,
  onStale,
}: {
  detail: PullDetail;
  open: boolean;
  agent: AgentRun;
  agentProject: ReturnType<typeof reviewProject>;
  fixer: AgentRun;
  fixProject: ReturnType<typeof reviewProject>;
  onMerged: (message: string) => void;
  onStale: () => void;
}) {
  const merge = useMerge(detail, onMerged, onStale);
  const mergeReady = open && detail.viewerCanMerge && merge.method ? { ...merge, method: merge.method } : null;

  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <button className={button} onClick={() => void openExternalUrl(detail.url)}>
          <ExternalLink size={12} />
          {uiText("Open on GitHub")}
        </button>
        {agentProject && (
          <button
            className={button}
            disabled={agent.busy}
            onClick={() => void agent.reviewWithAgent(detail, agentProject)}
            title={uiText("Starts an agent session in {0}, in a new worktree", agentProject.name)}
          >
            {agent.step ? <Loader2 size={12} className="animate-spin" /> : <Bot size={12} />}
            {agent.step ? reviewStepLabel(agent.step, detail.number) : uiText("Review with agent")}
          </button>
        )}
        {(mergeReady || fixProject) && (
          <div className="ml-auto flex items-center gap-2">
            {fixProject && (
              <button
                className={button}
                disabled={fixer.busy}
                onClick={() => void fixer.reviewWithAgent(detail, fixProject)}
                title={uiText("Starts an agent session in {0}, in a new worktree, that merges {1} into this branch, resolves the conflicts and pushes the result", fixProject.name, detail.baseRef)}
              >
                {fixer.step ? <Loader2 size={12} className="animate-spin" /> : <Bot size={12} />}
                {fixer.step ? reviewStepLabel(fixer.step, detail.number) : uiText("Fix with agent")}
              </button>
            )}
            {mergeReady && <MergeButtons detail={detail} merge={mergeReady} />}
          </div>
        )}
      </div>
      {mergeReady && <MergeStatus detail={detail} merge={mergeReady} />}
    </>
  );
}

/**
 * Agent sessions linked to the open pull request, under heading `label`:
 * the session that opened it, or the sessions that review or fix it. Each
 * shows its title (`fallbackTitle` when it has none), a state line as in
 * the session list, and Open, which opens the session in its project's
 * Sessions area. A session saved under a project name opens the tagged
 * project of that name.
 */
function LinkedSessions({
  label,
  fallbackTitle,
  sessions,
  projects,
  onOpenSession,
}: {
  label: string;
  fallbackTitle: string;
  sessions: readonly SessionSummary[];
  projects: readonly ProjectTag[];
  onOpenSession: (projectKey: string) => void;
}) {
  const { open, agentLabel } = useAgentSessions();
  const [error, setError] = useState<string | null>(null);
  const show = async (session: SessionSummary) => {
    setError(null);
    try {
      await open(session.id);
      onOpenSession(projects.find((p) => p.name === session.project)?.key ?? session.project);
    } catch (e: unknown) {
      setError(uiText("Could not open the session: {0}", String(e)));
    }
  };
  return (
    <section aria-label={label} className="pt-1 space-y-1">
      <div className={sectionLabel}>{label}</div>
      <ul className={`${panel} divide-y divide-border-strong/40`}>
        {sessions.map((session) => (
          <li key={session.id} data-linked-session={session.id} className="flex items-center gap-3 px-3 py-1.5">
            <div className="min-w-0 flex-1">
              <div className="text-[12px] text-text-base truncate">{session.title ?? fallbackTitle}</div>
              <SessionStatus session={session}>
                {agentLabel(session.agent)}
                {!session.running && uiText(" · Not running")}
              </SessionStatus>
            </div>
            <button className={button} onClick={() => void show(session)}>
              {uiText("Open")}
            </button>
          </li>
        ))}
      </ul>
      {error && <ErrorLine text={error} />}
    </section>
  );
}

function ErrorLine({ text }: { text: string }) {
  return (
    <div className="flex items-start gap-2 text-[12px] text-danger">
      <AlertCircle size={13} className="mt-0.5 shrink-0" />
      <span className="break-words whitespace-pre-line">{text}</span>
    </div>
  );
}

function Overview({ detail }: { detail: PullDetail }) {
  return (
    <>
      <section className="space-y-2">
        <div className={sectionLabel}>{uiText("Description")}</div>
        <div className={`${panel} p-4`}>
          {detail.body.trim() ? (
            <div {...{ [PULL_TEXT_ATTR]: "" }}>
              <MarkdownPreview content={detail.body} />
            </div>
          ) : (
            <p className="text-[12px] text-text-muted">{uiText("No description.")}</p>
          )}
        </div>
      </section>

      <section className="space-y-2">
        <div className={sectionLabel}>{uiText("Checks")}</div>
        <div className={panel}>
          {detail.checks.length === 0 ? (
            <p className="px-4 py-3 text-[12px] text-text-muted">{uiText("No checks ran on this commit.")}</p>
          ) : (
            <ul className="divide-y divide-border-strong/40">
              {detail.checks.map((check, i) => {
                const { icon: Icon, className, label } = OUTCOME_ICON[check.outcome];
                return (
                  <li key={i} className="flex items-center gap-2 px-4 py-2 text-[12px]">
                    <Icon size={13} className={`shrink-0 ${className}`} aria-label={label} />
                    <span className="text-text-base truncate">{check.name}</span>
                    {check.description && <span className="text-text-muted truncate">{check.description}</span>}
                    {check.url && (
                      <button
                        className="ml-auto shrink-0 text-text-muted hover:text-text-base"
                        onClick={() => void openExternalUrl(check.url!)}
                        aria-label={uiText("Open {0}", check.name)}
                      >
                        <ExternalLink size={11} />
                      </button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          {detail.checksTruncated && (
            <p className="px-4 py-2 text-[11px] text-text-muted border-t border-border-strong/40">
              {uiText("Some checks are not shown. Open the pull request on GitHub to see them all.")}
            </p>
          )}
        </div>
      </section>

      <section className="space-y-2">
        <div className={sectionLabel}>{uiText("Reviews")}</div>
        <div className={panel}>
          {detail.reviews.length === 0 ? (
            <p className="px-4 py-3 text-[12px] text-text-muted">{uiText("No reviews yet.")}</p>
          ) : (
            <ul className="divide-y divide-border-strong/40">
              {detail.reviews.map((review, i) => (
                <li key={i} className="px-4 py-2 space-y-1">
                  <div className="flex items-center gap-2 text-[12px]">
                    {review.author?.avatarUrl && (
                      <img src={review.author.avatarUrl} alt="" className="w-4 h-4 rounded-full" />
                    )}
                    <span className="text-text-base">{review.author?.login ?? uiText("Someone")}</span>
                    <span className="text-text-muted">{REVIEW_STATE_LABEL[review.state] ?? review.state}</span>
                  </div>
                  {review.body.trim() && (
                    <div {...{ [PULL_TEXT_ATTR]: "" }}>
                      <MarkdownPreview content={review.body} className="text-[12px]" />
                    </div>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>
    </>
  );
}

const REVIEW_OPTIONS: { value: ReviewEvent; label: string }[] = [
  { value: "COMMENT", get label() { return uiText("Comment"); } },
  { value: "APPROVE", get label() { return uiText("Approve"); } },
  { value: "REQUEST_CHANGES", get label() { return uiText("Request changes"); } },
];

/** The review box and submit. `body` is held by the pane, so quoted text can be added to it. */
function ReviewForm({
  detail,
  body,
  onBodyChange: setBody,
  boxRef,
  onSubmitted,
}: {
  detail: PullDetail;
  body: string;
  onBodyChange: (body: string) => void;
  boxRef: RefObject<HTMLTextAreaElement | null>;
  onSubmitted: (event: ReviewEvent) => void;
}) {
  const [event, setEvent] = useState<ReviewEvent>("COMMENT");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // GitHub does not let authors approve or request changes on their own pull request.
  const options = detail.viewerDidAuthor ? REVIEW_OPTIONS.filter((o) => o.value === "COMMENT") : REVIEW_OPTIONS;
  const needsBody = event !== "APPROVE";

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await submitReview(detail.repo, detail.number, event, body, detail.headRefOid);
      setBody("");
      onSubmitted(event);
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="space-y-2">
      <div className={sectionLabel}>{uiText("Review")}</div>
      <div className={`${panel} p-3 space-y-2`}>
        <textarea
          ref={boxRef}
          aria-label={uiText("Review comment")}
          value={body}
          onChange={(e) => setBody(e.target.value)}
          placeholder={needsBody ? uiText("Write your review") : uiText("Add a comment (optional)")}
          rows={4}
          className="w-full rounded-md bg-bg-base border border-border-strong/40 px-3 py-2 text-[12px] text-text-base resize-y focus:outline-none"
        />
        {error && <ErrorLine text={error} />}
        <div className="flex items-center justify-end gap-2">
          <FooterSelect
            label={uiText("Review type")}
            value={event}
            options={options}
            onChange={setEvent}
            align="end"
            className="text-[12px] text-text-muted"
          />
          <button
            className={primary}
            disabled={busy || (needsBody && body.trim() === "")}
            onClick={() => void submit()}
          >
            {busy ? <Loader2 size={12} className="animate-spin" /> : <MessageSquare size={12} />}
            {uiText("Submit review")}
          </button>
        </div>
      </div>
    </section>
  );
}

/** GitHub's refusal when the head moved since the pull request was opened. */
const CHANGED_SINCE_OPENED = "changed after you opened it";

/**
 * Merge state for one pull request: the chosen method, the confirm step, and
 * the merge call. `onMerged` runs after GitHub merges it. `onStale` runs when
 * the pull request moved on, so the caller reloads it and a merge uses the new head.
 */
function useMerge(detail: PullDetail, onMerged: (message: string) => void, onStale: () => void) {
  const [method, setMethod] = useState<MergeMethod | undefined>(detail.mergeMethods[0]);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const merge = async (chosen: MergeMethod) => {
    setBusy(true);
    setError(null);
    try {
      const outcome = await mergePull(detail.repo, detail.number, chosen, detail.headRefOid);
      setConfirming(false);
      if (outcome.merged) onMerged("Merged.");
      else setError(outcome.message || uiText("GitHub did not merge the pull request."));
    } catch (e: unknown) {
      // Confirming again would only repeat the same refusal.
      setConfirming(false);
      const message = String(e);
      setError(message);
      if (message.includes(CHANGED_SINCE_OPENED)) onStale();
    } finally {
      setBusy(false);
    }
  };

  return { method, setMethod, confirming, setConfirming, busy, error, merge };
}

type MergeState = ReturnType<typeof useMerge>;

/**
 * The merge method picker and the Merge button, for the header button row.
 * Merge is off while GitHub reports conflicts, since GitHub would refuse it.
 */
function MergeButtons({ detail, merge }: { detail: PullDetail; merge: MergeState & { method: MergeMethod } }) {
  const conflicting = detail.mergeable === "CONFLICTING";
  return (
    <>
      <FooterSelect
        label={uiText("Merge method")}
        value={merge.method}
        options={detail.mergeMethods.map((m) => ({ value: m, label: MERGE_LABELS[m] }))}
        onChange={merge.setMethod}
        align="end"
        className="text-[12px] text-text-muted"
      />
      <button
        className={primary}
        disabled={merge.confirming || conflicting}
        onClick={() => merge.setConfirming(true)}
        title={conflicting ? uiText("This branch has conflicts with {0}. Resolve them before merging.", detail.baseRef) : undefined}
      >
        <GitMerge size={12} />
        {uiText("Merge")}
      </button>
    </>
  );
}

/** Merge warnings, the last merge error and the confirm step, shown under the header button row. */
function MergeStatus({ detail, merge }: { detail: PullDetail; merge: MergeState & { method: MergeMethod } }) {
  return (
    <>
      {detail.mergeable === "CONFLICTING" && (
        <p className="text-[12px] text-warning">{uiText("This branch has conflicts with")} {detail.baseRef}{uiText(". GitHub will refuse to merge it.")}</p>
      )}
      {detail.isDraft && <p className="text-[12px] text-warning">{uiText("This is a draft. GitHub will refuse to merge it.")}</p>}
      {merge.error && <ErrorLine text={merge.error} />}
      {merge.confirming && detail.mergeable !== "CONFLICTING" && (
        <div className={`${panel} p-3`}>
          <MergeConfirm
            repo={detail.repo}
            number={detail.number}
            method={merge.method}
            busy={merge.busy}
            onConfirm={() => void merge.merge(merge.method)}
            onCancel={() => merge.setConfirming(false)}
          />
        </div>
      )}
    </>
  );
}

/** Asks the user to confirm a merge, naming the repository, number and method. */
export function MergeConfirm({
  repo,
  number,
  method,
  busy,
  onConfirm,
  onCancel,
}: {
  repo: string;
  number: number;
  method: MergeMethod;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <div role="alertdialog" aria-label={uiText("Confirm merge")} className="space-y-2">
      <p className="text-[12px] text-text-base">{mergeQuestion(repo, number, method)}</p>
      <p className="text-[11px] text-text-muted">{uiText("GitHub refuses the merge if the pull request changed since you opened it.")}</p>
      <div className="flex justify-end gap-2">
        <button className={button} disabled={busy} onClick={onCancel}>
          {uiText("Cancel")}
        </button>
        <button className={primary} disabled={busy} onClick={onConfirm}>
          {busy && <Loader2 size={12} className="animate-spin" />}
          {uiText("Confirm merge")}
        </button>
      </div>
    </div>
  );
}

/** The files, or why they did not load. Files that loaded before stay, with the error above them. */
function FilesView({ files, error }: { files: PullFiles | null; error: string | null }) {
  if (error && !files) return <ErrorLine text={error} />;
  if (!files) {
    return (
      <div className="flex items-center text-[12px] text-text-muted">
        <Loader2 size={14} className="animate-spin mr-2" />
        {uiText("Loading files…")}
      </div>
    );
  }
  return (
    <div className="space-y-3">
      {error && <ErrorLine text={`Could not load the latest files, so these are the last ones that loaded. ${error}`} />}
      {files.truncated && (
        <p className="text-[12px] text-warning">
          {uiText("Some files or diffs are not shown, because they are binary or too large. Open the pull request on GitHub to see them.")}
        </p>
      )}
      {files.files.map((file) => (
        <FileDiff key={file.filename} file={file} fileCount={files.files.length} />
      ))}
    </div>
  );
}

/** Diffs larger than this start collapsed, so a big pull request opens quickly. */
const OPEN_PATCH_LIMIT = 20_000;
/** Past this many files, every diff starts collapsed. */
const OPEN_FILE_LIMIT = 30;

/** Whether a file's diff starts open. Pure, for tests. */
export function startsOpen(file: PullFile, fileCount: number): boolean {
  return fileCount <= OPEN_FILE_LIMIT && (file.patch?.length ?? 0) <= OPEN_PATCH_LIMIT;
}

function FileDiff({ file, fileCount }: { file: PullFile; fileCount: number }) {
  const [open, setOpen] = useState(() => startsOpen(file, fileCount));
  return (
    <div className={panel}>
      <button
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        className="w-full flex items-center gap-2 px-3 py-2 text-[12px] text-left hover:bg-surface-hover"
      >
        {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        <span className="font-mono text-text-base truncate">
          {file.previousFilename ? `${file.previousFilename} → ${file.filename}` : file.filename}
        </span>
        <span className="ml-auto shrink-0 text-success">+{file.additions}</span>
        <span className="shrink-0 text-danger">−{file.deletions}</span>
      </button>
      {open && <FilePatch path={file.filename} patch={file.patch} />}
    </div>
  );
}

/** A file's GitHub patch in the shared diff view, or why it cannot show. */
function FilePatch({ path, patch }: { path: string; patch: string | null }) {
  const parsed = useMemo(() => {
    if (patch === null) return null;
    try {
      return { hunks: parsePatch(patch), error: null };
    } catch (err) {
      // parsePatch throws only on a malformed hunk header; show that rather than wrong line numbers.
      return { hunks: [], error: err instanceof Error ? err.message : String(err) };
    }
  }, [patch]);
  if (parsed === null) {
    return <p className="px-3 py-2 text-[11px] text-text-muted border-t border-border-strong/40">{uiText("No diff to show for this file.")}</p>;
  }
  if (parsed.error !== null) {
    return <p className="px-3 py-2 text-[11px] text-danger border-t border-border-strong/40">{parsed.error}</p>;
  }
  return (
    <div className="border-t border-border-strong/40 p-2">
      <DiffBodyView path={path} body={{ type: "text", hunks: parsed.hunks }} className="max-h-[70vh]" />
    </div>
  );
}
