import { useCallback, useEffect, useState, type ReactNode } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AlertCircle, BookOpen, Check, Inbox, ListChecks, Pause, Pencil, Play, ScrollText, Trash2, Workflow, X } from "lucide-react";
import { whenLabel, type SessionSummary } from "../../../lib/agentSessions";
import {
  actionText,
  approveItem,
  deleteOrchestrator,
  dismissApproval,
  plainText,
  loadLedger,
  orchestratorSummaryLine,
  pauseOrchestrator,
  resumeOrchestrator,
  sendOrchestratorMessage,
  ORCHESTRATOR_CHANGED_EVENT,
  type Decision,
  type Ledger,
  type WorkStage,
} from "../../../lib/orchestrators";
import { useAgentSessions } from "./AgentSessionsProvider";
import NewOrchestrator from "./NewOrchestrator";

/** Decisions the ledger panel shows, newest first. */
const SHOWN_DECISIONS = 10;

const STAGE_LABEL: Record<WorkStage, string> = {
  working: "Working",
  waiting: "Waiting",
  question: "Asking",
  ended: "Ended",
  review: "In review",
  mergeQueue: "Ready to merge",
  done: "Merged",
};

/** Plain words for each kind of decision. */
const DECISION_LABEL: Record<string, string> = {
  orch_start_session: "Started a session",
  orch_send: "Sent a message",
  orch_answer: "Answered a question",
  orch_note: "Kept a note",
  orch_escalate: "Asked for you",
  orch_run_checks: "Ran checks",
  orch_merge: "Merged",
  orch_hold: "Put a session on hold",
  orch_resume: "Took a session off hold",
  orch_archive: "Archived a session",
  orch_message: "Sent a message to an orchestrator",
  message_received: "Got a message",
  engine: "Automatic",
  run: "Run",
  pause: "Paused",
  resume: "Resumed",
};

/** The words for one decision: what it did and why. */
export function decisionText(d: Decision): string {
  const what = DECISION_LABEL[d.tool] ?? d.tool;
  return `${what}: ${plainText(d.reason)}`;
}

/**
 * One orchestrator: a header with Pause or Resume, Edit and Delete; the
 * live run's conversation, from `runPanel`; and the ledger beside it.
 * With no live run, a message box wakes the orchestrator, which starts a
 * new run. The ledger shows what needs the user (each item can be
 * dismissed), the work it started, its notes and its recent decisions.
 */
