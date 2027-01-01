import { useEffect, useMemo, useState, type ReactNode } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AlertCircle, Check, Copy, Pause, Pencil, Play, ShieldAlert, Trash2, Workflow, Zap } from "lucide-react";
import type { SessionSummary } from "../../../lib/agentSessions";
import { activityKind, isLiveStatus } from "../../../lib/orchestratorActivity";
import { mergedRefresh } from "../../../lib/mergedRefresh";
import {
  answerItem,
  approveItem,
  deleteOrchestrator,
  dismissApproval,
  ignoredFoldersText,
  ignoreScopeProjects,
  plainText,
  loadLedger,
  loadWork,
  orchestratorSummaryLine,
  pausedText,
  pauseOrchestrator,
  resumeOrchestrator,
  runOrchestrator,
  sendOrchestratorMessage,
  trustScopeProjects,
  untrustedNotice,
  untrustedProjects,
  ORCHESTRATOR_CHANGED_EVENT,
  type Ledger,
  type TrustFailure,
  type UntrustedProject,
  type WorkRow,
} from "../../../lib/orchestrators";
import { useAgentSessions } from "./AgentSessionsProvider";
import DismissButton from "./DismissButton";
import NewOrchestrator from "./NewOrchestrator";
import OrchestratorActivity from "./OrchestratorActivity";
import OrchestratorNotes from "./OrchestratorNotes";
import OrchestratorWork from "./OrchestratorWork";
import ScheduleIndicator from "./ScheduleIndicator";
import ScopeTrustPanel from "./ScopeTrustPanel";
import WaitingOnYou, { FIRST_ITEM, itemVersion, type WaitingView } from "./WaitingOnYou";

/** How often the open Work tab reads the Work list again, in milliseconds. */
export const WORK_POLL_MS = 10_000;

/** How long the Copy ID button says that it copied, in milliseconds. */
export const COPIED_MS = 1_500;

/** The orchestrator view's tabs. */
export type OrchestratorTab = "conversation" | "work" | "notes" | "activity";

const TABS: { id: OrchestratorTab; label: string }[] = [
  { id: "conversation", label: "Conversation" },
  { id: "work", label: "Work" },
  { id: "notes", label: "Notes" },
  { id: "activity", label: "Activity" },
];

/**
 * One orchestrator: a header with Run, Pause or Resume, Edit, Copy ID and
 * Delete, then full-width tabs. Copy ID copies the permanent id that agents
 * use to message it. The id itself never shows. Conversation shows the live run's chat, from `runPanel`.
 * With no live run, a message box wakes the orchestrator, which starts a
 * new run. What the orchestrator waits on the user for shows right above
 * the message box (WaitingOnYou), live run or not. Work shows the
 * sessions it started and what each is doing now. Notes and Activity show
 * the ledger: the notes it keeps for later runs, and what it did, grouped
 * by run. A paused orchestrator's header says since when. While projects
 * in scope have untrusted folders, a notice under the header, and a row in
 * Waiting on you, open one panel that reviews and trusts them all. Folders
 * the user ignored do not count there. When every untrusted folder is
 * ignored, a quiet line in the header counts them and opens the same
 * panel. Ignoring a folder changes only this orchestrator's record. The
 * view opens on Conversation. Render it with `key={id}`, so another
 * orchestrator opens fresh, with no frame of the last one's tab or ledger.
 */
