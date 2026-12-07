import { useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AlertCircle, Brain, CircleCheck, CircleSlash, CircleX, Loader2, Play, Send, Square, Terminal } from "lucide-react";
import {
  AGENT_SESSION_EVENT,
  answerableOptions,
  applyEvent,
  canStartWith,
  cancelTurn,
  EMPTY_SESSION,
  listAgents,
  respondPermission,
  sendPrompt,
  startSession,
  stopAllSessions,
  stopSession,
  withUserPrompt,
  type AgentSetup,
  type AgentId,
  type PendingPermission,
  type SessionEventPayload,
  type SessionView,
  type ToolEntryStatus,
  type TranscriptEntry,
} from "../../lib/agentSessions";
import { loadProjectSummaries, projectKeyOf } from "../../lib/projectIdentity";

interface ProjectOption {
  /** local_key, or the name before a key exists. */
  key: string;
  name: string;
}

const SELECT_CLASS =
  "px-2.5 py-1 rounded-md text-[12px] text-text-base bg-bg-input border border-border-strong/40 hover:border-border-strong/70 focus:outline-none focus:ring-1 focus:ring-brand";

/**
 * Agent sessions spike: chat with the user's own Claude Code or Codex CLI in
 * a project's folder. Behind the `agent_sessions` flag.
 */
