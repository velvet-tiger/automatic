import { useEffect, useRef, useState } from "react";
import { AlertCircle, Brain, CircleCheck, CircleSlash, CircleX, Loader2, Play, Send, Square } from "lucide-react";
import {
  answerableOptions,
  type PendingPermission,
  type SessionSummary,
  type SessionView,
  type ToolEntryStatus,
  type TranscriptEntry,
} from "../../../lib/agentSessions";

/**
 * One session: its transcript, open permission requests and the message
 * box. A session that is not running can be resumed.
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
  onStop: () => void;
  /** Settles once the resume has started or failed. */
  onResume: () => Promise<void>;
}) {
  const [input, setInput] = useState("");
  const [resuming, setResuming] = useState(false);
  const bottomRef = useRef<HTMLDivElement>(null);
  const running = session.running && !view.exited;

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [view.entries, view.permissions]);

  const send = () => {
    const text = input.trim();
    if (!running || !text || view.turnActive) return;
    setInput("");
    onSend(text);
  };

  return (
    <div className="flex-1 flex flex-col min-w-0">
      {/* ── Header ── */}
      <div className="border-b border-border-strong/40 px-5 py-2.5 flex items-center gap-2 bg-bg-base shrink-0 text-[12px] text-text-muted">
        {running && <span className="text-success">●</span>}
        <span className="truncate">
          {agentLabel} · {projectName}
          {view.model ? ` · ${view.model}` : ""}
        </span>
        <div className="ml-auto">
          {running ? (
            <button
              onClick={onStop}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-text-base bg-bg-input border border-border-strong/40 hover:text-danger transition-colors"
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
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40"
              >
                {resuming ? <Loader2 size={11} className="animate-spin" /> : <Play size={11} />}
                Resume
              </button>
            )
          )}
        </div>
      </div>

      {/* ── Transcript ── */}
      <div className="flex-1 overflow-y-auto px-5 py-4 space-y-3 custom-scrollbar">
        {loading && (
          <p className="flex items-center gap-2 text-[12px] text-text-muted">
            <Loader2 size={12} className="animate-spin" />
            Loading the conversation
          </p>
        )}
        {view.entries.map((entry, i) => (
          <Entry key={i} entry={entry} />
        ))}
        {view.permissions.map((permission) => (
          <PermissionCard
            key={permission.requestId}
            permission={permission}
            onAnswer={(optionId) => onAnswer(permission.requestId, optionId)}
          />
        ))}
        {error && (
          <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
            <AlertCircle size={14} className="mt-0.5 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        )}
        <div ref={bottomRef} />
      </div>

      {/* ── Composer ── */}
      <div className="border-t border-border-strong/40 bg-bg-base px-4 py-3 shrink-0">
        <div className="flex gap-2 items-end">
          <textarea
            value={input}
            disabled={!running}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                e.preventDefault();
                send();
              }
            }}
            placeholder={
              running
                ? `Message ${agentLabel} (Cmd+Enter to send)`
                : session.agentSessionId
                  ? "This session has ended. Resume it to continue."
                  : "This session has ended."
            }
            rows={3}
            className="flex-1 bg-bg-input border border-border-strong/40 rounded-lg text-[13px] text-text-base px-3 py-2 resize-none focus:outline-none focus:ring-1 focus:ring-brand placeholder:text-text-muted/60 custom-scrollbar disabled:opacity-50"
          />
          {view.turnActive && running ? (
            <button
              onClick={onCancel}
              title="Stop this turn"
              aria-label="Stop this turn"
              className="flex items-center justify-center w-9 h-9 mb-0.5 rounded-lg bg-bg-input border border-border-strong/40 text-text-base hover:text-danger transition-colors"
            >
              <Square size={14} />
            </button>
          ) : (
            <button
              onClick={send}
              disabled={!running || !input.trim()}
              title="Send"
              aria-label="Send"
              className="flex items-center justify-center w-9 h-9 mb-0.5 rounded-lg bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
            >
              <Send size={15} />
            </button>
          )}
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
          <div className="max-w-[80%] rounded-lg px-3.5 py-2.5 text-[13px] leading-relaxed whitespace-pre-wrap break-words bg-brand text-white">
            {entry.text}
          </div>
        </div>
      );
    case "assistant":
      return (
        <div className="max-w-[85%] rounded-lg px-3.5 py-2.5 text-[13px] leading-relaxed whitespace-pre-wrap break-words bg-bg-input text-text-base border border-border-strong/40">
          {entry.text}
        </div>
      );
    case "thought":
      return (
        <details className="text-[12px] text-text-muted">
          <summary className="flex items-center gap-1.5 cursor-pointer select-none">
            <Brain size={12} />
            Thinking
          </summary>
          <p className="mt-1 pl-5 whitespace-pre-wrap break-words">{entry.text}</p>
        </details>
      );
    case "tool":
      return (
        <details className="rounded-md border border-border-strong/40 bg-bg-input text-[12px]">
          <summary className="flex items-center gap-2 px-3 py-1.5 cursor-pointer select-none">
            <ToolStatusIcon status={entry.status} />
            <span className="font-medium text-text-base">{entry.name}</span>
            <span className="truncate font-mono text-text-muted">{entry.title}</span>
          </summary>
          {entry.output && (
            <pre className="px-3 py-2 border-t border-border-strong/40 text-[11px] text-text-muted whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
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
    <div className="rounded-lg border border-brand/40 bg-brand/10 px-3.5 py-3 text-[12px] space-y-2">
      <p className="font-medium text-text-base">{permission.title}</p>
      <pre className="font-mono text-[11px] text-text-base whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
        {permission.detail}
      </pre>
      {permission.reason && (
        <p className="text-[11px] text-text-muted">
          <span className="font-medium">The agent says:</span> {permission.reason}
        </p>
      )}
      {!permission.complete && (
        <p className="text-[11px] text-danger">This action is too long to show in full, so it can only be denied.</p>
      )}
      <div className="flex flex-wrap gap-2">
        {answerableOptions(permission).map((option) => (
          <button
            key={option.id}
            onClick={() => onAnswer(option.id)}
            className={`px-2.5 py-1 rounded-md transition-colors ${
              option.allows
                ? "bg-brand hover:bg-brand-hover text-white"
                : "bg-bg-input border border-border-strong/40 text-text-base hover:text-danger"
            }`}
          >
            {option.label}
          </button>
        ))}
      </div>
    </div>
  );
}
