import { uiText } from "../../../lib/i18n";
import { X } from "lucide-react";
import type { ReactNode } from "react";
import {
  activityColour,
  ORCHESTRATOR_STATE_LABELS,
  STAGE_LABELS,
  statusLine,
  type MapModel,
  type MapOrchestrator,
  type MapSession,
} from "../../../lib/agentMap";
import { providerLabel } from "../../../lib/agentSessions";

function Dot({ colour }: { colour: string }) {
  return <span className="h-[7px] w-[7px] flex-none rounded-full" style={{ background: colour }} aria-hidden="true" />;
}

function Heading({ children }: { children: ReactNode }) {
  return <h3 className="mb-1.5 mt-3 text-[10.5px] font-semibold uppercase tracking-wider text-text-muted">{children}</h3>;
}

function Row({ colour, children, meta }: { colour: string; children: ReactNode; meta?: string }) {
  return (
    <div className="flex items-center gap-2 py-0.5 text-text-base">
      <Dot colour={colour} />
      <span className="min-w-0 truncate">{children}</span>
      {meta !== undefined && <span className="ml-auto whitespace-nowrap text-[11px] text-text-muted">{meta}</span>}
    </div>
  );
}

const primaryButton =
  "rounded-md bg-brand px-2.5 py-1 text-[12px] font-medium text-white hover:bg-brand-hover focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50";

/** The stage pipeline: four steps, the current one filled. */
function StagePipeline({ stage }: { stage: number }) {
  return (
    <ol className="flex gap-[3px]" aria-label={uiText("Stage")}>
      {STAGE_LABELS.map((label, i) => (
        <li
          key={label}
          aria-current={i === stage ? "step" : undefined}
          className={`flex-1 rounded border py-1 text-center text-[10.5px] ${
            i === stage
              ? "border-brand bg-brand font-semibold text-white"
              : i < stage
                ? "border-border-strong/40 bg-bg-base text-text-muted"
                : "border-border-strong/40 bg-bg-base text-text-muted/60"
          }`}
        >
          {label}
        </li>
      ))}
    </ol>
  );
}

function SessionDetails({ session, model, onOpenSession }: { session: MapSession; model: MapModel; onOpenSession: (id: string) => void }) {
  const project = model.projects.get(session.project)?.name ?? session.project;
  const starter =
    session.orchestratorId === null
      ? "you"
      : (model.orchestrators.find((o) => o.id === session.orchestratorId)?.name ?? "an orchestrator");
  const reviewers = model.sessions.filter((s) => s.reviews === session.id);
  const author = session.reviews === null ? null : model.sessions.find((s) => s.id === session.reviews) ?? null;
  const title = session.reviews !== null ? "Review" : session.title;
  const subagents = session.subagents.length;

  return (
    <>
      <h2 className="mb-0.5 mr-5 text-[13.5px] font-semibold leading-snug text-text-base">
        {session.ref !== null && <span className="font-mono font-medium text-text-muted">{session.ref} </span>}
        {title}
      </h2>
      <div className="mb-2.5 flex flex-wrap items-center gap-1.5 text-[11.5px] text-text-muted">
        <span className="rounded border border-border-strong/40 bg-bg-base px-1.5 text-[11px]">{project}</span>
        <span>
          {providerLabel(session.agent)} {uiText("· started by")} {starter}
        </span>
      </div>
      <Row colour={activityColour(session.activity)}>{statusLine(session)}</Row>

      {session.stage !== null && (
        <>
          <Heading>{uiText("Stage")}</Heading>
          <StagePipeline stage={session.stage} />
        </>
      )}

      {session.need !== null && session.need.approvals.length > 0 && (
        <div className="mt-2.5 space-y-2">
          {session.need.approvals.map((a, i) => (
            <div key={`${a.orchestratorId}-${i}`} className="rounded-lg border border-warning/50 bg-warning/10 p-2.5 leading-snug text-text-base">
              <div className="mb-1 text-[11px] text-text-muted">{uiText("Waiting on you, from")} {a.orchestratorName}</div>
              {a.summary}
              {a.detail !== null && <div className="mt-1 text-[11.5px] text-text-muted">{a.detail}</div>}
            </div>
          ))}
        </div>
      )}

      <Heading>{uiText("Subagents")}</Heading>
      <div className="text-text-base">{subagents === 0 ? uiText("None running") : uiText("{0} running", subagents)}</div>

      {(reviewers.length > 0 || author !== null) && (
        <>
          <Heading>{uiText("Linked")}</Heading>
          {reviewers.map((r) => (
            <Row key={r.id} colour={activityColour(r.activity)} meta={statusLine(r)}>
              {uiText("Reviewer ·")} {providerLabel(r.agent)}
            </Row>
          ))}
          {author !== null && (
            <Row colour={activityColour(author.activity)} meta={statusLine(author)}>
              {uiText("Author ·")} {author.ref !== null ? `${author.ref} ` : ""}
              {author.title}
            </Row>
          )}
        </>
      )}

      <div className="mt-3 flex gap-1.5">
        <button type="button" className={primaryButton} onClick={() => onOpenSession(session.id)}>
          {uiText("Open session")}
        </button>
      </div>
    </>
  );
}

