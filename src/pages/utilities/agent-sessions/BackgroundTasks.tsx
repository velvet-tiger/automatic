import { ChevronRight, Loader2, Terminal } from "lucide-react";
import { awaitedTasks, backgroundTasksLabel, type SessionSummary } from "../../../lib/agentSessions";

/**
 * The line under a chat whose agent left background tasks open between
 * turns. It opens to a list of what each task is. It spins only while the
 * agent may be waiting for one. For servers it left running the Next Step
 * bar shows too, so the line warns that its archive buttons stop them.
 */
export default function BackgroundTasks({ session }: { session: SessionSummary }) {
  const label = backgroundTasksLabel(session);
  if (label === null) return null;
  const waiting = awaitedTasks(session) > 0;
  const Icon = waiting ? Loader2 : Terminal;
  const line = (
    <>
      <Icon size={13} className={waiting ? "shrink-0 animate-spin" : "shrink-0"} />
      <span>{label}</span>
      {!waiting && <span className="text-[11px]">Archiving this chat stops {session.backgroundTasks === 1 ? "it" : "them"}.</span>}
    </>
  );
  const tasks = session.backgroundTaskDescriptions ?? [];
  if (tasks.length === 0) return <p className="flex items-center gap-2 text-[13px] text-text-muted">{line}</p>;
  return (
    <details className="group text-[13px] text-text-muted">
      <summary className="flex w-fit cursor-pointer select-none list-none items-center gap-2 hover:text-text-base [&::-webkit-details-marker]:hidden">
        {line}
        <ChevronRight size={13} className="shrink-0 transition-transform group-open:rotate-90" />
      </summary>
      <ul aria-label="Background tasks" className="mt-1.5 space-y-1 pl-5 text-[12px]">
        {tasks.map((task, i) => (
          // The agent can describe two tasks the same way, and the list has no state to keep.
          <li key={i} className="break-words">{task || "Unnamed task"}</li>
        ))}
      </ul>
    </details>
  );
}
