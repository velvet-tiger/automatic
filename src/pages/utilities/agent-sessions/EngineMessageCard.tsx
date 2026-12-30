import type { ReactNode } from "react";
import { Workflow } from "lucide-react";
import { engineEventText, type EngineEventNote, type EngineMessage } from "../../../lib/agentSessions";
import UserBubble from "./UserBubble";

/** How an engine message names and opens the worker sessions it is about. */
export interface EngineLinks {
  /** A worker's title, or null when the session list does not have it. */
  title: (sessionId: string) => string | null;
  open: (sessionId: string) => void;
  /** Whether the session list has it. A deleted session cannot be opened. */
  exists: (sessionId: string) => boolean;
}

/** A worker's short id, when nothing better names it. */
export function shortSessionId(sessionId: string): string {
  return `Session ${sessionId.slice(0, 8)}`;
}

/** A worker's name for an event: its title, else its short id and project. */
function workerLabel(event: EngineEventNote, links?: EngineLinks): string {
  if (!event.sessionId) return "A session";
  const title = links?.title(event.sessionId) ?? null;
  if (title) return title;
  const short = shortSessionId(event.sessionId);
  return event.label ? `${short} in ${event.label}` : short;
}

/**
 * Who sent the message in `event`, from the engine's record: another
 * orchestrator by name, or a session by the title it had then, else by what
 * the session list calls it. Null when the event is no such message.
 */
function senderName(event: EngineEventNote, links?: EngineLinks): string | null {
  if (event.kind === "orchestratorMessage") return event.fromName ?? null;
  if (event.kind !== "sessionMessage") return null;
  const title = event.fromName ?? (event.fromId ? links?.title(event.fromId) : null);
  if (title) return `the session "${title}"`;
  return event.fromId ? shortSessionId(event.fromId) : "a session";
}

/** A compact card for a message that is not the user's own. */
function MessageCard({ heading, children }: { heading: string; children: ReactNode }) {
  return (
    <div
      data-engine-message
      className="rounded-md border border-border-strong/40 bg-bg-input px-3 py-2 text-[12px] text-text-muted space-y-1.5"
    >
      <p className="flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider">
        <Workflow size={11} aria-hidden="true" />
        {heading}
      </p>
      {children}
    </div>
  );
}

/** The message's full text, folded away. */
function RawText({ summary, text }: { summary: string; text: string }) {
  return (
    <details>
      <summary className="cursor-pointer select-none hover:text-text-base">{summary}</summary>
      <pre className="mt-1.5 px-2 py-1.5 rounded border border-border-strong/40 bg-bg-sidebar text-[11px] whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
        {text}
      </pre>
    </details>
  );
}

/**
 * A message Automatic's orchestrator engine sent to a run, drawn as a
 * compact "From Automatic" card rather than as the user's message. It is
 * drawn from `message`, the list the engine recorded, never from the text,
 * which can hold worker data. Each worker event shows in plain words, with
 * Open session. What the user typed to the orchestrator, and the options
 * they picked, show as the user's bubbles, from the engine's record only.
 * A message from another orchestrator or from a session shows as a card
 * headed with its sender, with the name and text the engine recorded. The full text stays one
 * click away: "Run instructions" for a run's first message, else "New
 * events". A message with no record shows as one folded card.
 */
export default function EngineMessageCard({
  text,
  message,
  links,
}: {
  text: string;
  message: EngineMessage | null;
  links?: EngineLinks;
}) {
  if (message === null) {
    return (
      <MessageCard heading="From Automatic">
        <RawText summary="Message" text={text} />
      </MessageCard>
    );
  }
  // The user's own input, from the engine's record: typed messages, and the
  // option picked for a waiting item, shown alone.
  const userTexts = message.events.flatMap((e) =>
    e.kind === "userMessage" && e.userText ? [e.userText] : e.kind === "answer" && e.option ? [e.option] : [],
  );
  // Messages from other orchestrators and from sessions, from the engine's record.
  const peers = message.events.flatMap((e) => {
    const name = senderName(e, links);
    return name && e.messageText !== undefined ? [{ name, text: e.messageText }] : [];
  });
  const described = message.events.flatMap((event) => {
    const words = engineEventText(event, (e) => workerLabel(e, links));
    return words === null ? [] : [{ event, words }];
  });
  const showCard =
    message.kind === "instructions" || described.length > 0 || (userTexts.length === 0 && peers.length === 0);
  return (
    <>
      {showCard && (
        <MessageCard heading="From Automatic">
          {described.length > 0 && (
            <ul className="space-y-1">
              {described.map(({ event, words }, i) => {
                const sessionId = event.sessionId;
                return (
                  <li key={i} className="flex items-baseline gap-2 text-text-base">
                    <span className="min-w-0 flex-1 break-words">{words}</span>
                    {sessionId && links && (
                      <button
                        type="button"
                        onClick={() => links.open(sessionId)}
                        className="shrink-0 text-[11px] text-brand hover:underline"
                      >
                        Open session
                      </button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          <RawText summary={message.kind === "instructions" ? "Run instructions" : "New events"} text={text} />
        </MessageCard>
      )}
      {peers.map((p, i) => (
        <OrchestratorMessageCard key={`peer-${i}`} name={p.name} text={p.text} />
      ))}
      {userTexts.map((t, i) => (
        <UserBubble key={i} text={t} />
      ))}
    </>
  );
}

/**
 * A message from an orchestrator or a session, such as a worker's brief,
 * drawn as a "From <name>" card rather than as the user's message.
 */
export function OrchestratorMessageCard({ text, name }: { text: string; name: string }) {
  return (
    <MessageCard heading={`From ${name}`}>
      <p className="text-[13px] leading-relaxed text-text-base whitespace-pre-wrap break-words max-h-80 overflow-y-auto custom-scrollbar">
        {text}
      </p>
    </MessageCard>
  );
}

/**
 * A message a subagent received in its own conversation: its brief, or a
 * later message. Claude can add its own text to these, so the heading
 * does not claim the main agent wrote it.
 */
export function SubagentMessageCard({ text }: { text: string }) {
  return (
    <MessageCard heading="Message to the subagent">
      <p className="text-[13px] leading-relaxed text-text-base whitespace-pre-wrap break-words max-h-80 overflow-y-auto custom-scrollbar">
        {text}
      </p>
    </MessageCard>
  );
}