function OrchestratorDetails({ orchestrator, model, onOpenOrchestrator }: {
  orchestrator: MapOrchestrator;
  model: MapModel;
  onOpenOrchestrator: (id: string) => void;
}) {
  const workers = model.sessions.filter((s) => s.orchestratorId === orchestrator.id);
  const byStage = STAGE_LABELS.map((label, i) => ({ label, count: workers.filter((w) => (w.stage ?? 0) === i).length })).filter(
    (s) => s.count > 0,
  );
  return (
    <>
      <h2 className="mb-0.5 mr-5 text-[13.5px] font-semibold leading-snug text-text-base">{orchestrator.name}</h2>
      <div className="mb-2.5 flex flex-wrap items-center gap-1.5 text-[11.5px] text-text-muted">
        <span className="rounded border border-border-strong/40 bg-bg-base px-1.5 text-[11px]">{orchestrator.scopeName}</span>
        <span>{ORCHESTRATOR_STATE_LABELS[orchestrator.state]}</span>
      </div>

      <Heading>{uiText("Workers ·")} {workers.length}</Heading>
      {workers.length === 0 ? (
        <div className="text-text-muted">{uiText("No workers on the map")}</div>
      ) : (
        <>
          <div className="mb-1 text-[11.5px] text-text-muted">{byStage.map((s) => `${s.count} ${s.label.toLowerCase()}`).join(" · ")}</div>
          {workers.map((w) => (
            <Row key={w.id} colour={activityColour(w.activity)} meta={STAGE_LABELS[w.stage ?? 0]}>
              {w.ref !== null ? `${w.ref} ` : ""}
              {w.reviews !== null ? uiText("Review") : w.title}
            </Row>
          ))}
        </>
      )}

      {orchestrator.approvals.length > 0 && (
        <>
          <Heading>{uiText("Waiting on you ·")} {orchestrator.approvals.length}</Heading>
          {orchestrator.approvals.map((a) => (
            <Row key={a.key} colour="var(--warning)">
              {a.summary}
            </Row>
          ))}
        </>
      )}

      <div className="mt-3 flex gap-1.5">
        <button type="button" className={primaryButton} onClick={() => onOpenOrchestrator(orchestrator.id)}>
          {uiText("Open orchestrator")}
        </button>
      </div>
    </>
  );
}

/**
 * The card over the map's top right for the selected node. A session shows
 * its ref and title, project, agent, who started it, its stage, any
 * orchestrator item that names it, its running subagents and the reviewer
 * or author linked to it, with Open session. An orchestrator shows its
 * scope, state, workers by stage and the items waiting on the user, with
 * Open orchestrator. `selected` is a node id from `nodeIds`. Returns null
 * for anything else.
 */
export default function DetailPanel({ model, selected, onClose, onOpenSession, onOpenOrchestrator }: {
  model: MapModel;
  selected: string;
  onClose: () => void;
  onOpenSession: (id: string) => void;
  onOpenOrchestrator: (id: string) => void;
}) {
  let body: ReactNode = null;
  let label = "";
  if (selected.startsWith("session:")) {
    const session = model.sessions.find((s) => `session:${s.id}` === selected);
    if (session) {
      body = <SessionDetails session={session} model={model} onOpenSession={onOpenSession} />;
      label = "Session details";
    }
  } else if (selected.startsWith("orch:")) {
    const orchestrator = model.orchestrators.find((o) => `orch:${o.id}` === selected);
    if (orchestrator) {
      body = <OrchestratorDetails orchestrator={orchestrator} model={model} onOpenOrchestrator={onOpenOrchestrator} />;
      label = "Orchestrator details";
    }
  }
  if (body === null) return null;
  return (
    <section
      aria-label={label}
      className="absolute right-3 top-3 w-[300px] rounded-xl border border-border-strong/40 bg-bg-input p-3.5 text-[12.5px] shadow-lg"
    >
      <button
        type="button"
        aria-label={uiText("Close details")}
        onClick={onClose}
        className="absolute right-2 top-2 rounded p-0.5 text-text-muted hover:text-text-base focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50"
      >
        <X size={14} />
      </button>
      {body}
    </section>
  );
}