export default function OrchestratorView({
  id,
  runPanel,
}: {
  id: string;
  /** The chat pane for the live run, or null while its feed loads. `aboveComposer` shows right above its message box. `scopeName` names what the orchestrator works on. */
  runPanel: (run: SessionSummary, aboveComposer: ReactNode, scopeName: string) => ReactNode;
}) {
  const { orchestrators, orchestratorsLoaded, refreshOrchestrators, showNew, projectName, open } = useAgentSessions();
  const orchestrator = orchestrators.find((o) => o.id === id) ?? null;
  const [ledger, setLedger] = useState<Ledger | null>(null);
  // The Work list, from live worker state. Read with the ledger. Null until
  // a read succeeds.
  const [work, setWork] = useState<WorkRow[] | null>(null);
  const [ledgerError, setLedgerError] = useState<string | null>(null);
  // A failed read of the Work list, shown in the Work tab until a read
  // succeeds.
  const [workError, setWorkError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  // The option picked for each waiting item, by item version. Kept here, not
  // in the strip, so it lasts while the chat pane moves between the idle
  // box and a live run, and across ledger reads.
  const [sentAnswers, setSentAnswers] = useState<Record<string, string>>({});
  // Which waiting item shows, or whether they are minimised. Kept here for the same reason.
  const [waitingView, setWaitingView] = useState<WaitingView>(FIRST_ITEM);
  const [tab, setTab] = useState<OrchestratorTab>("conversation");
  // A pause or resume in flight. Its button stays disabled until the call
  // ends, so a second click cannot start a resume while the pause is still
  // holding workers.
  const [switching, setSwitching] = useState<"pausing" | "resuming" | null>(null);
  // A Run call in flight. Its button stays disabled until the call ends.
  const [starting, setStarting] = useState(false);
  // The id was just copied, so its button says so for a moment.
  const [copied, setCopied] = useState(false);
  // Scope projects whose folders are not trusted, read with the ledger.
  const [untrusted, setUntrusted] = useState<UntrustedProject[]>([]);
  const [trustOpen, setTrustOpen] = useState(false);
  const [trusting, setTrusting] = useState(false);
  // An ignore or stop-ignoring call in flight, and the list read after it.
  // The panel is busy meanwhile, so Trust cannot send a stale choice.
  const [ignoring, setIgnoring] = useState(false);
  const [trustFailures, setTrustFailures] = useState<TrustFailure[]>([]);

  // Reads are merged per orchestrator, so a burst of change events makes one
  // read and one follow-up of each. A read still running when `id` changes is
  // not cancelled. Its reply still lands, and the new orchestrator's reads
  // start at once.
  const refreshTrust = useMemo(
    () =>
      mergedRefresh(async () => {
        try {
          setUntrusted(await untrustedProjects(id));
        } catch (e: unknown) {
          setError(`Could not check the project folders: ${plainText(String(e))}`);
        }
      }),
    [id],
  );

  const refreshLedger = useMemo(
    () =>
      mergedRefresh(async () => {
        // Both reads end before this one does. A read that ended early would
        // let the queue start the next read while these still run.
        const [ledgerRead, workRead] = await Promise.allSettled([loadLedger(id), loadWork(id)]);
        if (ledgerRead.status === "rejected") {
          setLedgerError(`Could not read the ledger: ${plainText(String(ledgerRead.reason))}`);
        } else {
          setLedger(ledgerRead.value);
          setLedgerError(null);
        }
        if (workRead.status === "rejected") {
          setWorkError(`Could not read the work list: ${plainText(String(workRead.reason))}`);
        } else {
          setWork(workRead.value);
          setWorkError(null);
        }
      }),
    [id],
  );

  useEffect(() => {
    setLedger(null);
    setLedgerError(null);
    setWork(null);
    setWorkError(null);
    setSentAnswers({});
    setEditing(false);
    setConfirmDelete(false);
    setUntrusted([]);
    setTrustOpen(false);
    setTrustFailures([]);
    void refreshLedger();
    void refreshTrust();
  }, [refreshLedger, refreshTrust]);

  // A worker can start or end a turn, or ask something, without changing
  // the ledger, so no change event comes. The open Work tab reads its list
  // again on a timer. Each read waits for the one before, and a reply that
  // comes after the tab closed, or for another orchestrator, is dropped.
  useEffect(() => {
    if (tab !== "work") return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const schedule = () => {
      timer = setTimeout(() => {
        loadWork(id)
          .then((rows) => {
            if (cancelled) return;
            setWork(rows);
            setWorkError(null);
          })
          .catch((e: unknown) => {
            if (!cancelled) setWorkError(`Could not read the work list: ${plainText(String(e))}`);
          })
          .finally(() => {
            if (!cancelled) schedule();
          });
      }, WORK_POLL_MS);
    };
    schedule();
    return () => {
      cancelled = true;
      if (timer !== null) clearTimeout(timer);
    };
  }, [id, tab]);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<string>(ORCHESTRATOR_CHANGED_EVENT, ({ payload }) => {
      if (payload === id) {
        void refreshLedger();
        void refreshTrust();
      }
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for orchestrator changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [id, refreshLedger, refreshTrust]);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), COPIED_MS);
    return () => clearTimeout(timer);
  }, [copied]);

  if (orchestrator === null) {
    return (
      <div className="flex-1 flex items-center justify-center text-[13px] text-text-muted">
        {orchestratorsLoaded ? "This orchestrator no longer exists." : "Loading…"}
      </div>
    );
  }

  const act = (action: () => Promise<unknown>, done?: () => void) => {
    setError(null);
    setNotice(null);
    action()
      .then((result) => {
        if (typeof result === "string") setNotice(plainText(result));
      })
      .then(() => refreshOrchestrators())
      .then(() => refreshLedger())
      .catch((e: unknown) => setError(plainText(String(e))))
      .finally(() => done?.());
  };

  const trustChosen = async (chosen: UntrustedProject[]) => {
    setTrusting(true);
    setError(null);
    try {
      const failed = await trustScopeProjects(id, chosen);
      setTrustFailures(failed);
      const left = await untrustedProjects(id);
      setUntrusted(left);
      // Ignored folders still wait, but the user has chosen not to be asked.
      if (failed.length === 0 && left.every((p) => p.ignored)) setTrustOpen(false);
    } catch (e: unknown) {
      setError(`Could not trust the project folders: ${plainText(String(e))}`);
    } finally {
      setTrusting(false);
    }
  };

  // Ignore, or stop ignoring, the folders of `keys`, then read the list again.
  const ignoreChosen = async (keys: string[], ignored: boolean) => {
    setIgnoring(true);
    setError(null);
    try {
      await ignoreScopeProjects(id, keys, ignored);
      setUntrusted(await untrustedProjects(id));
    } catch (e: unknown) {
      setError(`Could not change the ignored project folders: ${plainText(String(e))}`);
    } finally {
      setIgnoring(false);
    }
  };

  // The list is read before the panel opens, so the panel's reviewed
  // fingerprints are the ones it first shows.
  const openTrust = async () => {
    setTrustFailures([]);
    await refreshTrust();
    setTrustOpen(true);
  };

  const pauseOrResume = (pausing: boolean) => {
    setSwitching(pausing ? "pausing" : "resuming");
    act(
      () => (pausing ? pauseOrchestrator(id) : resumeOrchestrator(id)),
      () => setSwitching(null),
    );
  };

  const copyId = async () => {
    setError(null);
    try {
      await navigator.clipboard.writeText(id);
      setCopied(true);
    } catch (e: unknown) {
      setError(`Could not copy the ID: ${plainText(String(e))}`);
    }
  };

  const runNow = () => {
    setStarting(true);
    act(() => runOrchestrator(id), () => setStarting(false));
  };

  if (editing) {
    return (
      <NewOrchestrator
        initial={orchestrator}
        onSaved={() => {
          setEditing(false);
          void refreshOrchestrators();
        }}
        onCancel={() => setEditing(false)}
      />
    );
  }

  // Untrusted folders the user has not ignored: the ones the warning counts.
  const active = untrusted.filter((p) => !p.ignored);
  const ignoredCount = untrusted.length - active.length;

  // The items come from the summary, as the tab's count does, so a slow or
  // failed ledger read cannot hide what the count promises.
  const waiting = (
    <WaitingOnYou
      approvals={orchestrator.approvals}
      paused={orchestrator.paused}
      sent={sentAnswers}
      view={waitingView}
      onView={setWaitingView}
      onChoose={async (approval, option) => {
        await answerItem(id, approval.key, option);
        setSentAnswers((current) => ({ ...current, [itemVersion(approval)]: option }));
      }}
      onApprove={(key) => act(() => approveItem(id, key))}
      onDismiss={(key) => act(() => dismissApproval(id, key))}
      onOpenSession={(sessionId) => void open(sessionId)}
      sessionLabel={(sessionId) => {
        const worker = ledger?.work.find((w) => w.sessionId === sessionId);
        return worker ? (worker.externalRef ?? worker.title) : null;
      }}
      untrusted={active.length}
      onReviewTrust={() => void openTrust()}
    />
  );

  return (
    <div className="flex-1 flex flex-col min-h-0 min-w-0">
      <header className="flex items-center gap-3 px-5 py-2.5 border-b border-border-strong/40 ui2:border-line">
        <Workflow size={16} className={orchestrator.paused ? "text-text-muted" : "text-brand"} aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5 min-w-0">
            <h1 className="text-[14px] font-semibold text-text-base truncate">{orchestrator.name}</h1>
            <ScheduleIndicator schedule={orchestrator} paused={orchestrator.paused} size={13} />
          </div>
          <p className="text-[11px] text-text-muted truncate">
            {orchestrator.scopeName} · {orchestrator.paused ? pausedText(orchestrator.pausedAt) : orchestratorSummaryLine(orchestrator)}
          </p>
        </div>
        {ignoredCount > 0 && !trustOpen && (
          <button
            type="button"
            onClick={() => void openTrust()}
            className="shrink-0 text-[12px] text-text-muted hover:text-text-base hover:underline"
          >
            {ignoredFoldersText(ignoredCount)}
          </button>
        )}
        {/* Hidden while paused or pausing: Resume comes first. Disabled while a run is live. */}
        {!orchestrator.paused && switching === null && (
          <HeaderButton
            label={starting ? "Starting…" : orchestrator.run ? "Running" : "Run"}
            disabled={starting || orchestrator.run !== null}
            onClick={runNow}
          >
            <Zap size={13} />
          </HeaderButton>
        )}
        {switching !== null ? (
          <HeaderButton label={switching === "pausing" ? "Pausing…" : "Resuming…"} disabled onClick={() => {}}>
            {switching === "pausing" ? <Pause size={13} /> : <Play size={13} />}
          </HeaderButton>
        ) : orchestrator.paused ? (
          <HeaderButton label="Resume" onClick={() => pauseOrResume(false)}>
            <Play size={13} />
          </HeaderButton>
        ) : (
          <HeaderButton label="Pause" onClick={() => pauseOrResume(true)}>
            <Pause size={13} />
          </HeaderButton>
        )}
        <HeaderButton label="Edit" onClick={() => setEditing(true)}>
          <Pencil size={13} />
        </HeaderButton>
        <HeaderButton label={copied ? "Copied" : "Copy ID"} onClick={() => void copyId()}>
          {copied ? <Check size={13} /> : <Copy size={13} />}
        </HeaderButton>
        {confirmDelete ? (
          <span className="flex items-center gap-1.5 text-[11px]">
            <span className="text-text-muted">Its sessions stay.</span>
            <button
              type="button"
              onClick={() => {
                setConfirmDelete(false);
                act(async () => {
                  await deleteOrchestrator(id);
                  showNew();
                });
              }}
              className="px-2 py-0.5 font-medium text-white bg-danger hover:bg-danger-hover rounded"
            >
              Delete
            </button>
            <button type="button" onClick={() => setConfirmDelete(false)} className="px-2 py-0.5 text-text-muted hover:text-text-base">
              Cancel
            </button>
          </span>
        ) : (
          <HeaderButton label="Delete" danger onClick={() => setConfirmDelete(true)}>
            <Trash2 size={13} />
          </HeaderButton>
        )}
      </header>
      {error && (
        <div role="alert" className="flex items-start gap-2 px-5 py-2 text-[12px] text-danger border-b border-border-strong/40 ui2:border-line">
          <AlertCircle size={14} className="mt-0.5 shrink-0" />
          <span className="min-w-0 flex-1 break-words">{error}</span>
          <DismissButton onClick={() => setError(null)} />
        </div>
      )}
      {notice && (
        <div className="flex items-start gap-2 px-5 py-2 text-[12px] text-text-muted border-b border-border-strong/40 ui2:border-line">
          <span className="min-w-0 flex-1 break-words">{notice}</span>
          <DismissButton onClick={() => setNotice(null)} />
        </div>
      )}
      {trustOpen ? (
        <div className="px-5 py-3 border-b border-border-strong/40 ui2:border-line">
          <ScopeTrustPanel
            projects={untrusted}
            busy={trusting || ignoring}
            failures={trustFailures}
            onTrust={(chosen) => void trustChosen(chosen)}
            onIgnore={(keys, ignored) => void ignoreChosen(keys, ignored)}
            onClose={() => setTrustOpen(false)}
          />
        </div>
      ) : (
        active.length > 0 && (
          <div className="flex items-center gap-2 px-5 py-2 text-[12px] text-text-base border-b border-border-strong/40 ui2:border-line bg-warning/5">
            <ShieldAlert size={14} className="shrink-0 text-warning" aria-hidden="true" />
            <span className="flex-1 min-w-0">{untrustedNotice(active.length)}</span>
            <button type="button" onClick={() => void openTrust()} className="shrink-0 text-[12px] text-brand hover:underline">
              Review and trust
            </button>
          </div>
        )
      )}
      <OrchestratorTabs tab={tab} onChange={setTab} ledger={ledger} work={work} needsYou={orchestrator.needsYou} />
      {tab === "conversation" && ledgerError && (
        <p role="alert" className="px-5 py-2 text-[12px] text-danger break-words border-b border-border-strong/40 ui2:border-line">
          {ledgerError}
        </p>
      )}
      {/* Kept mounted on the other tabs, so the chat keeps its draft and scroll. */}
      <div
        role="tabpanel"
        id="orchestrator-panel-conversation"
        aria-labelledby="orchestrator-tab-conversation"
        hidden={tab !== "conversation"}
        className={tab === "conversation" ? "flex-1 flex min-h-0 min-w-0" : "hidden"}
      >
        {orchestrator.run ? (
          (runPanel(orchestrator.run, waiting, orchestrator.scopeName) ?? (
            <div className="m-auto w-full max-w-[808px] px-6 space-y-3">
              <p className="text-[13px] text-text-muted">Loading the conversation…</p>
              {waiting}
            </div>
          ))
        ) : (
          <IdleRun
            paused={orchestrator.paused}
            openSessions={work?.length ?? 0}
            aboveComposer={waiting}
            wide={(ledger?.approvals.length ?? 0) > 0}
            onSend={(text) => sendOrchestratorMessage(id, text)}
          />
        )}
      </div>
      {tab !== "conversation" && (
        <div
          role="tabpanel"
          id={`orchestrator-panel-${tab}`}
          aria-labelledby={`orchestrator-tab-${tab}`}
          className="flex-1 flex min-h-0 min-w-0"
        >
          {ledger === null ? (
            <LedgerStatus error={ledgerError} />
          ) : tab === "work" ? (
            <div className="flex-1 flex flex-col min-h-0 min-w-0">
              {workError && (
                <p role="alert" className="px-6 pt-4 text-[13px] text-danger">
                  {workError}
                </p>
              )}
              {work && (
                <OrchestratorWork work={work} projectName={projectName} onOpenSession={(sessionId) => void open(sessionId)} />
              )}
            </div>
          ) : tab === "notes" ? (
            <OrchestratorNotes id={id} notes={ledger.notes} />
          ) : (
            <OrchestratorActivity
              decisions={ledger.decisions}
              work={ledger.work}
              projectName={projectName}
              runLive={orchestrator.run !== null}
            />
          )}
        </div>
      )}
    </div>
  );
}