export default function AgentSessions() {
  const [agents, setAgents] = useState<AgentSetup[]>([]);
  const [agent, setAgent] = useState<AgentId>("claude");
  const [projects, setProjects] = useState<ProjectOption[]>([]);
  const [project, setProject] = useState("");
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const [view, setView] = useState<SessionView>(EMPTY_SESSION);
  const [input, setInput] = useState("");
  const [error, setError] = useState<string | null>(null);
  const bottomRef = useRef<HTMLDivElement>(null);

  // The session whose events the page shows. Events can arrive before
  // `startSession` returns the id, so they wait in `early` until it does.
  const current = useRef<string | null>(null);
  const early = useRef<SessionEventPayload[]>([]);
  const unmounted = useRef(false);

  useEffect(() => {
    // Sessions outlive a webview reload, but this page cannot reach them
    // any more, so end them rather than leave CLIs running unseen.
    stopAllSessions().catch((e: unknown) => setError(`Could not end earlier sessions: ${String(e)}`));
    listAgents()
      .then(setAgents)
      .catch((e: unknown) => setError(`Could not check the agent CLIs: ${String(e)}`));
    loadProjectSummaries()
      .then((summaries) => {
        const options = summaries.filter((s) => s.directory).map((s) => ({ key: projectKeyOf(s), name: s.name }));
        setProjects(options);
        setProject((prev) => prev || (options[0]?.key ?? ""));
      })
      .catch((e: unknown) => setError(`Could not load projects: ${String(e)}`));
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      if (current.current === null) {
        early.current.push(payload);
        return;
      }
      if (payload.sessionId !== current.current) return;
      setView((prev) => applyEvent(prev, payload.event));
      if (payload.event.type === "exited") {
        current.current = null;
        setSessionId(null);
      }
    })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for session events: ${String(e)}`));
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  // Stop the CLI when the page goes away, so no process is left running.
  useEffect(() => {
    unmounted.current = false;
    return () => {
      unmounted.current = true;
      // The page is gone, so there is nowhere to report a failure.
      if (current.current !== null) stopSession(current.current).catch(() => {});
    };
  }, []);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [view.entries, view.permissions]);

  const selectedAgent = agents.find((a) => a.agent === agent);
  const canStart = !sessionId && !starting && project !== "" && selectedAgent !== undefined && canStartWith(selectedAgent);

  const start = async () => {
    setError(null);
    setStarting(true);
    setView(EMPTY_SESSION);
    early.current = [];
    try {
      const id = await startSession(project, agent);
      if (unmounted.current) {
        // The page closed while the CLI was starting.
        stopSession(id).catch(() => {});
        return;
      }
      const waiting = early.current.filter((p) => p.sessionId === id);
      early.current = [];
      current.current = id;
      setSessionId(id);
      setView(waiting.reduce((v, p) => applyEvent(v, p.event), EMPTY_SESSION));
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setStarting(false);
    }
  };

  const run = (action: () => Promise<void>) => {
    action().catch((e: unknown) => setError(String(e)));
  };

  const send = () => {
    const text = input.trim();
    if (!sessionId || !text || view.turnActive) return;
    setInput("");
    setView((prev) => withUserPrompt(prev, text));
    run(() => sendPrompt(sessionId, text));
  };

  return (
    <div className="flex flex-col h-full">
      {/* ── Header ── */}
      <div className="border-b border-border-strong/40 px-5 py-3 flex items-center gap-3 bg-bg-base shrink-0">
        <Terminal size={15} className="text-brand" />
        <span className="text-[13px] font-medium text-text-base">Agent Sessions</span>

        <select
          aria-label="Agent"
          value={agent}
          disabled={sessionId !== null}
          onChange={(e) => {
            const picked = agents.find((a) => a.agent === e.target.value);
            if (picked) setAgent(picked.agent);
          }}
          className={SELECT_CLASS}
        >
          {agents.map((a) => (
            <option key={a.agent} value={a.agent}>
              {a.label}
              {a.version ? ` ${a.version}` : ""}
              {canStartWith(a) ? "" : " (unavailable)"}
            </option>
          ))}
        </select>

        <select
          aria-label="Project"
          value={project}
          disabled={sessionId !== null}
          onChange={(e) => setProject(e.target.value)}
          className={`${SELECT_CLASS} max-w-[220px]`}
        >
          {projects.length === 0 && <option value="">No projects with a folder</option>}
          {projects.map((p) => (
            <option key={p.key} value={p.key}>
              {p.name}
            </option>
          ))}
        </select>

        {view.model && <span className="text-[11px] text-text-muted font-mono">{view.model}</span>}

        <div className="ml-auto flex items-center gap-2">
          {sessionId ? (
            <button
              onClick={() => run(() => stopSession(sessionId))}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] text-text-base bg-bg-input border border-border-strong/40 hover:text-red-400 transition-colors"
            >
              <Square size={11} />
              End session
            </button>
          ) : (
            <button
              onClick={() => void start()}
              disabled={!canStart}
              className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
            >
              {starting ? <Loader2 size={11} className="animate-spin" /> : <Play size={11} />}
              Start session
            </button>
          )}
        </div>
      </div>

      {selectedAgent?.message && !sessionId && (
        <div className="px-5 py-2 text-[12px] text-amber-400 border-b border-border-strong/40 bg-bg-base">
          {selectedAgent.message}
          {selectedAgent.fix && <code className="ml-2 font-mono">{selectedAgent.fix}</code>}
        </div>
      )}

      {/* ── Transcript ── */}
      <div className="flex-1 overflow-y-auto px-5 py-4 space-y-3 custom-scrollbar">
        {view.entries.length === 0 && (
          <div className="flex flex-col items-center justify-center h-full text-center text-text-muted select-none">
            <Terminal size={32} className="mb-3 opacity-30" />
            <p className="text-[13px] font-medium mb-1">Run an agent in a project</p>
            <p className="text-[12px] opacity-70">
              Uses the CLI you installed and its sign-in, so it runs on your own plan.
            </p>
          </div>
        )}

        {view.entries.map((entry, i) => (
          <Entry key={i} entry={entry} />
        ))}

        {view.permissions.map((permission) => (
          <PermissionCard
            key={permission.requestId}
            permission={permission}
            onAnswer={(optionId) =>
              sessionId && run(() => respondPermission(sessionId, permission.requestId, optionId))
            }
          />
        ))}

        {error && (
          <div className="flex items-start gap-2 rounded-lg border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-[12px] text-red-400">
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
            disabled={!sessionId}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                e.preventDefault();
                send();
              }
            }}
            placeholder={sessionId ? "Ask the agent… (Cmd+Enter to send)" : "Start a session first"}
            rows={3}
            className="flex-1 bg-bg-input border border-border-strong/40 rounded-lg text-[13px] text-text-base px-3 py-2 resize-none focus:outline-none focus:ring-1 focus:ring-brand placeholder:text-text-muted/50 custom-scrollbar disabled:opacity-50"
          />
          {view.turnActive && sessionId ? (
            <button
              onClick={() => run(() => cancelTurn(sessionId))}
              title="Stop this turn"
              className="flex items-center justify-center w-9 h-9 mb-0.5 rounded-lg bg-bg-input border border-border-strong/40 text-text-base hover:text-red-400 transition-colors"
            >
              <Square size={14} />
            </button>
          ) : (
            <button
              onClick={send}
              disabled={!sessionId || !input.trim()}
              title="Send"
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
      return (
        <p className={`text-[12px] ${entry.tone === "error" ? "text-red-400" : "text-text-muted"}`}>{entry.text}</p>
      );
  }
}

function ToolStatusIcon({ status }: { status: ToolEntryStatus }) {
  switch (status) {
    case "running":
      return <Loader2 size={12} className="animate-spin text-text-muted shrink-0" />;
    case "completed":
      return <CircleCheck size={12} className="text-green-500 shrink-0" />;
    case "declined":
      return <CircleSlash size={12} className="text-text-muted shrink-0" />;
    case "failed":
      return <CircleX size={12} className="text-red-400 shrink-0" />;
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
        <p className="text-[11px] text-red-400">
          This action is too long to show in full, so it can only be denied.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        {answerableOptions(permission).map((option) => (
          <button
            key={option.id}
            onClick={() => onAnswer(option.id)}
            className={`px-2.5 py-1 rounded-md transition-colors ${
              option.allows
                ? "bg-brand hover:bg-brand-hover text-white"
                : "bg-bg-input border border-border-strong/40 text-text-base hover:text-red-400"
            }`}
          >
            {option.label}
          </button>
        ))}
      </div>
    </div>
  );
}
