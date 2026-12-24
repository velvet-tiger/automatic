import { uiText } from "../../../lib/i18n";
import { Plus, Workflow } from "lucide-react";
import { orchestratorSummaryLine, orchestratorsForView } from "../../../lib/orchestrators";
import { useAgentSessions } from "./AgentSessionsProvider";
import ScheduleIndicator from "./ScheduleIndicator";

/**
 * The orchestrators pinned above the session list. Each row is one line: the
 * orchestrator's name, then its work, such as "3 working, 1 needs you". The
 * name shortens first; the full text shows on hover. A count of items that
 * need the user shows as an amber badge, muted while the orchestrator is
 * paused. Selecting a row opens the orchestrator's view. The plus button
 * opens the form for a new one.
 *
 * In a project's Sessions area only orchestrators whose scope holds the
 * project show; in a group view, those that share a project with it.
 */
export default function OrchestratorList() {
  const {
    orchestrators,
    projectFilter,
    scopeFilter,
    orchestratorId,
    openOrchestrator,
    creatingOrchestrator,
    showNewOrchestrator,
  } = useAgentSessions();
  const shown = orchestratorsForView(orchestrators, projectFilter, scopeFilter);

  return (
    <section aria-label={uiText("Orchestrators")}>
      <div className="flex items-center px-3 mb-1">
        <h2 className="flex-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">{uiText("Orchestrators")}</h2>
        <button
          type="button"
          onClick={showNewOrchestrator}
          aria-label={uiText("New orchestrator")}
          title={uiText("New orchestrator")}
          className={`p-0.5 rounded transition-colors ${
            creatingOrchestrator ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
          }`}
        >
          <Plus size={13} />
        </button>
      </div>
      {shown.length === 0 ? (
        <p className="px-3 text-[11px] text-text-muted">{uiText("An orchestrator can answer routine questions for you.")}</p>
      ) : (
        <ul className="space-y-0.5">
          {shown.map((o) => (
            <li key={o.id}>
              <button
                type="button"
                onClick={() => openOrchestrator(o.id)}
                title={`${o.name}: ${orchestratorSummaryLine(o)}`}
                className={`w-full flex items-center gap-2 text-left px-3 py-1 rounded-md transition-colors ${
                  o.id === orchestratorId ? "bg-bg-sidebar" : "hover:bg-bg-sidebar"
                }`}
              >
                <Workflow size={14} aria-hidden="true" className={`shrink-0 ${o.paused ? "text-text-muted" : "text-brand"}`} />
                <span className="flex-1 min-w-0 flex items-center gap-1.5">
                  <span className="min-w-0 truncate text-[13px] font-medium text-text-base">{o.name}</span>
                  <ScheduleIndicator schedule={o} paused={o.paused} />
                </span>
                <span className="max-w-[55%] truncate text-[11px] text-text-muted">{orchestratorSummaryLine(o)}</span>
                {o.needsYou > 0 && (
                  <span
                    aria-label={uiText("{0} need you", o.needsYou)}
                    title={o.paused ? uiText("Waiting on you. Resume the orchestrator to answer.") : uiText("Waiting on you")}
                    className={`shrink-0 min-w-[18px] px-1 rounded-full text-[10px] font-semibold leading-[18px] text-center ${
                      o.paused ? "bg-bg-sidebar text-text-muted" : "bg-warning/15 text-warning"
                    }`}
                  >
                    {o.needsYou}
                  </span>
                )}
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
