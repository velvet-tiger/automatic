import { useState, useEffect, useCallback, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import { loadProjectSummaries, projectLabelFor, projectLabels, rowProjectKey } from "../lib/projectIdentity";
import { ProjectNameLabel } from "../components/ProjectNameLabel";
import type { ProjectSummary } from "./workspace/projects/types";
import { SELECTED_PROJECT_STORAGE_KEY } from "../lib/projectStorageMigration";
import { AlertCircle, ArrowRight, ChevronDown, ChevronRight, Code, FileText, FolderOpen, Layers, Lightbulb, RefreshCw, Server, Sparkles, X } from "lucide-react";
import {
  UI2_BOX,
  UI2_BUTTON,
  UI2_PAGE_TITLE,
  UI2_PLAIN_PILL,
  UI2_TEXT_ACTION,
  UI2_TOOLBAR,
  UI2_TOOL_PAGE_PADDED,
} from "../lib/ui2Classes";

interface RecRowProps {
  icon: React.ReactNode;
  title: string;
  badge?: React.ReactNode;
  body: string;
  linkLabel: React.ReactNode;
  onLinkClick: () => void;
  secondaryLinkLabel?: React.ReactNode;
  onSecondaryLinkClick?: () => void;
  onDismiss?: () => void;
}

function RecRow({ icon, title, badge, body, linkLabel, onLinkClick, secondaryLinkLabel, onSecondaryLinkClick, onDismiss }: RecRowProps) {
  const [expanded, setExpanded] = useState(false);
  return (
    <div className="group/row hover:bg-surface-hover transition-colors ui2:hover:bg-hovered">
      <div className="flex items-center gap-2 px-3 py-2">
        <button
          onClick={() => setExpanded((v) => !v)}
          className="flex items-center gap-2 flex-1 min-w-0 text-left"
        >
          {expanded
            ? <ChevronDown size={12} className="flex-shrink-0 text-text-muted" />
            : <ChevronRight size={12} className="flex-shrink-0 text-text-muted" />}
          <span className="flex-shrink-0">{icon}</span>
          <span className="text-[13px] font-medium text-text-base truncate">{title}</span>
          {badge && <span className="flex-shrink-0">{badge}</span>}
        </button>
        <button
          onClick={onLinkClick}
          className={`flex-shrink-0 text-[11px] text-brand hover:text-brand-hover transition-colors font-medium flex items-center gap-1 ${UI2_TEXT_ACTION}`}
        >
          {linkLabel}
        </button>
        {secondaryLinkLabel && onSecondaryLinkClick && (
          <button
            onClick={onSecondaryLinkClick}
            className="flex-shrink-0 text-[11px] text-text-muted hover:text-text-base transition-colors font-medium flex items-center gap-1"
          >
            {secondaryLinkLabel}
          </button>
        )}
        {onDismiss && (
          <button
            onClick={onDismiss}
            className="flex-shrink-0 p-0.5 text-text-muted hover:text-text-base transition-colors opacity-0 group-hover/row:opacity-100"
            title="Dismiss"
          >
            <X size={12} />
          </button>
        )}
      </div>
      {expanded && (
        <p className="px-9 pb-2.5 text-[12px] text-text-muted leading-relaxed">{body}</p>
      )}
    </div>
  );
}

interface Recommendation {
  id: number;
  project: string;
  /** The project's `local_key`, when it is registered and has one. */
  local_key?: string;
  kind: string;
  title: string;
  body: string;
  priority: "low" | "normal" | "high";
  status: "pending" | "dismissed" | "actioned";
  source: string;
  metadata: string;
  created_at: string;
  updated_at: string;
}

interface RecommendationsProps {
  /** Opens a project by local_key (or by name for an orphan row). */
  onNavigateToProject: (projectKey: string, tab?: string) => void;
  onNavigateToSkillStoreWithResult?: (result: { id: string; name: string; source: string; installs: number }) => void;
  onNavigateToDiscoverMcp?: (slug: string) => void;
  onNavigateToDiscoverTemplates?: (templateName: string) => void;
  onNavigateToDiscoverCollections?: (query: string) => void;
}

/** Sources whose individual records are replaced by a single rollup card. */
const AI_SUGGESTION_SOURCES = new Set(["automatic-ai-skills", "automatic-ai-mcp"]);

/** Display metadata for each recommendation kind. */
const KIND_META: Record<string, { label: string; plural: string; icon: React.ReactNode }> = {
  skill: { label: "Skill", plural: "Skills", icon: <Code size={13} className="text-text-muted" /> },
  mcp_server: { label: "MCP server", plural: "MCP servers", icon: <Server size={13} className="text-text-muted" /> },
  template: { label: "Template", plural: "Templates", icon: <FileText size={13} className="text-text-muted" /> },
  collection: { label: "Collection", plural: "Collections", icon: <Layers size={13} className="text-text-muted" /> },
};

function kindLabel(kind: string, count: number): string {
  const meta = KIND_META[kind];
  if (!meta) return `${count} recommendation${count !== 1 ? "s" : ""}`;
  return `${count} ${count !== 1 ? meta.plural : meta.label} recommendation${count !== 1 ? "s" : ""}`;
}

function kindIcon(kind: string): React.ReactNode {
  return KIND_META[kind]?.icon ?? <AlertCircle size={13} className="text-text-muted" />;
}


export default function Recommendations({
  onNavigateToProject,
}: RecommendationsProps) {
  const [recommendations, setRecommendations] = useState<Recommendation[]>([]);
  const [loading, setLoading] = useState(true);
  // Every registered project, only to label duplicated names with their folder.
  const [projectSummaries, setProjectSummaries] = useState<ProjectSummary[]>([]);
  const labels = useMemo(() => projectLabels(projectSummaries), [projectSummaries]);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [recs, summaries] = await Promise.all([
        invoke<Recommendation[]>("list_all_pending_recommendations"),
        loadProjectSummaries().catch((err: unknown) => {
          // Non-fatal: headings fall back to plain project names.
          console.error("Failed to load project summaries:", err);
          return null;
        }),
      ]);
      setRecommendations(recs);
      if (summaries) setProjectSummaries(summaries);
    } catch (e) {
      console.error("Failed to load recommendations:", e);
      setRecommendations([]);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { load(); }, [load]);

  // Re-load whenever Projects.tsx re-evaluates recommendations after a save.
  useEffect(() => {
    const handler = () => { load(); };
    window.addEventListener("recommendations-updated", handler);
    return () => window.removeEventListener("recommendations-updated", handler);
  }, [load]);

  const handleProjectClick = (projectKey: string, tab?: string) => {
    try {
      localStorage.setItem(SELECTED_PROJECT_STORAGE_KEY, projectKey);
    } catch (err: unknown) {
      console.warn("Could not remember the selected project:", err);
    }
    onNavigateToProject(projectKey, tab);
  };

  // Rows carry the display name in `project` and the local_key when the
  // project is registered. Group by key; show the name.
  const projectNames = new Map(recommendations.map((r) => [rowProjectKey(r), r.project] as const));

  // Separate normal recs from AI suggestion rollup sources, grouped by project then kind.
  const groupedNormal = recommendations
    .filter((r) => !AI_SUGGESTION_SOURCES.has(r.source))
    .reduce<Map<string, Map<string, Recommendation[]>>>((map, rec) => {
      const key = rowProjectKey(rec);
      const projectMap = map.get(key) ?? new Map<string, Recommendation[]>();
      const list = projectMap.get(rec.kind) ?? [];
      list.push(rec);
      projectMap.set(rec.kind, list);
      map.set(key, projectMap);
      return map;
    }, new Map());

  // Build rollup summaries: for each project, count AI-suggested skills and MCP servers.
  const aiRollupByProject = recommendations
    .filter((r) => AI_SUGGESTION_SOURCES.has(r.source))
    .reduce<Map<string, { skillCount: number; mcpCount: number }>>((map, rec) => {
      const key = rowProjectKey(rec);
      const entry = map.get(key) ?? { skillCount: 0, mcpCount: 0 };
      if (rec.source === "automatic-ai-skills") entry.skillCount++;
      if (rec.source === "automatic-ai-mcp") entry.mcpCount++;
      map.set(key, entry);
      return map;
    }, new Map());

  // Merge: all projects that have either normal recs or AI rollups.
  const allProjects = new Set([...groupedNormal.keys(), ...aiRollupByProject.keys()]);

  // Total visible count: one rollup card per kind per project + one per AI category per project
  const normalGroupCount = [...groupedNormal.values()].reduce((n, kindMap) => n + kindMap.size, 0);
  const totalCount = normalGroupCount
    + [...aiRollupByProject.values()].reduce((n, v) => n + (v.skillCount > 0 ? 1 : 0) + (v.mcpCount > 0 ? 1 : 0), 0);

  return (
    <div className="flex-1 h-full overflow-y-auto custom-scrollbar bg-bg-base">
      {/* Top bar */}
      <div className={`h-11 px-6 border-b border-border-strong/40 flex items-center justify-between bg-bg-base/50 flex-shrink-0 ${UI2_TOOLBAR} ${UI2_TOOL_PAGE_PADDED} ui2:h-auto ui2:pt-7`}>
        <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PAGE_TITLE}`}>
          Recommendations
        </span>
        <div className="flex items-center gap-2">
          {totalCount > 0 && (
            <span className={`text-[11px] font-semibold px-1.5 py-0.5 rounded-full bg-warning/15 text-warning border border-warning/20 leading-none ${UI2_PLAIN_PILL}`}>
              {totalCount}
            </span>
          )}
          <button
            onClick={load}
            disabled={loading}
            className={`flex items-center gap-1.5 px-3 py-1.5 text-[12px] font-medium text-text-muted hover:text-text-base border border-border-strong/50 rounded-md disabled:opacity-40 transition-colors ${UI2_BUTTON}`}
          >
            <RefreshCw size={11} className={loading ? "animate-spin" : ""} />
            Refresh
          </button>
        </div>
      </div>

      <div className={`p-6 ${UI2_TOOL_PAGE_PADDED} ui2:pt-5`}>
        {loading ? (
          <div className="flex items-center justify-center py-24 text-text-muted">
            <RefreshCw size={16} className="animate-spin mr-2" />
            <span className="text-[13px]">Loading recommendations…</span>
          </div>
        ) : allProjects.size === 0 ? (
          <div className="flex flex-col items-center justify-center py-24 text-center">
            <div className="w-16 h-16 rounded-2xl border border-dashed border-border-strong flex items-center justify-center mb-5 ui2:border-line">
              <Lightbulb size={24} className="text-text-muted" />
            </div>
            <h2 className="text-[16px] font-semibold text-text-base mb-2">No recommendations at this time</h2>
            <p className="text-[13px] text-text-muted leading-relaxed max-w-xs">
              Open a project to evaluate its configuration. Recommendations will appear here when improvements are found.
            </p>
          </div>
        ) : (
          <div className="space-y-6 max-w-2xl ui2:max-w-none">
            {[...allProjects].map((projectKey) => {
              const normalKindGroups = groupedNormal.get(projectKey) ?? new Map<string, Recommendation[]>();
              const aiRollup = aiRollupByProject.get(projectKey);
              const projectLabel = projectLabelFor(labels, projectKey, projectNames.get(projectKey));

              return (
                <section key={projectKey}>
                  {/* Project heading */}
                  <button
                    onClick={() => handleProjectClick(projectKey)}
                    className="flex items-center gap-2 mb-3 group"
                  >
                    <FolderOpen size={13} className="text-text-muted group-hover:text-brand transition-colors ui2:group-hover:text-text-base" />
                    <ProjectNameLabel
                      label={projectLabel}
                      className="text-[13px] font-semibold text-text-base group-hover:text-brand transition-colors ui2:group-hover:text-text-base"
                    />
                    <ArrowRight size={11} className="text-text-muted opacity-0 group-hover:opacity-100 group-hover:translate-x-0.5 transition-all" />
                  </button>

                  <div className={`bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden divide-y divide-border-strong/20 ${UI2_BOX} ui2:divide-line`}>
                    {/* AI skills rollup */}
                    {aiRollup && aiRollup.skillCount > 0 && (
                      <RecRow
                        icon={<Sparkles size={13} className="text-brand ui2:text-text-subtle" />}
                        title={`${aiRollup.skillCount} skill${aiRollup.skillCount !== 1 ? "s" : ""} recommended`}
                        badge={<span className={`text-[10px] font-medium px-1.5 py-0.5 rounded bg-brand/10 text-brand border border-brand/20 leading-none flex items-center gap-1 ${UI2_PLAIN_PILL}`}><Sparkles size={8} /> AI</span>}
                        body={`The AI has identified ${aiRollup.skillCount} skill${aiRollup.skillCount !== 1 ? "s" : ""} that may benefit this project. Open the project and go to the Skills tab to review and add them.`}
                        linkLabel={<><Code size={10} /> Open project → Skills tab</>}
                        onLinkClick={() => handleProjectClick(projectKey, "skills")}
                      />
                    )}

                    {/* AI MCP rollup */}
                    {aiRollup && aiRollup.mcpCount > 0 && (
                      <RecRow
                        icon={<Sparkles size={13} className="text-brand ui2:text-text-subtle" />}
                        title={`${aiRollup.mcpCount} MCP server${aiRollup.mcpCount !== 1 ? "s" : ""} recommended`}
                        badge={<span className={`text-[10px] font-medium px-1.5 py-0.5 rounded bg-brand/10 text-brand border border-brand/20 leading-none flex items-center gap-1 ${UI2_PLAIN_PILL}`}><Sparkles size={8} /> AI</span>}
                        body={`The AI has identified ${aiRollup.mcpCount} MCP server${aiRollup.mcpCount !== 1 ? "s" : ""} that may benefit this project. Open the project and go to the MCP Servers tab to review and add them.`}
                        linkLabel={<><Server size={10} /> Open project → MCP Servers tab</>}
                        onLinkClick={() => handleProjectClick(projectKey, "mcp_servers")}
                      />
                    )}

                    {/* Normal recommendations grouped by kind */}
                    {[...normalKindGroups.entries()].map(([kind, recs]) => {
                      const hasHighPriority = recs.some((r) => r.priority === "high");
                      return (
                        <RecRow
                          key={kind}
                          icon={kindIcon(kind)}
                          title={kindLabel(kind, recs.length)}
                          badge={hasHighPriority ? (
                            <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-warning/15 text-warning border border-warning/20 leading-none shrink-0 ui2:text-warning-text">Important</span>
                          ) : undefined}
                          body={recs.map((r) => r.title).join(", ")}
                          linkLabel={<>Open project <ArrowRight size={10} /></>}
                          onLinkClick={() => handleProjectClick(projectKey, "recommendations")}
                        />
                      );
                    })}
                  </div>
                </section>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
