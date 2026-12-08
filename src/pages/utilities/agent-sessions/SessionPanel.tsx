import { useEffect, useRef, useState } from "react";
import { AlertCircle, Brain, CircleCheck, CircleSlash, CircleX, Folder, Loader2, Play, Square } from "lucide-react";
import { MarkdownPreview } from "../../../components/MarkdownPreview";
import {
  answerableOptions,
  DEFAULT_MODE,
  effortLabel,
  isEntryVisible,
  savedVerbosity,
  saveVerbosity,
  type PendingPermission,
  type PermissionMode,
  type SessionSummary,
  type SessionView,
  type ToolEntryStatus,
  type TranscriptEntry,
  type Verbosity,
} from "../../../lib/agentSessions";
import Composer, { FooterLabel } from "./Composer";
import ModeSelect from "./ModeSelect";
import VerbositySelect from "./VerbositySelect";

/**
 * One session, laid out like Claude Code: a slim title line, the
 * conversation, open permission requests, and the message box at the
 * bottom. A session that is not running can be resumed.
 */
export default function SessionPanel({
  session,
  agentLabel,
  projectName,
  view,
  loading,
  error,
  onSend,
  onCancel,
  onAnswer,
  onSetMode,
  onStop,
  onResume,
}: {
  session: SessionSummary;
  agentLabel: string;
  projectName: string;
  view: SessionView;
  loading: boolean;
  error: string | null;
  onSend: (text: string) => void;
  onCancel: () => void;
  onAnswer: (requestId: string, optionId: string) => void;
  /** The user picked a mode. The view changes once the agent confirms it. */
  onSetMode: (mode: PermissionMode) => void;
  onStop: () => void;
  /** Settles once the resume has started or failed. */
  onResume: () => Promise<void>;
}) {
  const [input, setInput] = useState("");
  const [resuming, setResuming] = useState(false);
  const [verbosity, setVerbosity] = useState<Verbosity>(savedVerbosity);
  const bottomRef = useRef<HTMLDivElement>(null);
  const running = session.running && !view.exited;
  const turnRunning = running && view.turnActive;
  // The last change in this session's events, else the saved record's.
  const mode = view.mode ?? session.permissionMode ?? DEFAULT_MODE;

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [view.entries, view.permissions, view.turnActive]);

  const pickVerbosity = (next: Verbosity) => {
    setVerbosity(next);
    saveVerbosity(next);
  };

  const send = () => {
    const text = input.trim();
    if (!text) return;
    setInput("");
    onSend(text);
  };

  const last = view.entries[view.entries.length - 1];
  // Claude Code shows that the agent is busy until its reply starts.
  const working = turnRunning && view.permissions.length === 0 && last?.kind !== "assistant";

  return (
    <div className="flex-1 flex flex-col min-w-0">
      {/* ── Title line ── */}
      <div className="px-5 py-2 flex items-center gap-2 shrink-0 text-[13px]">
        {running && <span className="text-success text-[10px]">●</span>}
        <span className="truncate font-medium text-text-base">{session.title ?? "New session"}</span>
        <div className="ml-auto shrink-0">
          {running ? (
            <button
              onClick={onStop}
              className="flex items-center gap-1.5 px-2 py-1 rounded-md text-[12px] text-text-muted hover:bg-surface-hover hover:text-danger transition-colors"
            >
              <Square size={11} />
              End session
            </button>
          ) : (
            session.agentSessionId && (
              <button
                onClick={() => {
                  setResuming(true);
                  void onResume().finally(() => setResuming(false));
                }}
                disabled={resuming}
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40"
              >
                {resuming ? <Loader2 size={11} className="animate-spin" /> : <Play size={11} />}
                Resume
              </button>
            )
          )}
        </div>
      </div>

      {/* ── Conversation ── */}
      {/* The app body is select-none, so the conversation opts back in. */}
      <div className="flex-1 overflow-y-auto custom-scrollbar select-text">
        <div className="max-w-[760px] mx-auto px-6 py-4 space-y-4">
          {loading && (
            <p className="flex items-center gap-2 text-[12px] text-text-muted">
              <Loader2 size={12} className="animate-spin" />
              Loading the conversation
            </p>
          )}
          {/* Keys stay the full-list index, so changing the verbosity keeps
              each open or closed block with its own entry. */}
          {view.entries.map((entry, i) => isEntryVisible(entry, verbosity) && <Entry key={i} entry={entry} />)}
          {view.permissions.map((permission) => (
            <PermissionCard
              key={permission.requestId}
              permission={permission}
              onAnswer={(optionId) => onAnswer(permission.requestId, optionId)}
            />
          ))}
          {working && (
            <p className="flex items-center gap-2 text-[13px] text-text-muted">
              <Loader2 size={13} className="animate-spin" />
              Working
            </p>
          )}
          {error && (
            <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
              <AlertCircle size={14} className="mt-0.5 shrink-0" />
              <span className="break-words">{error}</span>
            </div>
          )}
          <div ref={bottomRef} />
        </div>
      </div>

      {/* ── Message box ── */}
      <div className="px-6 pb-5 pt-1 shrink-0">
        <div className="max-w-[760px] mx-auto">
          <Composer
            value={input}
            onChange={setInput}
            onSubmit={send}
            disabled={!running}
            canSend={running && !view.turnActive}
            onStop={turnRunning ? onCancel : undefined}
            placeholder={
              running
                ? "Reply to the agent"
                : session.agentSessionId
                  ? "This session has ended. Resume it to continue."
                  : "This session has ended."
            }
            left={<FooterLabel icon={<Folder size={13} className="shrink-0" />}>{projectName}</FooterLabel>}
            right={
              <>
                <VerbositySelect value={verbosity} onChange={pickVerbosity} />
                <ModeSelect
                  value={mode}
                  onChange={onSetMode}
                  disabled={!running}
                  confirmed={session.permissionMode === "allowAll"}
                />
                <FooterLabel>
                  {agentLabel}
                  {view.model ? ` · ${view.model}` : ""}
                  {session.effort ? ` · ${effortLabel(session.effort)} effort` : ""}
                </FooterLabel>
              </>
            }
          />
        </div>
      </div>
    </div>
  );
}