/**
 * The tab bar under the orchestrator's header. Conversation counts what
 * needs the user, as the session list does, in the warning colour while
 * above zero. Work counts open work in the Work list. Notes and Activity
 * count from the ledger: notes, and decisions that are not run starts,
 * stops, pauses or resumes. Arrow keys, Home and End move between tabs.
 */
export function OrchestratorTabs({
  tab,
  onChange,
  ledger,
  work,
  needsYou,
}: {
  tab: OrchestratorTab;
  onChange: (tab: OrchestratorTab) => void;
  /** Null while it loads: the ledger tabs show no counts. */
  ledger: Ledger | null;
  /** The Work list, read with the ledger. Null until a read succeeds: Work shows no count. */
  work: WorkRow[] | null;
  /** The orchestrator's `needsYou`: items waiting on the user, plus one while its run asks. */
  needsYou: number;
}) {
  const counts: Record<OrchestratorTab, number | null> = {
    conversation: needsYou,
    work: ledger && work && work.filter((w) => isLiveStatus(w.status)).length,
    notes: ledger && Object.keys(ledger.notes).length,
    activity: ledger && ledger.decisions.filter((d) => activityKind(d) !== "routine").length,
  };
  return (
    <div role="tablist" aria-label="Orchestrator views" className="flex gap-5 px-5 border-b border-border-strong/40 ui2:border-line">
      {TABS.map((t) => {
        const selected = t.id === tab;
        const count = counts[t.id];
        const warn = t.id === "conversation" && count !== null && count > 0;
        return (
          <button
            key={t.id}
            type="button"
            role="tab"
            id={`orchestrator-tab-${t.id}`}
            aria-selected={selected}
            aria-controls={selected || t.id === "conversation" ? `orchestrator-panel-${t.id}` : undefined}
            tabIndex={selected ? 0 : -1}
            onClick={() => onChange(t.id)}
            onKeyDown={(e) => {
              const next = nextTab(tab, e.key);
              if (next === null) return;
              e.preventDefault();
              onChange(next.id);
              document.getElementById(`orchestrator-tab-${next.id}`)?.focus();
            }}
            className={`inline-flex items-center gap-1.5 pt-2 pb-2 -mb-px border-b-2 text-[12px] transition-colors ${
              selected ? "border-brand text-text-base" : "border-transparent text-text-muted hover:text-text-base"
            }`}
          >
            {t.label}
            {count !== null && (
              <span className={`text-[11px] ${warn ? "text-warning font-semibold" : "text-text-muted"}`}>{count}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}

/** The tab a key moves to from `tab`, or null for a key the tab bar does not use. */
function nextTab(tab: OrchestratorTab, key: string): (typeof TABS)[number] | null {
  const at = TABS.findIndex((x) => x.id === tab);
  switch (key) {
    case "ArrowRight":
      return TABS[(at + 1) % TABS.length];
    case "ArrowLeft":
      return TABS[(at - 1 + TABS.length) % TABS.length];
    case "Home":
      return TABS[0];
    case "End":
      return TABS[TABS.length - 1];
    default:
      return null;
  }
}

/** What the Work, Notes and Activity tabs show while the ledger loads or could not be read. */
function LedgerStatus({ error }: { error: string | null }) {
  return error ? (
    <p role="alert" className="px-6 py-5 text-[13px] text-danger">
      {error}
    </p>
  ) : (
    <p className="px-6 py-5 text-[13px] text-text-muted">Loading the ledger…</p>
  );
}

function HeaderButton({ label, danger = false, disabled = false, onClick, children }: {
  label: string;
  danger?: boolean;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      title={label}
      className={`inline-flex items-center gap-1 px-2 py-1 rounded-md text-[12px] text-text-muted hover:bg-bg-sidebar ui2:hover:bg-hovered transition-colors disabled:opacity-60 disabled:cursor-default disabled:hover:bg-transparent ${
        danger ? "hover:text-danger" : "hover:text-text-base"
      }`}
    >
      {children}
      <span>{label}</span>
    </button>
  );
}

/** " its 3 open sessions", or nothing when none is open. */
function openSessionsText(count: number): string {
  if (count === 0) return "";
  return count === 1 ? " its 1 open session" : ` its ${count} open sessions`;
}

/**
 * The chat pane while no run is live: a message box that wakes the
 * orchestrator, with `aboveComposer` right above it. `openSessions` counts
 * the sessions it started that are not archived. The text names them, so
 * the orchestrator does not seem to have stopped looking after them.
 */
export function IdleRun({
  paused,
  openSessions,
  aboveComposer = null,
  wide = false,
  onSend,
}: {
  paused: boolean;
  openSessions: number;
  aboveComposer?: ReactNode;
  /** Use the width of a live chat, to give what is above the box room. */
  wide?: boolean;
  onSend: (text: string) => Promise<void>;
}) {
  const [text, setText] = useState("");
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const send = async () => {
    if (text.trim() === "") return;
    setError(null);
    try {
      await onSend(text);
      setText("");
      setSent(true);
    } catch (e: unknown) {
      setError(String(e));
    }
  };

  return (
    <div className="flex-1 min-w-0 flex overflow-y-auto custom-scrollbar">
      <div className={`m-auto w-full px-6 py-4 space-y-3 text-[13px] ${wide ? "max-w-[808px]" : "max-w-lg"}`}>
        <p className="text-text-muted">
          {paused
            ? "This orchestrator is paused. Resume it to let it act again."
            : sent
              ? "Starting a run…"
              : `The orchestrator is watching${openSessionsText(openSessions)} and wakes when something needs it. Send it a message to wake it now.`}
        </p>
        {aboveComposer}
        {!paused && (
          <>
            <textarea
              aria-label="Message to the orchestrator"
              value={text}
              onChange={(e) => setText(e.target.value)}
              rows={3}
              placeholder="Check on the sessions waiting for an answer"
              className="w-full px-3 py-2 rounded-md bg-bg-input border border-border-strong/40 text-text-base focus:outline-none focus:border-brand"
            />
            <button
              type="button"
              onClick={() => void send()}
              disabled={text.trim() === ""}
              className="px-3 py-1.5 rounded-md bg-brand text-white font-medium hover:bg-brand-hover disabled:opacity-50 disabled:cursor-not-allowed"
            >
              Send
            </button>
          </>
        )}
        {error && <p role="alert" className="text-danger text-[12px]">{error}</p>}
      </div>
    </div>
  );
}
