import { uiText } from "../../../lib/i18n";
import { whenLabel } from "../../../lib/agentSessions";
import { isLiveStatus, statusLabel } from "../../../lib/orchestratorActivity";
import type { WorkRow } from "../../../lib/orchestrators";

/**
 * The Work tab: every worker the orchestrator started that is not
 * archived, as a table of task, project, what it is doing now and its last
 * activity. The rows come from live worker state (`orchestrator_work`), the
 * same list the orchestrator reads in its ledger. Open work comes first,
 * newest activity first. Merged and ended work follows, muted. A review
 * worker is marked as one. Clicking a row opens its session.
 */
export default function OrchestratorWork({
  work,
  projectName,
  onOpenSession,
}: {
  work: WorkRow[];
  projectName: (key: string) => string;
  onOpenSession: (sessionId: string) => void;
}) {
  if (work.length === 0) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">{uiText("No sessions yet. The work this orchestrator starts shows here.")}</p>;
  }
  const bySince = (a: WorkRow, b: WorkRow) => b.since.localeCompare(a.since);
  const live = (w: WorkRow) => isLiveStatus(w.status);
  const rows = [...work.filter(live).sort(bySince), ...work.filter((w) => !live(w)).sort(bySince)];
  return (
    <div className="flex-1 overflow-y-auto custom-scrollbar px-6 py-4">
      <table className="w-full border-collapse text-[13px]">
        <thead>
          <tr className="text-left text-[10px] font-semibold uppercase tracking-wider text-text-muted">
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">{uiText("Task")}</th>
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">{uiText("Project")}</th>
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">{uiText("Status")}</th>
            <th className="px-2.5 py-1.5 border-b border-border-strong/40 font-semibold">{uiText("Since")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((w) => {
            const open = live(w);
            return (
              <tr
                key={w.sessionId}
                onClick={() => onOpenSession(w.sessionId)}
                className={`cursor-pointer border-b border-border-strong/30 hover:bg-bg-sidebar ${open ? "" : "text-text-muted"}`}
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
                    {w.reviews && (
                      <span className="mr-1.5 px-1.5 py-px rounded bg-bg-input text-[11px] text-text-muted whitespace-nowrap">{uiText("Review")}</span>
                    )}
                    <span className={open ? "text-text-base" : ""}>{w.title}</span>
                  </button>
                </td>
                <td className="px-2.5 py-2 text-text-muted">{projectName(w.project)}</td>
                <td className="px-2.5 py-2">
                  <span
                    className={`px-2 py-0.5 rounded-full text-[11px] whitespace-nowrap ${
                      open ? "bg-success/15 text-success" : "bg-bg-input text-text-muted"
                    }`}
                  >
                    {statusLabel(w)}
                  </span>
                </td>
                <td className="px-2.5 py-2 text-text-muted whitespace-nowrap">{whenLabel(w.since)}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
