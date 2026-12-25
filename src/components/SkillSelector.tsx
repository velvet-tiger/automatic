import { useEffect, useState } from "react";
import { Code, Plus, Trash2, X, ExternalLink, GitFork, ChevronRight } from "lucide-react";
import { SkillLibraryModal } from "./SkillLibraryModal";
import { MarkdownPreview } from "./MarkdownPreview";
import { TokenPill } from "./TokenPill";
import { InheritedBadge, LockedRemoveButton, type ItemProvider } from "./ProtectionBadge";
import { SkillLabel } from "./SkillLabel";
import { skillDisplayName } from "../lib/skillDisplayName";
import { UI2_PANEL_COUNT, UI2_PANEL_HEADING, UI2_PANEL_TEXT_ACTION } from "../lib/ui2Classes";

interface SkillSelectorProps {
  /** Currently selected skills */
  skills: string[];
  /** All available skills to pick from */
  availableSkills: string[];
  /** Called with the skills picked in the library modal. Must save them in one update. */
  onAddMany: (skills: string[]) => void | Promise<void>;
  /** Called when a skill is removed by index */
  onRemove: (index: number) => void;
  /** Optional label override (default: "Skills") */
  label?: string;
  /** Empty-state message (default: "No skills configured.") */
  emptyMessage?: string;
  /** Read the raw content of a global skill. When provided, clicking a skill toggles a preview panel. */
  onReadSkill?: (skill: string) => Promise<string>;
  /** Navigate to the skill library, pre-selecting the given skill. */
  onNavigateToSkill?: (skill: string) => void;
  /** Fork a global skill into this project's local skills. Called with skill name + its raw content. */
  onForkSkill?: (skill: string, content: string) => Promise<void>;
  /** Keep remove buttons visible instead of only showing them on hover. */
  showRemoveButtonAlways?: boolean;
  /** Label each row with the skill's frontmatter name, and its machine name beneath. Needs onReadSkill. */
  showDisplayNames?: boolean;
  /** Skill names that cannot be removed (e.g. provided by a plugin). */
  lockedSkills?: string[];
  /** The profile or integration that provides a skill, when one does. Renders a badge. */
  lockedLabel?: (skill: string) => ItemProvider | undefined;
}

/**
 * Shared skill selector used by both Projects and ProjectTemplates.
 * Renders:
 *   - A section header with an "Add from Library" trigger
 *   - The current list of skills as compact rows
 *   - A library modal (search, groups, skill details) when adding
 *   - (optional) Inline skill preview with "View in library" and "Fork" actions
 */
