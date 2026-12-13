import { whenLabel } from "../../../lib/agentSessions";
import { STAGE_LABEL, isLiveWork } from "../../../lib/orchestratorActivity";
import type { WorkItem } from "../../../lib/orchestrators";

/**
 * The Work tab: every session the orchestrator started, as a table of task,
 * project, stage and last update. Live work comes first, newest update
 * first. Ended and merged work follows, muted. Clicking a row opens its
 * session.
 */
export default function OrchestratorWork({
  work,
  projectName,
  onOpenSession,
}: {
  work: WorkItem[];
  projectName: (key: string) => string;
  onOpenSession: (sessionId: string) => void;
}) {
  if (work.length === 0) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">No sessions yet. The work this orchestrator starts shows here.</p>;
  }
  const byUpdate = (a: WorkItem, b: WorkItem) => b.updatedAt.localeCompare(a.updatedAt);
  const rows = [...work.filter(isLiveWork).sort(byUpdate), ...work.filter((w) => !isLiveWork(w)).sort(byUpdate)];
  return (
    <div className="flex-1 overflow-y-auto custom-scrollbar px-6 py-4">
      <table className="w-full border-collapse text-[13px]">
        <thead>
          <tr className="text-left text-[10px] font-semibold uppercase tracking-wider text-text-muted">
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">Task</th>
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">Project</th>
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">Stage</th>
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">Updated</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((w) => {
            const live = isLiveWork(w);
            return (
              <tr
                key={w.sessionId}
                onClick={() => onOpenSession(w.sessionId)}
                className={`cursor-pointer border-b border-border-strong/30 hover:bg-bg-sidebar ${live ? "" : "text-text-muted"}`}
              >
                <td className="px-2.5 py-2">
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onOpenSession(w.sessionId);
                    }}
                    className="text-left hover:underline"
                  >
                    {w.externalRef && (
                      <span className="mr-1.5 px-1.5 py-px rounded bg-brand/15 text-[11px] text-text-base whitespace-nowrap">
                        {w.externalRef}
                      </span>
                    )}
                    <span className={live ? "text-text-base" : ""}>{w.title}</span>
                  </button>
                </td>
                <td className="px-2.5 py-2 text-text-muted">{projectName(w.project)}</td>
                <td className="px-2.5 py-2">
                  <span
                    className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${
                      live ? "bg-success/15 text-success" : "bg-bg-input text-text-muted"
                    }`}
                  >
                    {STAGE_LABEL[w.stage]}
                  </span>
                </td>
                <td className="px-2.5 py-2 text-text-muted whitespace-nowrap">{whenLabel(w.updatedAt)}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