function Entry({ entry }: { entry: TranscriptEntry }) {
  switch (entry.kind) {
    case "user":
      return (
        <div className="flex justify-end">
          <div className="max-w-[80%] rounded-2xl px-4 py-2.5 text-[14px] leading-relaxed whitespace-pre-wrap break-words bg-surface-hover text-text-base">
            {entry.text}
          </div>
        </div>
      );
    case "assistant":
      return (
        <MarkdownPreview
          content={entry.text}
          className="text-text-base break-words [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
          codeBlockActions
        />
      );
    case "thought":
      return (
        <details className="text-[12px] text-text-muted">
          <summary className="flex items-center gap-1.5 cursor-pointer select-none hover:text-text-base">
            <Brain size={12} />
            Thinking
          </summary>
          <p className="mt-1 pl-5 whitespace-pre-wrap break-words">{entry.text}</p>
        </details>
      );
    case "tool":
      return (
        <details className="group text-[12px]">
          <summary className="flex items-center gap-2 cursor-pointer select-none text-text-muted hover:text-text-base">
            <ToolStatusIcon status={entry.status} />
            <span className="font-medium text-text-base">{entry.name}</span>
            <span className="truncate font-mono">{entry.title}</span>
          </summary>
          {entry.output && (
            <pre className="mt-1.5 ml-5 px-3 py-2 rounded-md border border-border-strong/40 bg-bg-input text-[11px] text-text-muted whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
              {entry.output}
            </pre>
          )}
        </details>
      );
    case "notice":
      return <p className={`text-[12px] ${entry.tone === "error" ? "text-danger" : "text-text-muted"}`}>{entry.text}</p>;
  }
}

function ToolStatusIcon({ status }: { status: ToolEntryStatus }) {
  switch (status) {
    case "running":
      return <Loader2 size={12} className="animate-spin text-text-muted shrink-0" />;
    case "completed":
      return <CircleCheck size={12} className="text-success shrink-0" />;
    case "declined":
      return <CircleSlash size={12} className="text-text-muted shrink-0" />;
    case "failed":
      return <CircleX size={12} className="text-danger shrink-0" />;
  }
}

function PermissionCard({
  permission,
  onAnswer,
}: {
  permission: PendingPermission;
  onAnswer: (optionId: string) => void;
}) {
  return (
    <div className="rounded-xl border border-border-strong/60 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm">
      <p className="text-[13px] font-medium text-text-base">{permission.title}</p>
      <pre className="font-mono text-[11px] text-text-base whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar rounded-md bg-bg-base px-3 py-2">
        {permission.detail}
      </pre>
      {permission.reason && (
        <p className="text-[12px] text-text-muted">
          <span className="font-medium">The agent says:</span> {permission.reason}
        </p>
      )}
      {!permission.complete && (
        <p className="text-[12px] text-danger">This action is too long to show in full, so it can only be denied.</p>
      )}
      <div className="flex flex-wrap gap-2">
        {answerableOptions(permission).map((option) => (
          <button
            key={option.id}
            onClick={() => onAnswer(option.id)}
            className={`px-3 py-1.5 rounded-md transition-colors ${
              option.allows
                ? "bg-brand hover:bg-brand-hover text-white"
                : "border border-border-strong/40 text-text-base hover:bg-surface-hover"
            }`}
          >
            {option.label}
          </button>
        ))}
      </div>
    </div>
  );
}
