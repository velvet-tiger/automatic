import { Workflow } from "lucide-react";
import { engineEventText, parseEngineMessage, type EngineEvent } from "../../../lib/agentSessions";
import UserBubble from "./UserBubble";

/** How an engine message names and opens the worker sessions it is about. */
export interface EngineLinks {
  /** A worker's name for the user, such as its title. */
  label: (sessionId: string) => string;
  open: (sessionId: string) => void;
}

/** A worker's short id, when nothing better names it. */
export function shortSessionId(sessionId: string): string {
  return `Session ${sessionId.slice(0, 8)}`;
}

/**
 * A message Automatic's orchestrator engine sent to a run, drawn as a
 * compact "From Automatic" card rather than as the user's message. Each
 * event it can read shows in plain words, with Open session for a worker.
 * The full text stays one click away: "Run instructions" for a run's first
 * message, else "New events". What the user wrote to the orchestrator
 * reached the run inside these messages, so it still shows as the user's.
 */
export default function EngineMessageCard({ text, links }: { text: string; links?: EngineLinks }) {
  const message = parseEngineMessage(text);
  const label = links?.label ?? shortSessionId;
  const userMessages = message.events.filter((e): e is Extract<EngineEvent, { kind: "userMessage" }> => e.kind === "userMessage");
  const others = message.events.filter((e) => e.kind !== "userMessage");
  const described = others.map((event) => ({ event, words: engineEventText(event, label) }));
  const unread = described.some((d) => d.words === null);
  const showCard = message.kind === "instructions" || others.length > 0 || userMessages.length === 0;
  return (
    <>
      {showCard && (
        <div
          data-engine-message
          className="rounded-md border border-border-strong/40 bg-bg-input px-3 py-2 text-[12px] text-text-muted space-y-1.5"
        >
          <p className="flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider">
            <Workflow size={11} aria-hidden="true" />
            From Automatic
          </p>
          {described.some((d) => d.words !== null) && (
            <ul className="space-y-1">
              {described.map(({ event, words }, i) =>
                words === null ? null : (
                  <li key={i} className="flex items-baseline gap-2 text-text-base">
                    <span className="min-w-0 flex-1 break-words">{words}</span>
                    {"sessionId" in event && links && (
                      <button
                        type="button"
                        onClick={() => links.open(event.sessionId)}
                        className="shrink-0 text-[11px] text-brand hover:underline"
                      >
                        Open session
                      </button>
                    )}
                  </li>
                ),
              )}
            </ul>
          )}
          <details>
            <summary className="cursor-pointer select-none hover:text-text-base">
              {message.kind === "instructions" ? "Run instructions" : unread || others.length === 0 ? "New events" : "Full message"}
            </summary>
            <pre className="mt-1.5 px-2 py-1.5 rounded border border-border-strong/40 bg-bg-sidebar text-[11px] whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
              {text}
            </pre>
          </details>
        </div>
      )}
      {userMessages.map((m, i) => (
        <UserBubble key={i} text={m.text} />
      ))}
    </>
  );
}
