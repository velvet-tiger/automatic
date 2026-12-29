import { FolderInput, Loader2 } from "lucide-react";
import { answerMoveRequest, modeLabel, type MoveRequest, type PermissionMode } from "../../../lib/agentSessions";
import { sendSessionRequestAnswer, useSessionRequestAnswer } from "../../../lib/sessionRequestAnswers";

/**
 * A move to another project that the agent proposed. It is in Automatic's
 * hands, not the agent CLI's, so it asks in every permission mode, and only
 * Move session moves anything. `mode` is shown because the session keeps it
 * in the new project. `working`: a turn runs, and the session can move only
 * between turns. A refused move shows its reason and can be tried again.
 */
export default function MoveRequestCard({
  sessionId,
  request,
  mode,
  working,
}: {
  sessionId: string;
  request: MoveRequest;
  mode: PermissionMode;
  working: boolean;
}) {
  const answer = useSessionRequestAnswer(request.requestId);
  const busy = answer.sending !== null;
  const send = (kind: "start" | "decline") =>
    void sendSessionRequestAnswer(request.requestId, kind, null, () => answerMoveRequest(sessionId, request, kind === "start"));

  return (
    <section
      aria-label={`The agent asks to move this session to ${request.projectName}`}
      className="rounded-xl border border-warning/40 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm"
    >
      <p className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
        <FolderInput size={14} className="shrink-0 text-warning" />
        The agent asks to move this session to another project
      </p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <dt className="text-text-muted">Project</dt>
        <dd className="min-w-0 break-words text-text-base">
          {request.projectName}
          <span className="block font-mono text-[11px] text-text-muted">{request.folder}</span>
        </dd>
        <dt className="text-text-muted">Permissions</dt>
        <dd className="min-w-0 break-words text-text-base">{modeLabel(mode)}</dd>
      </dl>
      <p className="text-text-muted break-words">
        <span className="font-medium">The agent says:</span> {request.reason}
      </p>
      <p className="text-text-muted">
        The agent then works in that project's folder. Your next message sends it this conversation. Files it changed here stay
        here, in the worktree if it has one.
      </p>
      {answer.error !== null && (
        <p role="alert" className="text-danger break-words">
          {answer.error}
        </p>
      )}
      {working && (
        <p role="status" className="text-text-muted">
          You can move the session when the agent finishes its turn.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={busy || working}
          onClick={() => send("start")}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
        >
          {answer.sending === "start" && <Loader2 size={12} className="animate-spin" />}
          {answer.sending === "start" ? "Moving" : "Move session"}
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