export function SkillSelector({
  skills,
  availableSkills,
  onAddMany,
  onRemove,
  label = "Skills",
  emptyMessage = "No skills configured.",
  onReadSkill,
  onNavigateToSkill,
  onForkSkill,
  showRemoveButtonAlways = false,
  showDisplayNames = false,
  lockedSkills = [],
  lockedLabel,
}: SkillSelectorProps) {
  const [libraryOpen, setLibraryOpen] = useState(false);

  // Expanded skill preview state
  const [expandedSkill, setExpandedSkill] = useState<string | null>(null);
  const [expandedContent, setExpandedContent] = useState<string>("");
  const [expandedLoading, setExpandedLoading] = useState(false);
  const [expandedError, setExpandedError] = useState<string | null>(null);
  const [forkingSkill, setForkingSkill] = useState<string | null>(null);
  const [skillContentCache, setSkillContentCache] = useState<Record<string, string>>({});

  // Sort current skills alphabetically for display, keeping original indices for onRemove.
  const sortedSkills = skills
    .map((skill, idx) => ({ skill, idx }))
    .sort((a, b) => a.skill.localeCompare(b.skill, undefined, { sensitivity: "base" }));


  useEffect(() => {
    if (!onReadSkill || skills.length === 0) return;
    const readSkill = onReadSkill;

    let cancelled = false;

    async function warmSkillContent(): Promise<void> {
      for (const skill of skills) {
        if (skillContentCache[skill] !== undefined) continue;
        try {
          const content = await readSkill(skill);
          if (!cancelled) {
            setSkillContentCache((prev) => (prev[skill] !== undefined ? prev : { ...prev, [skill]: content }));
          }
        } catch {
          if (!cancelled) {
            setSkillContentCache((prev) => (prev[skill] !== undefined ? prev : { ...prev, [skill]: "" }));
          }
        }
      }
    }

    void warmSkillContent();

    return () => {
      cancelled = true;
    };
  }, [onReadSkill, skillContentCache, skills]);

  async function handleToggleExpand(skill: string) {
    if (!onReadSkill) return;

    if (expandedSkill === skill) {
      // Collapse
      setExpandedSkill(null);
      setExpandedContent("");
      setExpandedError(null);
      return;
    }

    setExpandedSkill(skill);
    setExpandedContent("");
    setExpandedError(null);
    setExpandedLoading(true);
    try {
      const content = await onReadSkill(skill);
      setExpandedContent(content);
    } catch (err: any) {
      setExpandedError(String(err));
    } finally {
      setExpandedLoading(false);
    }
  }

  async function handleFork(skill: string) {
    if (!onForkSkill) return;
    setForkingSkill(skill);
    try {
      await onForkSkill(skill, expandedContent);
      // Keep the row open — the global skill stays in place.
      // The parent will show the new local copy in the Local Skills section.
    } catch (err: any) {
      // Surface in the expanded panel if the parent didn't handle it
      setExpandedError(String(err));
    } finally {
      setForkingSkill(null);
    }
  }

  // Strip YAML frontmatter for the markdown preview body
  function extractBody(raw: string): string {
    const match = raw.match(/^---\r?\n[\s\S]*?\r?\n---\r?\n?([\s\S]*)$/);
    return match ? match[1]!.trimStart() : raw;
  }

  return (
    <div>
      {/* Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <Code size={13} className="text-icon-skill ui2-panel:text-text-subtle" />
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PANEL_HEADING}`}>
            {label}
          </span>
          {skills.length > 0 && (
            <span className={`text-[10px] bg-bg-sidebar border border-border-strong/40 rounded-full px-1.5 py-0.5 text-text-muted leading-none ${UI2_PANEL_COUNT}`}>
              {skills.length}
            </span>
          )}
        </div>
        <button
          onClick={() => setLibraryOpen(true)}
          className={`flex items-center gap-1 text-[12px] text-brand hover:text-brand-hover transition-colors font-medium ${UI2_PANEL_TEXT_ACTION}`}
        >
          <Plus size={12} /> Add from Library
        </button>
      </div>

      {libraryOpen && (
        <SkillLibraryModal
          availableSkills={availableSkills}
          selectedSkills={skills}
          onAddMany={onAddMany}
          onReadSkill={onReadSkill}
          onClose={() => setLibraryOpen(false)}
        />
      )}

      {/* Empty state */}
      {skills.length === 0 && (
        <p className="text-[12px] text-text-muted italic pl-1">{emptyMessage}</p>
      )}

      {/* Current skills list */}
      <div className="space-y-2">
        {sortedSkills.map(({ skill, idx }) => {
          const isExpanded = expandedSkill === skill;
          const isClickable = !!onReadSkill;
          const inheritedFrom = lockedLabel?.(skill);
          const isLocked = lockedSkills.includes(skill) || skill === "automatic" || !!inheritedFrom;
          const nameLabel = showDisplayNames ? (
            <SkillLabel machineName={skill} displayName={skillDisplayName(skillContentCache[skill] ?? "", skill)} />
          ) : (
            <div className="text-[13px] font-medium text-text-base truncate">{skill}</div>
          );

          return (
            <div
              key={skill}
              className={`bg-bg-input border rounded-lg group transition-colors ui2-panel:bg-transparent ${
                isExpanded ? "border-brand/40" : "border-border-strong/40 ui2-panel:border-line"
              }`}
            >
              {/* Row */}
              <div className="flex items-center gap-3 px-3 py-2.5">
                <Code size={14} className="flex-shrink-0 text-text-muted" />

                {/* Name — clickable to expand when onReadSkill is provided */}
                {isClickable ? (
                  <button
                    className="flex-1 flex items-center gap-2 text-left min-w-0"
                    onClick={() => handleToggleExpand(skill)}
                  >
                    <div className="flex-1 min-w-0">
                      {nameLabel}
                    </div>
                    <ChevronRight
                      size={12}
                      className={`text-text-muted flex-shrink-0 transition-transform ${isExpanded ? "rotate-90" : ""}`}
                    />
                  </button>
                ) : (
                  <div className="flex-1 min-w-0">{nameLabel}</div>
                )}

                <TokenPill text={skillContentCache[skill] ?? ""} />
                {inheritedFrom && <InheritedBadge by={inheritedFrom} />}

                {!isLocked && (
                  <button
                    onClick={() => onRemove(idx)}
                    className={`p-1.5 text-text-muted hover:text-danger hover:bg-danger/10 rounded transition-colors flex-shrink-0 ${showRemoveButtonAlways ? "opacity-100" : "opacity-0 group-hover:opacity-100"}`}
                    title="Remove"
                  >
                    {showRemoveButtonAlways ? <Trash2 size={12} /> : <X size={12} />}
                  </button>
                )}
                {isLocked && <LockedRemoveButton by={inheritedFrom} />}
              </div>

              {/* Expanded preview panel */}
              {isExpanded && (
                <div className="border-t border-border-strong/40 ui2-panel:border-line">
                  {/* Action bar */}
                  <div className="flex items-center gap-3 px-3 py-2 border-b border-border-strong/30 bg-bg-sidebar/30 ui2-panel:border-line">
                    {onNavigateToSkill && (
                      <button
                        onClick={() => onNavigateToSkill(skill)}
                        className="flex items-center gap-1 text-[11px] text-text-muted hover:text-brand transition-colors"
                        title="View this skill in the Skills library"
                      >
                        <ExternalLink size={11} />
                        View in library
                      </button>
                    )}
                    {onForkSkill && !expandedLoading && !expandedError && expandedContent && (
                      <>
                        {onNavigateToSkill && (
                          <span className="text-border-strong text-[11px]">·</span>
                        )}
                        <button
                          onClick={() => handleFork(skill)}
                          disabled={forkingSkill === skill}
                          className="flex items-center gap-1 text-[11px] text-text-muted hover:text-brand transition-colors disabled:opacity-50"
                          title="Copy this skill into the project's local skills so you can customise it"
                        >
                          <GitFork size={11} />
                          {forkingSkill === skill ? "Forking…" : "Fork to local"}
                        </button>
                      </>
                    )}
                  </div>

                  {/* Content */}
                  <div className="px-4 py-3 max-h-80 overflow-y-auto custom-scrollbar">
                    {expandedLoading && (
                      <p className="text-[12px] text-text-muted italic">Loading…</p>
                    )}
                    {expandedError && (
                      <p className="text-[12px] text-danger ui2-panel:text-danger-text">{expandedError}</p>
                    )}
                    {!expandedLoading && !expandedError && expandedContent && (
                      <MarkdownPreview content={extractBody(expandedContent)} />
                    )}
                  </div>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
