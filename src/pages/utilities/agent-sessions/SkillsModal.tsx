import { useEffect, useId, useRef, useState } from "react";
import { AlertCircle, Briefcase, Loader2, Play, Search, Sparkles, X } from "lucide-react";
import { providerLabel, type AgentId } from "../../../lib/agentSessions";
import { FooterSelect } from "../../../components/FooterSelect";
import type { WorkType } from "../../../lib/workTypes";
import {
  loadSessionSkills,
  skillInvocation,
  skillMessage,
  type SessionSkill,
  type SessionSkillLists,
  type SkillScope,
} from "./skills";

const TABS: { scope: SkillScope; label: string }[] = [
  { scope: "project", label: "Project Skills" },
  { scope: "library", label: "Library Skills" },
];

/** Why a missing skill's Run is off, and where to fix it. */
const MISSING_SKILL_REASON =
  "This skill is not in your library, so the agent may not have it. Open the project and use the problem list at the top to restore or remove it.";

/**
 * The skills a session can run, on two tabs, each skill with a Run button.
 * Project Skills are synced into the project, and Run sends the skill's
 * name. Library Skills are the rest of Automatic's skills, and Run sends
 * the skill's text. Either way the text in the context box goes as the
 * skill's input. That box edits the session's message box, so text typed in
 * either one is kept when the list closes. `canRun` false keeps the list
 * readable but turns Run off, and `blockedReason` says why. A project skill
 * the library no longer has is listed with Run off. Without a project there
 * are no tabs, only the library's skills.
 *
 * With `workType`, a picker above the footer sets how the new session works.
 * A session that is already open has a fixed type, so it passes none.
 */
