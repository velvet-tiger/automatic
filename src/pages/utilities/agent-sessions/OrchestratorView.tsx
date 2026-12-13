import { useCallback, useEffect, useState, type ReactNode } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AlertCircle, BookOpen, ListChecks, Pause, Pencil, Play, ScrollText, Trash2, Workflow } from "lucide-react";
import { whenLabel, type SessionSummary } from "../../../lib/agentSessions";
import {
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
import WaitingOnYou, { choiceMessage, itemVersion } from "./WaitingOnYou";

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
  orch_resolve: "Cleared a question",
  orch_run_checks: "Ran checks",
  orch_merge: "Merged",
  orch_hold: "Put a session on hold",
  orch_resume: "Took a session off hold",
  orch_archive: "Archived a session",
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
 * new run. What the orchestrator waits on the user for shows right above
 * the message box (WaitingOnYou), live run or not. The ledger shows the
 * work it started, its notes and its recent decisions.
 */
export default function OrchestratorView({
  id,
  runPanel,
}: {
  id: string;
  /** The chat pane for the live run, or null while its feed loads. `aboveComposer` shows right above its message box. */
  runPanel: (run: SessionSummary, aboveComposer: ReactNode) => ReactNode;
}) {
  const { orchestrators, orchestratorsLoaded, refreshOrchestrators, showNew, projectName, open } = useAgentSessions();
  const orchestrator = orchestrators.find((o) => o.id === id) ?? null;
  const [ledger, setLedger] = useState<Ledger | null>(null);
  const [ledgerError, setLedgerError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  // The answer sent for each waiting item, by item version. Kept here, not
  // in the strip, so it lasts while the chat pane moves between the idle
  // box and a live run, and across ledger reads.
  const [sentAnswers, setSentAnswers] = useState<Record<string, string>>({});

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
    setSentAnswers({});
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

  const waiting = (
    <WaitingOnYou
      approvals={ledger?.approvals ?? []}
      paused={orchestrator.paused}
      sent={sentAnswers}
      onChoose={async (approval, option) => {
        const message = choiceMessage(approval, option);
        await sendOrchestratorMessage(id, message);
        setSentAnswers((current) => ({ ...current, [itemVersion(approval)]: message }));
      }}
      onApprove={(key) => act(() => approveItem(id, key))}
      onDismiss={(key) => act(() => dismissApproval(id, key))}
      onOpenSession={(sessionId) => void open(sessionId)}
    />
  );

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
            (runPanel(orchestrator.run, waiting) ?? (
              <div className="m-auto w-full max-w-lg px-6 space-y-3">
                <p className="text-[13px] text-text-muted">Loading the conversation…</p>
                {waiting}
              </div>
            ))
          ) : (
            <IdleRun
              paused={orchestrator.paused}
              aboveComposer={waiting}
              onSend={(text) => sendOrchestratorMessage(id, text)}
            />
          )}
        </div>
        <LedgerPanel
          ledger={ledger}
          error={ledgerError}
          projectName={projectName}
          onOpenSession={(sessionId) => void open(sessionId)}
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

/**
 * The chat pane while no run is live: a message box that wakes the
 * orchestrator, with `aboveComposer` right above it.
 */
export function IdleRun({
  paused,
  aboveComposer = null,
  onSend,
}: {
  paused: boolean;
  aboveComposer?: ReactNode;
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
    <div className="m-auto w-full max-w-lg px-6 space-y-3 text-[13px]">
      <p className="text-text-muted">
        {paused
          ? "This orchestrator is paused. Resume it to let it act again."
          : sent
            ? "Starting a run…"
            : "The orchestrator is watching and wakes when something needs it. Send it a message to wake it now."}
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
  );
}

/** The ledger beside the chat: work, notes and recent decisions. */
export function LedgerPanel({
  ledger,
  error = null,
  projectName,
  onOpenSession,
}: {
  /** Null while it loads, or when it could not be read. */
  ledger: Ledger | null;
  /** Why the ledger could not be read. */
  error?: string | null;
  projectName: (key: string) => string;
  onOpenSession: (sessionId: string) => void;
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

function LedgerSection({ icon, title, children }: { icon: ReactNode; title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="px-4 py-3 border-b border-border-strong/30">
      <h2 className="flex items-center gap-1.5 mb-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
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
