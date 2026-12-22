import { Plus, Workflow } from "lucide-react";
import { orchestratorSummaryLine, orchestratorsForView } from "../../../lib/orchestrators";
import { useUi2 } from "../../../lib/ui2";
import { useAgentSessions } from "./AgentSessionsProvider";
import ScheduleIndicator from "./ScheduleIndicator";

/**
 * The orchestrators pinned above the session list. Each row is one line: the
 * orchestrator's name, then its work, such as "3 working, 1 needs you". The
 * name shortens first; the full text shows on hover. In UI 2.0 the work
 * shortens first, and leaves out the count the badge shows. A count of items that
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
  const ui2 = useUi2();
  const shown = orchestratorsForView(orchestrators, projectFilter, scopeFilter);

  return (
    <section aria-label="Orchestrators">
      <div className="flex items-center px-3 mb-1">
        <h2 className="flex-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted ui2:text-[11px] ui2:font-medium ui2:normal-case ui2:tracking-normal ui2:text-text-subtle">Orchestrators</h2>
        <button
          type="button"
          onClick={showNewOrchestrator}
          aria-label="New orchestrator"
          title="New orchestrator"
          className={`p-0.5 rounded transition-colors ${
            creatingOrchestrator ? "bg-bg-sidebar text-text-base ui2:bg-selected" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
          }`}
        >
          <Plus size={13} />
        </button>
      </div>
      {shown.length === 0 ? (
        <p className="px-3 text-[11px] text-text-muted">An orchestrator can answer routine questions for you.</p>
      ) : (
        <ul className="space-y-0.5">
          {shown.map((o) => (
            <li key={o.id}>
              <button
                type="button"
                onClick={() => openOrchestrator(o.id)}
                title={`${o.name}: ${orchestratorSummaryLine(o)}`}
                className={`w-full flex items-center gap-2 text-left px-3 py-1 rounded-md transition-colors ${
                  o.id === orchestratorId ? "bg-bg-sidebar ui2:bg-selected" : "hover:bg-bg-sidebar ui2:hover:bg-hovered"
                }`}
              >
                <Workflow size={14} aria-hidden="true" className={`shrink-0 ${o.paused ? "text-text-muted" : "text-brand"}`} />
                {/* In UI 2.0 the summary gives up its space before the name does. */}
                <span className="flex-1 min-w-0 flex items-center gap-1.5 ui2:mr-auto ui2:flex-initial">
                  <span className="min-w-0 truncate text-[13px] font-medium text-text-base ui2:font-normal">{o.name}</span>
                  <ScheduleIndicator schedule={o} paused={o.paused} />
                </span>
                <span className="max-w-[55%] truncate text-[11px] text-text-muted ui2:max-w-none ui2:min-w-0 ui2:shrink-[999] ui2:text-text-subtle">
                  {orchestratorSummaryLine(o, ui2)}
                </span>
                {o.needsYou > 0 && (
                  <span
                    aria-label={`${o.needsYou} need you`}
                    title={o.paused ? "Waiting on you. Resume the orchestrator to answer." : "Waiting on you"}
                    className={`shrink-0 min-w-[18px] px-1 rounded-full text-[10px] font-semibold leading-[18px] text-center ${
                      o.paused ? "bg-bg-sidebar text-text-muted ui2:bg-selected" : "bg-warning/15 text-warning ui2:text-warning-text"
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
