import { Loader2, ServerCog } from "lucide-react";
import { answerServerStart, type ServerStartRequest } from "../../../lib/agentSessions";
import { sendSessionRequestAnswer, useSessionRequestAnswer } from "../../../lib/sessionRequestAnswers";

/**
 * A saved dev server that the agent asked to start. The agent can have edited
 * the files the command reads, so only Start server runs it. A failed start
 * shows its reason and can be tried again.
 */
export default function ServerStartCard({ sessionId, request }: { sessionId: string; request: ServerStartRequest }) {
  const answer = useSessionRequestAnswer(request.requestId);
  const busy = answer.sending !== null;
  const send = (kind: "start" | "decline") =>
    void sendSessionRequestAnswer(request.requestId, kind, null, () => answerServerStart(sessionId, request, kind === "start"));

  return (
    <section
      aria-label={`The agent asks to start the dev server ${request.name}`}
      className="rounded-xl border border-warning/40 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm"
    >
      <p className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
        <ServerCog size={14} className="shrink-0 text-warning" />
        <span className="min-w-0 break-words">The agent asks to start the dev server {request.name}</span>
      </p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <dt className="text-text-muted">Command</dt>
        <dd className="min-w-0 break-all whitespace-pre-wrap font-mono text-text-base">{request.command}</dd>
        <dt className="text-text-muted">Runs</dt>
        <dd className="min-w-0 text-text-base">
          {request.checkout === "main" ? "The project's main checkout" : "This session's code"}
          <span className="block break-all text-[11px] text-text-muted">{request.folder}</span>
        </dd>
      </dl>
      <p className="text-text-muted break-words">
        <span className="font-medium">The agent says:</span> {request.reason}
      </p>
      <p className="text-text-muted">The command can run files the agent has changed.</p>
      {answer.error !== null && (
        <p role="alert" className="text-danger break-words">
          {answer.error}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={busy}
          onClick={() => send("start")}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
        >
          {answer.sending === "start" && <Loader2 size={12} className="animate-spin" />}
          {answer.sending === "start" ? "Starting" : "Start server"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => send("decline")}
          className="px-3 py-1.5 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover transition-colors disabled:opacity-50"
        >
          Not now
        </button>
      </div>
    </section>
  );
}