export default function OrchestratorView({
  id,
  runPanel,
}: {
  id: string;
  /** The chat pane for the live run, or null while its feed loads. */
  runPanel: (run: SessionSummary) => ReactNode;
}) {
  const { orchestrators, orchestratorsLoaded, refreshOrchestrators, showNew, projectName, open, orchestratorItem } =
    useAgentSessions();
  const orchestrator = orchestrators.find((o) => o.id === id) ?? null;
  const [ledger, setLedger] = useState<Ledger | null>(null);
  const [ledgerError, setLedgerError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const refreshLedger = useCallback(async () => {
    try {
      setLedger(await loadLedger(id));
      setLedgerError(null);
    } catch (e: unknown) {
      setLedgerError(`Could not read the ledger: ${plainText(String(e))}`);
    }
  }, [id]);

  useEffect(() => {
    setLedger(null);
    setEditing(false);
    setConfirmDelete(false);
    void refreshLedger();
  }, [refreshLedger]);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<string>(ORCHESTRATOR_CHANGED_EVENT, ({ payload }) => {
      if (payload === id) void refreshLedger();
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
  }, [id, refreshLedger]);

  if (orchestrator === null) {
    return (
      <div className="flex-1 flex items-center justify-center text-[13px] text-text-muted">
        {orchestratorsLoaded ? "This orchestrator no longer exists." : "Loading…"}
      </div>
    );
  }

  const act = (action: () => Promise<unknown>) => {
    setError(null);
    setNotice(null);
    action()
      .then((result) => {
        if (typeof result === "string") setNotice(plainText(result));
      })
      .then(() => refreshOrchestrators())
      .then(() => refreshLedger())
      .catch((e: unknown) => setError(plainText(String(e))));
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

  return (
    <div className="flex-1 flex flex-col min-h-0">
      <header className="flex items-center gap-3 px-5 py-2.5 border-b border-border-strong/40">
        <Workflow size={16} className={orchestrator.paused ? "text-text-muted" : "text-brand"} aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <h1 className="text-[14px] font-semibold text-text-base truncate">{orchestrator.name}</h1>
          <p className="text-[11px] text-text-muted truncate">
            {orchestrator.scopeName} · {orchestratorSummaryLine(orchestrator)}
          </p>
        </div>
        {orchestrator.paused ? (
          <HeaderButton label="Resume" onClick={() => act(() => resumeOrchestrator(id))}>
            <Play size={13} />
          </HeaderButton>
        ) : (
          <HeaderButton label="Pause" onClick={() => act(() => pauseOrchestrator(id))}>
            <Pause size={13} />
          </HeaderButton>
        )}
        <HeaderButton label="Edit" onClick={() => setEditing(true)}>
          <Pencil size={13} />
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
        <div role="alert" className="flex items-start gap-2 px-5 py-2 text-[12px] text-danger border-b border-border-strong/40">
          <AlertCircle size={14} className="mt-0.5 shrink-0" />
          <span className="break-words">{error}</span>
        </div>
      )}
      {notice && <div className="px-5 py-2 text-[12px] text-text-muted border-b border-border-strong/40">{notice}</div>}
      <div className="flex-1 flex min-h-0">
        <div className="flex-1 flex min-w-0">
          {orchestrator.run ? (
            (runPanel(orchestrator.run) ?? <p className="m-auto text-[13px] text-text-muted">Loading the conversation…</p>)
          ) : (
            <IdleRun paused={orchestrator.paused} onSend={(text) => sendOrchestratorMessage(id, text)} />
          )}
        </div>
        <LedgerPanel
          ledger={ledger}
          error={ledgerError}
          highlight={orchestratorItem}
          onApprove={(key) => act(() => approveItem(id, key))}
          projectName={projectName}
          onOpenSession={(sessionId) => void open(sessionId)}
          onDismiss={(key) => act(() => dismissApproval(id, key))}
        />
      </div>
    </div>
  );
}

function HeaderButton({ label, danger = false, onClick, children }: {
  label: string;
  danger?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      title={label}
      className={`inline-flex items-center gap-1 px-2 py-1 rounded-md text-[12px] text-text-muted hover:bg-bg-sidebar transition-colors ${
        danger ? "hover:text-danger" : "hover:text-text-base"
      }`}
    >
      {children}
      <span>{label}</span>
    </button>
  );
}

/** The chat pane while no run is live: a message box that wakes the orchestrator. */
function IdleRun({ paused, onSend }: { paused: boolean; onSend: (text: string) => Promise<void> }) {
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
    <div className="m-auto w-full max-w-lg px-6 space-y-3 text-[13px]">
      <p className="text-text-muted">
        {paused
          ? "This orchestrator is paused. Resume it to let it act again."
          : sent
            ? "Starting a run…"
            : "The orchestrator is watching and wakes when something needs it. Send it a message to wake it now."}
      </p>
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
  );
}

