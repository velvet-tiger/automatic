import { useState, type ReactNode } from "react";
import { CirclePlus, Loader2 } from "lucide-react";
import { effortLabel, modeLabel, providerLabel, type PendingSessionRequest } from "../../../lib/agentSessions";
import { useAgentModels } from "./ModelPicker";

/** One value the new session will run with. */
function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-text-muted">{name}</dt>
      <dd className="min-w-0 break-words text-text-base">{children}</dd>
    </>
  );
}

/**
 * A session the agent asked the user to start. Shows everything it will run
 * with and its whole brief, since pressing Start session runs exactly that.
 * It is in Automatic's hands, not the agent CLI's, so it asks in every
 * permission mode. A failed start shows its reason and can be tried again.
 *
 * `onAnswer` starts (true) or declines (false) the session. It rejects with
 * why it could not.
 */
export default function SessionRequestCard({
  request,
  onAnswer,
}: {
  request: PendingSessionRequest;
  onAnswer: (approve: boolean) => Promise<void>;
}) {
  // The answer being sent. Null: none.
  const [answering, setAnswering] = useState<"start" | "decline" | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const models = useAgentModels(request.agent, request.plan);
  const modelName = models.find((m) => m.id === request.model)?.label ?? request.model;
  const error = failure ?? request.error;

  const answer = async (approve: boolean) => {
    setAnswering(approve ? "start" : "decline");
    setFailure(null);
    try {
      await onAnswer(approve);
    } catch (e: unknown) {
      setFailure(e instanceof Error ? e.message : String(e));
    } finally {
      setAnswering(null);
    }
  };

  return (
    <section
      aria-label={`Start a new session: ${request.title}`}
      className="rounded-xl border border-warning/40 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm"
    >
      <p className="flex items-center gap-1.5 text-text-muted">
        <CirclePlus size={13} className="shrink-0 text-warning" />
        The agent asks to start a new session
      </p>
      <p className="text-[13px] font-medium text-text-base break-words">{request.title}</p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <Fact name="Project">
          {request.projectName}
          <span className="block font-mono text-[11px] text-text-muted">{request.folder}</span>
        </Fact>
        <Fact name="Agent">
          {providerLabel(request.agent)}
          {request.planLabel !== null && ` · ${request.planLabel}`}
        </Fact>
        <Fact name="Model">{modelName ?? "Default"}</Fact>
        <Fact name="Effort">{request.effort === null ? "Default" : effortLabel(request.effort)}</Fact>
        <Fact name="Permissions">{modeLabel(request.permissionMode)}</Fact>
        <Fact name="Works in">
          {!request.worktree
            ? "The project folder"
            : request.repository === null
              ? "A new worktree"
              : `A new worktree of ${request.repository}`}
        </Fact>
      </dl>
      <div className="space-y-1">
        <p className="text-text-muted">First message</p>
        <pre className="font-mono text-[11px] text-text-base whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar rounded-md bg-bg-base px-3 py-2">
          {request.prompt}
        </pre>
      </div>
      <p className="text-text-muted break-words">
        <span className="font-medium">The agent says:</span> {request.reason}
      </p>
      {error !== null && (
        <p role="alert" className="text-danger break-words">
          {error}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={answering !== null}
          onClick={() => void answer(true)}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
        >
          {answering === "start" && <Loader2 size={12} className="animate-spin" />}
          {answering === "start" ? "Starting" : "Start session"}
        </button>
        <button
          type="button"
          disabled={answering !== null}
          onClick={() => void answer(false)}
          className="px-3 py-1.5 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover transition-colors disabled:opacity-50"
        >
          Not now
        </button>
      </div>
    </section>
  );
}
