import { Briefcase, Loader2 } from "lucide-react";
import { answerWorkTypeRequest, PROMPT_PENDING_NOTICE, type WorkTypeRequest } from "../../../lib/agentSessions";
import { sendSessionRequestAnswer, useSessionRequestAnswer } from "../../../lib/sessionRequestAnswers";

/**
 * A change of work type that the agent asked for. It is in Automatic's hands,
 * not the agent CLI's, so it asks in every permission mode, and only Change
 * work type changes anything. `blocked` says why the type cannot change now,
 * or is null when it can. The user can always decline. A refused change shows
 * its reason and can be tried again.
 */
export default function WorkTypeRequestCard({
  sessionId,
  request,
  blocked,
}: {
  sessionId: string;
  request: WorkTypeRequest;
  blocked: string | null;
}) {
  const answer = useSessionRequestAnswer(request.requestId);
  // The agent may still take the change, so neither button may work until it
  // does, or until the session can no longer take it.
  const pending = answer.error === PROMPT_PENDING_NOTICE && blocked === null;
  const busy = answer.sending !== null || pending;
  const send = (kind: "start" | "decline") =>
    void sendSessionRequestAnswer(request.requestId, kind, null, () => answerWorkTypeRequest(sessionId, request, kind === "start"));

  return (
    <section
      aria-label={`The agent asks to change the work type to ${request.name}`}
      className="rounded-xl border border-warning/40 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm"
    >
      <p className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
        <Briefcase size={14} className="shrink-0 text-warning" />
        The agent asks to change this session's work type
      </p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <dt className="text-text-muted">Now</dt>
        <dd className="min-w-0 break-words text-text-base">{request.current}</dd>
        <dt className="text-text-muted">Change to</dt>
        <dd className="min-w-0 break-words text-text-base">
          {request.name}
          {request.summary !== "" && <span className="block text-[11px] text-text-muted">{request.summary}</span>}
        </dd>
      </dl>
      <p className="text-text-muted break-words">
        <span className="font-medium">The agent says:</span> {request.reason}
      </p>
      <p className="text-text-muted">
        A work type decides how the agent plans, reviews and reports. Effort and worktree stay as they are.
      </p>
      {answer.error !== null && (
        <p role="alert" className="text-danger break-words">
          {answer.error}
        </p>
      )}
      {blocked !== null && (
        <p role="status" className="text-text-muted">
          {blocked}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={busy || blocked !== null}
          onClick={() => send("start")}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
        >
          {answer.sending === "start" && <Loader2 size={12} className="animate-spin" />}
          {answer.sending === "start" ? "Changing" : "Change work type"}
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