export default function SkillsModal({
  project,
  projectName,
  agent,
  args,
  onArgsChange,
  canRun,
  blockedReason,
  workType,
  onRun,
  onClose,
}: {
  /** The project's local key or name, or null for a session with no project of its own. */
  project: string | null;
  projectName: string;
  agent: AgentId;
  /** The text in the message box, sent with the skill. */
  args: string;
  /** Called with the new text when the user edits the context box. */
  onArgsChange: (args: string) => void;
  canRun: boolean;
  /** Shown when `canRun` is false. */
  blockedReason: string;
  /** The work type a new session starts with, and the types on offer. */
  workType?: {
    value: string;
    types: readonly WorkType[];
    onChange: (id: string) => void;
  };
  /** Called with the message that runs the chosen skill. */
  onRun: (message: string) => void;
  onClose: () => void;
}) {
  const titleId = useId();
  const [lists, setLists] = useState<SessionSkillLists | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [tab, setTab] = useState<SkillScope>("project");
  const scope: SkillScope = project === null ? "library" : tab;
  /** The library skill being read before it is sent. */
  const [preparing, setPreparing] = useState<string | null>(null);
  const [runError, setRunError] = useState<string | null>(null);
  // A library skill is read before it is sent. If the list closes first,
  // the user has changed their mind, so nothing is sent.
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  useEffect(() => {
    let current = true;
    setLists(null);
    setError(null);
    loadSessionSkills(project)
      .then((loaded) => {
        if (current) setLists(loaded);
      })
      .catch((e: unknown) => {
        if (current) setError(String(e));
      });
    return () => {
      current = false;
    };
  }, [project]);

  useEffect(() => {
    const closeOnEscape = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  const skills: SessionSkill[] | null = lists === null ? null : lists[scope];
  const tabbed = lists !== null && project !== null;
  const needle = query.trim().toLowerCase();
  const shown = (skills ?? []).filter(
    (s) => needle === "" || s.name.toLowerCase().includes(needle) || s.description?.toLowerCase().includes(needle),
  );

  const run = (skill: SessionSkill) => {
    if (skill.missing) return;
    setRunError(null);
    if (scope === "project") {
      onRun(skillInvocation(agent, skill.name, args));
      return;
    }
    setPreparing(skill.name);
    skillMessage(agent, { name: skill.name, scope: "library" }, args)
      .then((message) => {
        if (open.current) onRun(message);
      })
      .catch((e: unknown) => {
        if (open.current) setRunError(e instanceof Error ? e.message : String(e));
      })
      .finally(() => {
        if (open.current) setPreparing(null);
      });
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="flex flex-col w-[560px] max-w-[calc(100vw-48px)] max-h-[min(640px,calc(100vh-96px))] bg-bg-sidebar border border-border-strong/40 rounded-xl shadow-2xl overflow-hidden"
      >
        <div className="flex items-center gap-2 px-5 py-3 border-b border-border-strong/40 shrink-0">
          <Sparkles size={14} className="text-text-muted" />
          <span id={titleId} className="text-[13px] font-medium text-text-base truncate">
            {project === null ? "Library Skills" : `Skills in ${projectName}`}
          </span>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            title="Close"
            className="ml-auto flex items-center justify-center w-6 h-6 rounded-md text-text-muted hover:bg-surface-hover hover:text-text-base"
          >
            <X size={14} />
          </button>
        </div>

        {tabbed && (
          <div role="tablist" aria-label="Skill sources" className="flex gap-1 px-4 pt-3 shrink-0">
            {TABS.map(({ scope: tabScope, label }) => {
              const selected = tabScope === scope;
              return (
                <button
                  key={tabScope}
                  type="button"
                  role="tab"
                  id={`${titleId}-${tabScope}`}
                  aria-selected={selected}
                  aria-controls={`${titleId}-panel`}
                  onClick={() => {
                    setTab(tabScope);
                    setRunError(null);
                  }}
                  className={`flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] transition-colors ${
                    selected
                      ? "bg-bg-input text-text-base border border-border-strong/40"
                      : "text-text-muted hover:text-text-base border border-transparent"
                  }`}
                >
                  {label}
                  <span className="text-[11px] text-text-muted">{lists[tabScope].length}</span>
                </button>
              );
            })}
          </div>
        )}

        {skills !== null && skills.length > 0 && (
          <label className="flex items-center gap-2 mx-4 mt-3 px-3 py-1.5 rounded-md border border-border-strong/40 bg-bg-input text-[12px] shrink-0">
            <Search size={13} className="shrink-0 text-text-muted" />
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search skills"
              aria-label="Search skills"
              spellCheck={false}
              className="flex-1 min-w-0 bg-transparent text-text-base outline-none placeholder:text-text-muted/70"
            />
          </label>
        )}

        <div
          id={`${titleId}-panel`}
          role={tabbed ? "tabpanel" : undefined}
          aria-labelledby={tabbed ? `${titleId}-${scope}` : undefined}
          className="flex-1 min-h-0 overflow-y-auto custom-scrollbar px-4 py-3"
        >
          {runError !== null && (
            <div className="flex items-start gap-2 mb-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
              <AlertCircle size={14} className="mt-0.5 shrink-0" />
              <span className="break-words whitespace-pre-wrap">Could not run the skill: {runError}</span>
            </div>
          )}
          {error !== null ? (
            <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
              <AlertCircle size={14} className="mt-0.5 shrink-0" />
              <span className="break-words">Could not load {project === null ? "the skill library" : "the project's skills"}: {error}</span>
            </div>
          ) : skills === null ? (
            <p className="flex items-center gap-2 text-[12px] text-text-muted">
              <Loader2 size={12} className="animate-spin" />
              Loading skills
            </p>
          ) : skills.length === 0 ? (
            <p className="text-[12px] text-text-muted">
              {project === null
                ? "The skill library is empty."
                : scope === "project"
                  ? "This project has no skills. Add skills to it in the project's Settings, or run one from Library Skills."
                  : "The project already has every skill in the library."}
            </p>
          ) : shown.length === 0 ? (
            <p className="text-[12px] text-text-muted">No skills match your search.</p>
          ) : (
            <ul aria-label="Skills" className="space-y-1.5">
              {shown.map((skill) => (
                <li
                  key={skill.name}
                  className="flex items-start gap-3 rounded-md border border-border-strong/40 bg-bg-input px-3 py-2"
                >
                  <div className="flex-1 min-w-0">
                    <p className="text-[13px] font-medium text-text-base truncate" title={skill.name}>
                      {skill.name}
                    </p>
                    {skill.missing && (
                      <p className="mt-0.5 text-[12px] text-warning ui2:text-warning-text">Not in your library</p>
                    )}
                    {skill.description && (
                      <p className="mt-0.5 text-[12px] text-text-muted line-clamp-2" title={skill.description}>
                        {skill.description}
                      </p>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={() => run(skill)}
                    disabled={!canRun || skill.missing || preparing !== null}
                    title={
                      skill.missing
                        ? MISSING_SKILL_REASON
                        : !canRun
                          ? blockedReason
                          : tab === "project"
                            ? `Send ${skillInvocation(agent, skill.name, args)}`
                            : `Send the text of ${skill.name}`
                    }
                    aria-label={`Run ${skill.name}`}
                    className="flex items-center gap-1.5 shrink-0 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
                  >
                    {preparing === skill.name ? <Loader2 size={11} className="animate-spin" /> : <Play size={11} />}
                    Run
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="px-4 py-3 border-t border-border-strong/40 shrink-0">
          <label htmlFor={`${titleId}-context`} className="block mb-1.5 text-[12px] text-text-muted">
            Context (optional)
          </label>
          <textarea
            id={`${titleId}-context`}
            value={args}
            onChange={(e) => onArgsChange(e.target.value)}
            // The run being prepared has the text from when it was pressed.
            disabled={preparing !== null}
            rows={3}
            placeholder="Tell the skill what to work on"
            className="block w-full resize-none px-3 py-2 rounded-md bg-bg-input border border-border-strong/40 text-[12px] leading-5 text-text-base outline-none focus:border-brand placeholder:text-text-muted/70 disabled:opacity-60"
          />
        </div>

        {workType && (
          <div className="flex items-center px-3.5 py-2 border-t border-border-strong/40 text-[12px] text-text-muted shrink-0">
            <FooterSelect
              label="Work type"
              prefix="Work type"
              icon={<Briefcase size={13} className="shrink-0" />}
              value={workType.value}
              options={workType.types.map((t) => ({ value: t.id, label: t.name, help: t.summary }))}
              onChange={workType.onChange}
              // The run being prepared starts with the type chosen when it was pressed.
              disabled={preparing !== null}
              overPage
            />
          </div>
        )}

        <div className="px-5 py-2.5 border-t border-border-strong/40 text-[11px] text-text-muted shrink-0">
          {footerText(tab, canRun, blockedReason, providerLabel(agent))}
        </div>
      </div>
    </div>
  );
}

/** The note under the list: why Run is off, or what Run sends. */
function footerText(tab: SkillScope, canRun: boolean, blockedReason: string, agent: string): string {
  if (!canRun) return blockedReason;
  return tab === "project"
    ? `Run sends the skill and your context to ${agent}.`
    : `Run sends the skill's text and your context to ${agent}, so the project does not need the skill installed.`;
}