/** The ledger beside the chat: needs you, work, notes and recent decisions. */
export function LedgerPanel({
  ledger,
  error = null,
  highlight = null,
  projectName,
  onOpenSession,
  onDismiss,
  onApprove,
}: {
  /** Null while it loads, or when it could not be read. */
  ledger: Ledger | null;
  /** Why the ledger could not be read. */
  error?: string | null;
  /** Do what an item asks the user to approve. */
  onApprove?: (key: string) => void;
  /** The key of the waiting item to pick out, such as one opened from the session list. */
  highlight?: string | null;
  projectName: (key: string) => string;
  onOpenSession: (sessionId: string) => void;
  onDismiss: (key: string) => void;
}) {
  const work = ledger?.work.filter((w) => w.stage !== "ended" && w.stage !== "done") ?? [];
  const notes = Object.entries(ledger?.notes ?? {});
  const decisions = [...(ledger?.decisions ?? [])].reverse().slice(0, SHOWN_DECISIONS);
  if (ledger === null) {
    return (
      <aside
        aria-label="Orchestrator ledger"
        className="w-[280px] shrink-0 border-l border-border-strong/40 bg-bg-input px-4 py-3 text-[12px]"
      >
        {error ? (
          <p role="alert" className="text-danger">
            {error}
          </p>
        ) : (
          <p className="text-text-muted">Loading the ledger…</p>
        )}
      </aside>
    );
  }
  return (
    <aside
      aria-label="Orchestrator ledger"
      className="w-[280px] shrink-0 border-l border-border-strong/40 bg-bg-input overflow-y-auto custom-scrollbar text-[12px]"
    >
      <LedgerSection icon={<Inbox size={12} />} title="Needs you" tone="text-warning">
        {(ledger?.approvals ?? []).length === 0 ? (
          <Empty>Nothing waits on you.</Empty>
        ) : (
          ledger?.approvals.map((a) => (
            <li
              key={a.key}
              data-highlighted={a.key === highlight ? "true" : undefined}
              ref={(el) => {
                if (el && a.key === highlight) el.scrollIntoView?.({ block: "nearest" });
              }}
              className={`flex items-start gap-1.5 rounded ${a.key === highlight ? "ring-1 ring-warning/60 bg-warning/10 -mx-1 px-1" : ""}`}
            >
              <span className="flex-1 min-w-0">
                <span className="block text-text-base">{plainText(a.summary)}</span>
                {a.detail && <span className="block text-text-muted">{a.detail}</span>}
                {a.action && <span className="block font-medium text-text-base">{actionText(a.action)}</span>}
                <span className="block text-[11px] text-text-muted">{whenLabel(a.since)}</span>
              </span>
              {a.action && onApprove && (
                <button
                  type="button"
                  onClick={() => onApprove(a.key)}
                  aria-label={actionText(a.action)}
                  title="Approve"
                  className="p-0.5 rounded text-text-muted hover:text-success hover:bg-bg-sidebar"
                >
                  <Check size={12} />
                </button>
              )}
              <button
                type="button"
                onClick={() => onDismiss(a.key)}
                aria-label={`Dismiss: ${a.summary}`}
                title="Dismiss"
                className="p-0.5 rounded text-text-muted hover:text-text-base hover:bg-bg-sidebar"
              >
                <X size={12} />
              </button>
            </li>
          ))
        )}
      </LedgerSection>
      <LedgerSection icon={<ListChecks size={12} />} title="Work">
        {work.length === 0 ? (
          <Empty>No sessions in flight.</Empty>
        ) : (
          work.map((w) => (
            <li key={w.sessionId}>
              <button type="button" onClick={() => onOpenSession(w.sessionId)} className="w-full text-left hover:underline">
                <span className="block text-text-base truncate">{w.title}</span>
                <span className="block text-[11px] text-text-muted truncate">
                  {projectName(w.project)} · {STAGE_LABEL[w.stage]}
                  {w.externalRef ? ` · ${w.externalRef}` : ""}
                </span>
              </button>
            </li>
          ))
        )}
      </LedgerSection>
      <LedgerSection icon={<BookOpen size={12} />} title="Notes">
        {notes.length === 0 ? (
          <Empty>No notes yet.</Empty>
        ) : (
          notes.map(([key, note]) => (
            <li key={key}>
              <span className="font-medium text-text-base">{key}</span>
              <span className="text-text-muted">: {note.text}</span>
            </li>
          ))
        )}
      </LedgerSection>
      <LedgerSection icon={<ScrollText size={12} />} title="Recent decisions">
        {decisions.length === 0 ? (
          <Empty>No decisions yet.</Empty>
        ) : (
          decisions.map((d, i) => (
            <li key={`${d.at}-${i}`}>
              <span className="block text-text-base">{decisionText(d)}</span>
              <span className="block text-[11px] text-text-muted">
                {plainText(d.outcome)} · {whenLabel(d.at)}
              </span>
            </li>
          ))
        )}
      </LedgerSection>
    </aside>
  );
}

function LedgerSection({ icon, title, tone = "text-text-muted", children }: {
  icon: ReactNode;
  title: string;
  tone?: string;
  children: ReactNode;
}) {
  return (
    <section aria-label={title} className="px-4 py-3 border-b border-border-strong/30">
      <h2 className={`flex items-center gap-1.5 mb-2 text-[10px] font-semibold uppercase tracking-wider ${tone}`}>
        <span aria-hidden="true">{icon}</span>
        {title}
      </h2>
      <ul className="space-y-2">{children}</ul>
    </section>
  );
}

function Empty({ children }: { children: ReactNode }) {
  return <li className="text-text-muted">{children}</li>;
}
