import { useEffect, useId, useState } from "react";
import { AlertCircle, Loader2, Play, Search, Sparkles, X } from "lucide-react";
import { providerLabel, type AgentId } from "../../../lib/agentSessions";
import { loadSessionSkills, skillInvocation, type SessionSkill } from "./skills";

/**
 * The project's skills, each with a Run button. Run sends the skill to
 * the session as a message, with the text typed in the message box as its
 * input, then closes the list. `canRun` false keeps the list readable but
 * turns Run off, and `blockedReason` says why.
 */
export default function SkillsModal({
  project,
  projectName,
  agent,
  args,
  canRun,
  blockedReason,
  onRun,
  onClose,
}: {
  /** The project's local key or name. */
  project: string;
  projectName: string;
  agent: AgentId;
  /** The text in the message box, sent with the skill. */
  args: string;
  canRun: boolean;
  /** Shown when `canRun` is false. */
  blockedReason: string;
  /** Called with the skill's name. */
  onRun: (skill: string) => void;
  onClose: () => void;
}) {
  const titleId = useId();
  const [skills, setSkills] = useState<SessionSkill[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");

  useEffect(() => {
    let current = true;
    setSkills(null);
    setError(null);
    loadSessionSkills(project)
      .then((list) => {
        if (current) setSkills(list);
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

  const needle = query.trim().toLowerCase();
  const shown = (skills ?? []).filter(
    (s) => needle === "" || s.name.toLowerCase().includes(needle) || s.description?.toLowerCase().includes(needle),
  );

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
            Skills in {projectName}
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

        <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar px-4 py-3">
          {error !== null ? (
            <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
              <AlertCircle size={14} className="mt-0.5 shrink-0" />
              <span className="break-words">Could not load the project's skills: {error}</span>
            </div>
          ) : skills === null ? (
            <p className="flex items-center gap-2 text-[12px] text-text-muted">
              <Loader2 size={12} className="animate-spin" />
              Loading skills
            </p>
          ) : skills.length === 0 ? (
            <p className="text-[12px] text-text-muted">
              This project has no skills. Add skills to it in the project's Settings.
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
                    {skill.description && (
                      <p className="mt-0.5 text-[12px] text-text-muted line-clamp-2" title={skill.description}>
                        {skill.description}
                      </p>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={() => onRun(skill.name)}
                    disabled={!canRun}
                    title={canRun ? `Send ${skillInvocation(agent, skill.name, args)}` : blockedReason}
                    aria-label={`Run ${skill.name}`}
                    className="flex items-center gap-1.5 shrink-0 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
                  >
                    <Play size={11} />
                    Run
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="px-5 py-2.5 border-t border-border-strong/40 text-[11px] text-text-muted shrink-0">
          {!canRun
            ? blockedReason
            : args.trim() === ""
              ? `Run sends the skill to ${providerLabel(agent)}. Type in the message box first to give it input.`
              : `Run sends the skill to ${providerLabel(agent)} with the text in the message box as its input.`}
        </div>
      </div>
    </div>
  );
}
