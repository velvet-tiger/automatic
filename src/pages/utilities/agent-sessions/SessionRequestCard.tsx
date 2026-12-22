import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { CirclePlus, Loader2, TriangleAlert } from "lucide-react";
import { effortLabel, modeLabel, providerLabel, type PendingSessionRequest, type SessionRequestAnswerKind } from "../../../lib/agentSessions";
import { sendSessionRequestAnswer, useSessionRequestAnswer } from "../../../lib/sessionRequestAnswers";
import type { EngineLinks } from "./EngineMessageCard";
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

/** Menlo first, because it draws a box for a character that no font has. The
 * other monospace fonts leave a blank, which could hide text. */
const BRIEF_FONT = "Menlo, var(--font-mono)";

/**
 * The new session's first message. A long one starts folded, and then says
 * that part of it is out of view, so it never looks shorter than it is.
 */
function Brief({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const [cut, setCut] = useState(false);
  const box = useRef<HTMLPreElement>(null);
  // Measured, because how many lines the text takes depends on the width.
  useLayoutEffect(() => {
    const el = box.current;
    if (el === null || open) return;
    const measure = () => setCut(el.scrollHeight > el.clientHeight + 1);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [text, open]);
  const lines = text.split("\n").length;

  return (
    <div className="space-y-1">
      <p className="text-text-muted">First message, written by the agent</p>
      <pre
        ref={box}
        style={{ fontFamily: BRIEF_FONT }}
        className={`font-mono text-[11px] text-text-base whitespace-pre-wrap break-words rounded-md bg-bg-base px-3 py-2 ${
          open ? "" : "max-h-64 overflow-y-auto custom-scrollbar"
        }`}
      >
        {text}
      </pre>
      {cut && !open && (
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-warning">
          <TriangleAlert size={12} className="shrink-0" />
          Part of this message is out of view ({lines === 1 ? "1 line" : `${lines} lines`}, {text.length.toLocaleString()} characters).
          <button type="button" onClick={() => setOpen(true)} className="text-brand hover:underline">
            Show all
          </button>
        </p>
      )}
      {open && (
        <button type="button" onClick={() => setOpen(false)} className="text-brand hover:underline">
          Show less
        </button>
      )}
    </div>
  );
}

/** What the start button says while its answer is on its way, and before. */
function startLabel(sending: boolean, starting: boolean): string {
  if (starting) return sending ? "Checking" : "Check again";
  return sending ? "Starting" : "Start session";
}

/**
 * A session the agent asked the user to start. Shows everything it will run
 * with and its whole brief, since pressing Start session runs exactly that.
 * It is in Automatic's hands, not the agent CLI's, so it asks in every
 * permission mode. A failed start shows its reason and can be tried again.
 * One whose CLI has not answered yet says so, and closes by itself when it
 * does. No button starts a session then: Check again finds out how it went.
 *
 * `onAnswer` sends what the user pressed. It rejects with why that failed. `links` opens a session that is starting.
 */
export default function SessionRequestCard({
  pending,
  links,
  onAnswer,
}: {
  pending: PendingSessionRequest;
  links?: EngineLinks;
  onAnswer: (answer: SessionRequestAnswerKind) => Promise<void>;
}) {
  const { request, starting } = pending;
  const answer = useSessionRequestAnswer(request.requestId);
  const models = useAgentModels(request.agent, request.plan);
  const modelName = models.find((m) => m.id === request.model)?.label ?? request.model;
  const agent = providerLabel(request.agent);
  // The transcript's error wins once it is newer, so a refused click never
  // hides why the CLI failed.
  const error = pending.error === answer.errorBefore ? (answer.error ?? pending.error) : pending.error;
  const busy = answer.sending !== null;
  const confirm = starting ? "check" : "start";
  const send = (kind: SessionRequestAnswerKind) =>
    void sendSessionRequestAnswer(request.requestId, kind, pending.error, () => onAnswer(kind));

  return (
    <section
      aria-label={`The agent asks to start a new session: ${request.title}`}
      className="rounded-xl border border-warning/40 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm"
    >
      <p className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
        <CirclePlus size={14} className="shrink-0 text-warning" />
        The agent asks to start a new session
      </p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <Fact name="Title from the agent">{`"${request.title}"`}</Fact>
        <Fact name="Project">
          {request.projectName}
          <span className="block font-mono text-[11px] text-text-muted">{request.folder}</span>
        </Fact>
        <Fact name="Agent">
          {agent}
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
      {request.modelUnchecked && (
        <p className="text-warning">
          The model was not checked, because Automatic could not confirm it with {agent}. The session fails if {agent} does not
          have this model and effort.
        </p>
      )}
      <Brief text={request.prompt} />
      <p className="text-text-muted break-words">
        <span className="font-medium">The agent says:</span> {request.reason}
      </p>
      {error !== null && (
        <p role="alert" className="text-danger break-words">
          {error}
        </p>
      )}
      {starting && (
        <p role="status" className="flex flex-wrap items-center gap-x-2 gap-y-1 text-text-base">
          The new session is running, but {agent} has not answered yet. This card closes when it does.
          {links?.exists(request.requestId) && (
            <button type="button" onClick={() => links.open(request.requestId)} className="text-brand hover:underline">
              Open session
            </button>
          )}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          disabled={busy}
          onClick={() => send(confirm)}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
        >
          {answer.sending === confirm && <Loader2 size={12} className="animate-spin" />}
          {startLabel(answer.sending === confirm, starting)}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => send("decline")}
          className="px-3 py-1.5 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover transition-colors disabled:opacity-50"
        >
          {starting ? "End it" : "Not now"}
        </button>
      </div>
    </section>
  );
}
