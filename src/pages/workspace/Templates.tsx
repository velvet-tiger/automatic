import { useState, useEffect, useMemo } from "react";
import { ICONS } from "../../lib/icons";
import { useRecentlyAdded } from "../../lib/useRecentlyAdded";
import { AuthorSection, type AuthorDescriptor } from "../../components/AuthorPanel";
import { SkillSelector } from "../../components/SkillSelector";
import { AgentSelector, AgentInfo } from "../../components/AgentSelector";
import { McpSelector } from "../../components/McpSelector";
import { SubAgentSelector } from "../../components/SubAgentSelector";
import { CommandSelector } from "../../components/CommandSelector";
import { HookSelector } from "../../components/HookSelector";
import { AssetTable } from "../../components/AssetTable";
import { AssetDrawer } from "../../components/AssetDrawer";
import { useBulkSelection } from "../../lib/useBulkSelection";
import { invoke } from "@tauri-apps/api/core";
import { listSharedMcpServers } from "../../lib/mcpServerScopes";
import {
  loadProjectSummaries,
  projectKeyOf,
  projectLabelFor,
  projectLabels,
  projectLabelText,
  type ProjectLabel,
} from "../../lib/projectIdentity";
import { ProjectNameLabel } from "../../components/ProjectNameLabel";
import type { ProjectSummary } from "./projects/types";
import { ask } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  Plus,
  X,
  Check,
  Trash2,
  LayoutTemplate,
  Copy,
  ScrollText,
  Edit2,
  Files,
  FolderPlus,
  Search,
  Folder,
  Compass,
} from "lucide-react";
import {
  UI2_BOX,
  UI2_BUTTON,
  UI2_DRAWER_HEADER,
  UI2_DRAWER_TITLE,
  UI2_EMPTY_ICON,
  UI2_FIELD,
  UI2_HEADING,
  UI2_NEW_MARK,
  UI2_PAGE_TITLE,
  UI2_PLAIN_PILL,
  UI2_PRIMARY_BUTTON,
  UI2_QUIET,
  UI2_QUIET_BUTTON,
  UI2_ROW,
  UI2_ROW_BUTTON,
  UI2_ROW_ICON,
  UI2_ROW_OFF,
  UI2_ROW_ON,
  UI2_SEARCH,
  UI2_TEXT_ACTION,
  UI2_TOOLBAR,
  UI2_TOOLBAR_ROW,
} from "../../lib/ui2Classes";
import { useUi2 } from "../../lib/ui2";

interface TemplateProjectFile {
  filename: string;
  content: string;
}

interface ProjectTemplate {
  name: string;
  description: string;
  skills: string[];
  mcp_servers: string[];
  providers: string[];
  agents: string[];
  /** Workspace sub-agent IDs to include when this template is applied to a project. */
  user_agents: string[];
  /** Workspace command names to include when this template is applied to a project. */
  user_commands: string[];
  /** Hook machine names to include when this template is applied to a project. */
  hooks: string[];
  project_files: TemplateProjectFile[];
  /** Single unified project instruction content (written to CLAUDE.md / AGENTS.md etc.) */
  unified_instruction?: string;
  /** Rule IDs attached to the unified instruction */
  unified_rules?: string[];
  /** Author/provider metadata — present on Discover-imported templates. */
  _author?: AuthorDescriptor;
}


interface UserCommandEntry {
  id: string;
  description: string;
}

interface Project {
  name: string;
  /** Set by the backend; the key the page addresses the project by. */
  local_key?: string;
  description: string;
  directory: string;
  skills: string[];
  mcp_servers: string[];
  providers: string[];
  agents: string[];
  user_agents?: string[];
  user_commands?: string[];
  hooks?: string[];
  /** Archived on this machine. The apply picker leaves it out. */
  local_archived?: boolean;
}

interface HookEntry {
  id: string;
  name: string;
  agent: string;
  event: string;
  plugin_id?: string | null;
}


function emptyTemplate(name: string): ProjectTemplate {
  return { name, description: "", skills: [], mcp_servers: [], providers: [], agents: [], user_agents: [], user_commands: [], hooks: [], project_files: [], unified_instruction: "", unified_rules: ["automatic-service"] };
}

// Derive a colour for the sidebar icon box based on what's in the template
function templateAccent(t: ProjectTemplate): { bg: string; icon: string } {
  if (t.skills.length >= t.mcp_servers.length && t.skills.length > 0)
    return { bg: "bg-icon-skill/15", icon: "text-icon-skill" };
  if (t.mcp_servers.length > 0)
    return { bg: "bg-icon-mcp/15", icon: "text-icon-mcp" };
  return { bg: "bg-icon-agent/15", icon: "text-icon-agent" };
}


export default function Templates({
  initialTemplate,
  onCreateProjectFromTemplate,
  onNavigateToProject,
  onBrowseDiscover,
}: {
  initialTemplate?: string | null;
  onCreateProjectFromTemplate?: (templateName: string) => void;
  /** Opens a project by local_key. */
  onNavigateToProject?: (projectKey: string) => void;
  /** Opens Discover Templates. Shown in the empty state so new users find ready-made templates. */
  onBrowseDiscover?: () => void;
}) {
  const ui2 = useUi2();
  const [templates, setTemplates] = useState<string[]>([]);
  const [recentRefresh, setRecentRefresh] = useState(0);
  const recentIds = useRecentlyAdded("project_templates", recentRefresh);
  // Map of template name → loaded data (for sidebar summaries)
  const [templateData, setTemplateData] = useState<Record<string, ProjectTemplate>>({});

  const [selectedName, setSelectedName] = useState<string | null>(initialTemplate ?? null);
  const [template, setTemplate] = useState<ProjectTemplate | null>(null);
  const [dirty, setDirty] = useState(false);
  const [isCreating, setIsCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [isRenaming, setIsRenaming] = useState(false);
  const [renameName, setRenameName] = useState("");
  const [saveStatus, setSaveStatus] = useState<string | null>(null);

  // Available items to pick from
  const [availableAgents, setAvailableAgents] = useState<AgentInfo[]>([]);
  const [availableUserAgents, setAvailableUserAgents] = useState<{ id: string; name: string }[]>([]);
  const [availableUserCommands, setAvailableUserCommands] = useState<UserCommandEntry[]>([]);
  const [availableHooks, setAvailableHooks] = useState<HookEntry[]>([]);
  const [availableSkills, setAvailableSkills] = useState<string[]>([]);
  const [availableMcpServers, setAvailableMcpServers] = useState<string[]>([]);
  const [availableFileTemplates, setAvailableFileTemplates] = useState<string[]>([]);
  const [availableRules, setAvailableRules] = useState<{ id: string; name: string }[]>([]);

  // Unified instruction editing state
  const [unifiedEditing, setUnifiedEditing] = useState(false);
  const [showUnifiedTemplatePicker, setShowUnifiedTemplatePicker] = useState(false);

  // All projects (for "Applied to" + "Apply to project")
  const [allProjects, setAllProjects] = useState<Project[]>([]);
  const [projectSummaries, setProjectSummaries] = useState<ProjectSummary[]>([]);
  const labels = useMemo(() => projectLabels(projectSummaries), [projectSummaries]);
  const [showApplyPicker, setShowApplyPicker] = useState(false);
  const [applyStatus, setApplyStatus] = useState<string | null>(null);
  const [applyTargetProject, setApplyTargetProject] = useState<string | null>(null);

  // Inline delete confirmation — holds the name awaiting confirmation
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);

  const [search, setSearch] = useState("");
  const [bulkDeleting, setBulkDeleting] = useState(false);
  const [bulkProgress, setBulkProgress] = useState<{ done: number; total: number } | null>(null);

  useEffect(() => {
    loadTemplates();
    loadAvailableAgents();
    loadAvailableUserAgents();
    loadAvailableUserCommands();
    loadAvailableHooks();
    loadAvailableSkills();
    loadAvailableMcpServers();
    loadAvailableFileTemplates();
    loadAvailableRules();
    loadAllProjects();
  }, []);

  useEffect(() => {
    if (templates.length === 0) return;
    // Honour a deep-link / previously-selected name if it is still valid, but
    // never auto-select the first template — that would open the drawer over
    // the list on page entry.
    if (
      selectedName
      && templates.includes(selectedName)
      && (!template || template.name !== selectedName)
      && !isCreating
    ) {
      selectTemplate(selectedName);
    }
  }, [templates]);

  const loadTemplates = async () => {
    try {
      const names: string[] = await invoke("get_templates");
      names.sort((a, b) => a.localeCompare(b));
      setTemplates(names);
      setError(null);
      // Load all template data for sidebar summaries
      const entries = await Promise.all(
        names.map(async (name) => {
          try {
            const raw: string = await invoke("read_template", { name });
            return [name, JSON.parse(raw) as ProjectTemplate] as const;
          } catch {
            return [name, emptyTemplate(name)] as const;
          }
        })
      );
      setTemplateData(Object.fromEntries(entries));
    } catch (err: any) {
      setError(`Failed to load project templates: ${err}`);
    }
  };

  const loadAvailableAgents = async () => {
    try {
      const result: AgentInfo[] = await invoke("list_agents");
      result.sort((a, b) => a.label.localeCompare(b.label));
      setAvailableAgents(result);
    } catch { /* ignore */ }
  };

  const loadAvailableUserAgents = async () => {
    try {
      const result: { id: string; name: string }[] = await invoke("get_subagents");
      result.sort((a, b) => a.name.localeCompare(b.name));
      setAvailableUserAgents(result);
    } catch { /* ignore */ }
  };

  const loadAvailableUserCommands = async () => {
    try {
      const result: UserCommandEntry[] = await invoke("get_user_commands");
      result.sort((a, b) => a.id.localeCompare(b.id));
      setAvailableUserCommands(result);
    } catch { /* ignore */ }
  };

  const loadAvailableHooks = async () => {
    try {
      const result: HookEntry[] = await invoke("get_hooks");
      result.sort((a, b) => a.id.localeCompare(b.id));
      setAvailableHooks(result);
    } catch { /* ignore */ }
  };

  const loadAvailableSkills = async () => {
    try {
      const result: { name: string }[] = await invoke("get_skills");
      setAvailableSkills(result.map((e) => e.name).sort());
    } catch { /* ignore */ }
  };

  const loadAvailableMcpServers = async () => {
    try {
      setAvailableMcpServers(await listSharedMcpServers());
    } catch { /* ignore */ }
  };

  const loadAvailableFileTemplates = async () => {
    try {
      const result: string[] = await invoke("get_instructions");
      setAvailableFileTemplates(result.sort());
    } catch { /* ignore */ }
  };

  const loadAvailableRules = async () => {
    try {
      const result: { id: string; name: string }[] = await invoke("get_rules");
      setAvailableRules(result.sort((a, b) => a.name.localeCompare(b.name)));
    } catch { /* ignore */ }
  };

  const loadAllProjects = async () => {
    try {
      const summaries = await loadProjectSummaries();
      setProjectSummaries(summaries);
      const loaded = await Promise.all(
        summaries.map(async (summary) => {
          const key = projectKeyOf(summary);
          try {
            const raw: string = await invoke("read_project", { name: key });
            // Carry the key even when the stored project has none yet.
            return { ...(JSON.parse(raw) as Project), local_key: key };
          } catch {
            return null;
          }
        })
      );
      setAllProjects(loaded.filter(Boolean) as Project[]);
    } catch { /* ignore */ }
  };

  const selectTemplate = async (name: string) => {
    try {
      const raw: string = await invoke("read_template", { name });
      const parsed: ProjectTemplate = JSON.parse(raw);
      setSelectedName(name);
      setTemplate({
        name: parsed.name || name,
        description: parsed.description || "",
        skills: parsed.skills || [],
        mcp_servers: parsed.mcp_servers || [],
        providers: parsed.providers || [],
        agents: parsed.agents || [],
        user_agents: parsed.user_agents || [],
        user_commands: parsed.user_commands || [],
        hooks: parsed.hooks || [],
        project_files: parsed.project_files || [],
        unified_instruction: parsed.unified_instruction || "",
        unified_rules: parsed.unified_rules === undefined ? ["automatic-service"] : parsed.unified_rules,
        _author: parsed._author,
      });
      setUnifiedEditing(false);
      setDirty(false);
      setIsCreating(false);
      setError(null);
      setShowApplyPicker(false);
      setApplyStatus(null);
      setConfirmDelete(null);
    } catch (err: any) {
      setError(`Failed to read project template: ${err}`);
    }
  };

  const updateField = <K extends keyof ProjectTemplate>(key: K, value: ProjectTemplate[K]) => {
    if (!template) return;
    // Editing the template transfers authorship to the local user — clear any imported author.
    setTemplate({ ...template, [key]: value, _author: undefined });
    setDirty(true);
  };

  const handleSave = async () => {
    if (!template) return;
    const name = isCreating ? newName.trim() : selectedName;
    if (!name) return;
    try {
      setSaveStatus("saving");
      const toSave: ProjectTemplate = { ...template, name };
      await invoke("save_template", { name, data: JSON.stringify(toSave, null, 2) });
      setSelectedName(name);
      if (isCreating) {
        setIsCreating(false);
        await loadTemplates();
        setRecentRefresh(prev => prev + 1);
      } else {
        // Refresh sidebar data
        setTemplateData((prev) => ({ ...prev, [name]: toSave }));
      }
      setDirty(false);
      setError(null);
      setSaveStatus("Saved");
      setTimeout(() => setSaveStatus(null), 3000);
    } catch (err: any) {
      setSaveStatus(null);
      setError(`Failed to save project template: ${err}`);
    }
  };

  const performDelete = async (name: string) => {
    try {
      await invoke("delete_template", { name });
      selection.deselect([name]);
      if (selectedName === name) {
        setSelectedName(null);
        setTemplate(null);
        setDirty(false);
      }
      await loadTemplates();
      setError(null);
    } catch (err: any) {
      setError(`Failed to delete project template: ${err}`);
    }
  };

  const handleDelete = async (name: string, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    // First click arms the confirmation; second click executes — used by the
    // inline delete control inside the composer body.
    if (confirmDelete !== name) {
      setConfirmDelete(name);
      return;
    }
    setConfirmDelete(null);
    await performDelete(name);
  };

  const handleRowDelete = async (name: string, e: React.MouseEvent) => {
    e.stopPropagation();
    const confirmed = await ask(`Delete template "${name}"?`, { title: "Delete Template", kind: "warning" });
    if (!confirmed) return;
    await performDelete(name);
  };

  const handleBulkDelete = async () => {
    const targets = templates.filter(name => selection.selectedIds.has(name));
    if (targets.length === 0) return;

    const preview = targets.slice(0, 10).map(t => `• ${t}`).join("\n");
    const overflow = targets.length > 10 ? `\n…and ${targets.length - 10} more.` : "";
    const message = `Delete ${targets.length} template${targets.length === 1 ? "" : "s"}?\n\n${preview}${overflow}\n\nThis cannot be undone.`;
    const confirmed = await ask(message, { title: "Delete Templates", kind: "warning" });
    if (!confirmed) return;

    setBulkDeleting(true);
    setBulkProgress({ done: 0, total: targets.length });
    const failed: { name: string; error: string }[] = [];
    for (let i = 0; i < targets.length; i++) {
      const name = targets[i]!;
      try {
        await invoke("delete_template", { name });
      } catch (err: any) {
        failed.push({ name, error: String(err) });
      }
      setBulkProgress({ done: i + 1, total: targets.length });
    }

    if (selectedName && targets.includes(selectedName)) {
      setSelectedName(null);
      setTemplate(null);
      setDirty(false);
    }

    await loadTemplates();
    selection.clearSelection();
    setBulkDeleting(false);
    setBulkProgress(null);
    if (failed.length > 0) {
      const detail = failed.slice(0, 5).map(f => `${f.name}: ${f.error}`).join("\n");
      const more = failed.length > 5 ? `\n…and ${failed.length - 5} more.` : "";
      setError(`Failed to delete ${failed.length} template${failed.length === 1 ? "" : "s"}:\n${detail}${more}`);
    } else {
      setError(null);
    }
  };

  const handleDuplicate = async () => {
    if (!template || !selectedName) return;
    let base = `${selectedName} Copy`;
    let candidate = base;
    let i = 2;
    while (templates.includes(candidate)) candidate = `${base} ${i++}`;
    try {
      const copy: ProjectTemplate = { ...template, name: candidate };
      await invoke("save_template", { name: candidate, data: JSON.stringify(copy, null, 2) });
      await loadTemplates();
      await selectTemplate(candidate);
      setError(null);
    } catch (err: any) {
      setError(`Failed to duplicate template: ${err}`);
    }
  };

  // Apply template to a project (merge, non-destructive).
  // `apply_templates_to_project` owns all merging, deduplication, rule
  // attachment, project-file writing and syncing, so this shares one
  // implementation with the project editor's Apply Template action. It reads the
  // template from disk, so unsaved edits are not applied.
  const applyToProject = async (projectKey: string) => {
    if (!template || !selectedName) return;
    const projectName = projectLabelText(
      projectLabelFor(
        labels,
        projectKey,
        allProjects.find((p) => templateProjectKey(p) === projectKey)?.name,
      ),
    );
    try {
      const raw: string = await invoke("apply_templates_to_project", {
        projectName: projectKey,
        templateNames: [selectedName],
      });
      const result: { pending_unified: { content: string; rules: string[] }[] } = JSON.parse(raw);

      // The unified instruction is the one asset the backend hands back instead
      // of writing, so the caller decides where it lands. Rules-only templates
      // yield no content, which keeps existing per-agent instruction files from
      // being overwritten with nothing.
      const mergedContent = result.pending_unified
        .map((e) => e.content)
        .filter((c) => c.trim())
        .join("\n\n---\n\n");
      let instructionError: string | null = null;
      if (mergedContent) {
        try {
          await invoke("save_project_file", {
            name: projectKey,
            filename: "_unified",
            content: mergedContent,
          });
        } catch (err: unknown) {
          // Typically no directory or no agents configured yet. Everything else
          // about the apply already succeeded, so report it without discarding.
          instructionError = String(err);
        }
      }

      await loadAllProjects();
      setShowApplyPicker(false);
      setError(
        instructionError
          ? `Applied to "${projectName}", but its instruction could not be written: ${instructionError}`
          : null
      );
      setApplyStatus(`Applied to "${projectName}"`);
      setTimeout(() => setApplyStatus(null), 3000);
    } catch (err: any) {
      setError(`Failed to apply template: ${err}`);
    }
  };

  const startCreate = () => {
    setSelectedName(null);
    setTemplate(emptyTemplate(""));
    setDirty(true);
    setIsCreating(true);
    setNewName("");
    setUnifiedEditing(false);
    setShowUnifiedTemplatePicker(false);
  };

  const startRename = () => {
    if (!selectedName || isCreating) return;
    setRenameName(selectedName);
    setIsRenaming(true);
  };

  const handleRename = async () => {
    const trimmed = renameName.trim();
    if (!selectedName || !trimmed || trimmed === selectedName) {
      setIsRenaming(false);
      return;
    }
    try {
      await invoke("rename_template", { oldName: selectedName, newName: trimmed });
      setSelectedName(trimmed);
      setIsRenaming(false);
      setError(null);
      await loadTemplates();
      await selectTemplate(trimmed);
    } catch (err: any) {
      setError(`Failed to rename project template: ${err}`);
      setIsRenaming(false);
    }
  };

  type ListField = "skills" | "mcp_servers" | "providers" | "agents" | "user_agents" | "user_commands" | "hooks";

  const addItem = (key: ListField, item: string) => {
    if (!template || !item.trim()) return;
    if (template[key].includes(item.trim())) return;
    updateField(key, [...template[key], item.trim()]);
  };

  const addSkills = (names: string[]) => {
    if (!template) return;
    const existing = new Set(template.skills);
    const fresh = [...new Set(names.map((n) => n.trim()).filter((n) => n && !existing.has(n)))];
    if (fresh.length === 0) return;
    updateField("skills", [...template.skills, ...fresh]);
  };

  const removeItem = (key: ListField, idx: number) => {
    if (!template) return;
    updateField(key, template[key].filter((_, i) => i !== idx));
  };

  // Projects that have had this template applied (superset match)
  const appliedProjects = template
    ? allProjects.filter((p) => {
        const hasAllAgents = template.agents.every((a) => p.agents.includes(a));
        const hasAllSkills = template.skills.every((s) => p.skills.includes(s));
        const hasAllMcp = template.mcp_servers.every((m) => p.mcp_servers.includes(m));
        const hasContent =
          template.agents.length > 0 || template.skills.length > 0 || template.mcp_servers.length > 0;
        return hasContent && hasAllAgents && hasAllSkills && hasAllMcp;
      })
    : [];

  const searchLower = search.trim().toLowerCase();
  const filteredTemplates = templates.filter(name => !searchLower || name.toLowerCase().includes(searchLower));
  const selection = useBulkSelection(filteredTemplates, name => name, () => true);
  const drawerOpen = !!template;

  const closeDrawer = () => {
    setSelectedName(null);
    setTemplate(null);
    setDirty(false);
    setIsCreating(false);
    setUnifiedEditing(false);
    setShowUnifiedTemplatePicker(false);
    setIsRenaming(false);
  };

  const renderTableRow = (name: string) => {
    const td = templateData[name];
    const isRowSelected = selection.isSelected(name);
    const isFocused = selectedName === name && !isCreating;
    const accent = td ? templateAccent(td) : { bg: "bg-brand/15", icon: "text-brand" };
    const skillCount = td?.skills.length ?? 0;
    const mcpCount = td?.mcp_servers.length ?? 0;
    const fileCount = td?.project_files?.length ?? 0;
    const parts: string[] = [];
    if (skillCount > 0) parts.push(`${skillCount} skill${skillCount !== 1 ? "s" : ""}`);
    if (mcpCount > 0) parts.push(`${mcpCount} server${mcpCount !== 1 ? "s" : ""}`);
    if (fileCount > 0) parts.push(`${fileCount} file${fileCount !== 1 ? "s" : ""}`);

    return (
      <tr
        key={name}
        onClick={() => { if (!isCreating) selectTemplate(name); }}
        className={`group cursor-pointer border-b border-border-strong/20 last:border-b-0 transition-colors ${UI2_ROW} ${
          isFocused ? `bg-bg-sidebar/60 ${UI2_ROW_ON}` : `hover:bg-bg-input/70 ${UI2_ROW_OFF}`
        }`}
      >
        <td className="px-3 py-2 w-9" onClick={(e) => e.stopPropagation()}>
          <input
            type="checkbox"
            checked={isRowSelected}
            onChange={() => selection.toggleSelected(name)}
            aria-label={`Select ${name}`}
            className="cursor-pointer accent-brand"
          />
        </td>
        <td className="px-3 py-2 w-11">
          <div className={`w-8 h-8 rounded-md ${accent.bg} flex items-center justify-center flex-shrink-0 ${UI2_ROW_ICON}`}>
            <LayoutTemplate size={15} className={accent.icon} />
          </div>
        </td>
        <td className="px-3 py-2 min-w-0">
          <div className="flex items-center gap-2 min-w-0">
            <span className="text-[13px] font-medium text-text-base truncate">{name}</span>
            {recentIds.has(name) && (
              <span className={`shrink-0 px-1.5 py-0.5 rounded bg-brand/15 text-brand text-[9px] font-semibold uppercase tracking-wider ${UI2_NEW_MARK}`}>New</span>
            )}
          </div>
        </td>
        <td className={`px-3 py-2 text-[11px] text-text-muted ${UI2_QUIET}`}>
          {parts.join(" · ")}
        </td>
        <td className="px-3 py-2 w-16 text-right" onClick={(e) => e.stopPropagation()}>
          <button
            onClick={(e) => handleRowDelete(name, e)}
            className="opacity-0 group-hover:opacity-100 p-1 text-text-muted hover:text-danger rounded transition-all"
            title="Delete template"
          >
            <X size={13} />
          </button>
        </td>
      </tr>
    );
  };

  // ── Render ──────────────────────────────────────────────────────────────────

  return (
    <div className="flex h-full w-full flex-col bg-bg-base">

      {/* ── Top Toolbar ──────────────────────────────────────────────────── */}
      <div className={`shrink-0 border-b border-border-strong/40 bg-bg-input/40 ${UI2_TOOLBAR}`}>
        <div className={`flex items-center justify-between px-4 pt-3 pb-2 gap-3 ${UI2_TOOLBAR_ROW}`}>
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PAGE_TITLE}`}>
            Templates
          </span>

          <div className="flex items-center gap-2 shrink-0">
            <div className="relative">
              <Search size={12} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" />
              <input
                type="text"
                placeholder="Search templates…"
                value={search}
                onChange={e => setSearch(e.target.value)}
                className={`w-56 h-7 pl-7 pr-7 rounded-md bg-bg-input border border-border-strong/50 hover:border-border-strong focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 text-[12px] text-text-base placeholder-text-muted/60 transition-colors ${UI2_SEARCH}`}
              />
              {search && (
                <button
                  onClick={() => setSearch("")}
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-text-base transition-colors"
                >
                  <X size={11} />
                </button>
              )}
            </div>

            <button
              onClick={startCreate}
              className={`flex items-center gap-1.5 h-7 px-2.5 rounded-md bg-brand hover:bg-brand-hover text-white text-[12px] font-medium transition-colors ${UI2_PRIMARY_BUTTON}`}
              title="New Template"
            >
              <Plus size={12} /> New Template
            </button>
          </div>
        </div>

        {/* Selection action bar — appears whenever anything is selected */}
        {selection.totalSelected > 0 && (
          <div className="flex items-center justify-between px-4 py-2 border-t border-border-strong/30 bg-brand/5">
            <span className="text-[12px] text-text-base">
              {selection.totalSelected} template{selection.totalSelected === 1 ? "" : "s"} selected
              {bulkProgress && (
                <span className="ml-2 text-text-muted">
                  · Deleting {bulkProgress.done}/{bulkProgress.total}…
                </span>
              )}
            </span>
            <div className="flex items-center gap-2">
              <button
                onClick={selection.clearSelection}
                disabled={bulkDeleting}
                className="h-7 px-2.5 rounded-md text-[12px] text-text-muted hover:text-text-base hover:bg-bg-sidebar transition-colors disabled:opacity-50"
              >
                Clear selection
              </button>
              <button
                onClick={handleBulkDelete}
                disabled={bulkDeleting}
                className="flex items-center gap-1.5 h-7 px-2.5 rounded-md bg-danger/90 hover:bg-danger text-white text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-wait"
              >
                <X size={12} /> Delete selected
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Error banner */}
      {error && (
        <div className="bg-red-500/10 text-red-400 p-3 text-[13px] border-b border-red-500/20 flex items-center justify-between shrink-0 ui2:text-danger-text">
          {error}
          <button onClick={() => setError(null)}><X size={14} /></button>
        </div>
      )}

      {/* ── Table ────────────────────────────────────────────────────────── */}
      <AssetTable
        items={filteredTemplates}
        getId={name => name}
        isEmpty={templates.length === 0}
        emptyState={
          <>
            <div className={`w-14 h-14 mx-auto mb-5 rounded-2xl bg-icon-agent/12 border border-icon-agent/20 flex items-center justify-center ${UI2_EMPTY_ICON}`}>
              <LayoutTemplate size={22} className={ICONS.projectTemplate.iconColor} strokeWidth={1.5} />
            </div>
            <h2 className="text-[15px] font-medium text-text-base mb-2">No templates yet</h2>
            <p className="text-[13px] text-text-muted leading-relaxed max-w-xs mb-6">
              Project Templates capture agents, skills, MCP servers, and project files
              that can be applied to new or existing projects. Create your own or browse
              ready-made templates in Discover.
            </p>
            <div className="flex items-center gap-3">
              <button
                onClick={startCreate}
                className="flex items-center gap-2 px-4 py-2 bg-brand hover:bg-brand-hover text-white rounded-lg text-[13px] font-medium transition-colors"
              >
                <Plus size={14} /> New Template
              </button>
              {onBrowseDiscover && (
                <button
                  onClick={onBrowseDiscover}
                  className="flex items-center gap-2 px-4 py-2 bg-bg-sidebar hover:bg-surface-hover border border-border-strong text-text-base rounded-lg text-[13px] font-medium transition-colors"
                >
                  <Compass size={14} /> Browse templates
                </button>
              )}
            </div>
          </>
        }
        noMatchState={
          <p className="text-[13px] text-text-muted">
            {searchLower ? `No templates match "${search}".` : "No templates yet."}
          </p>
        }
        columns={[
          { key: "icon", header: "", className: "w-11" },
          { key: "name", header: "Name" },
          { key: "summary", header: "" },
          { key: "actions", header: "", className: "w-16" },
        ]}
        renderRow={renderTableRow}
        selection={{
          allSelected: selection.allSelected,
          someSelected: selection.someSelected,
          disabled: selection.deletableItems.length === 0,
          onToggleAll: selection.toggleSelectAllVisible,
          ariaLabel: "Select all visible templates",
        }}
        recentIds={recentIds}
      />

      {/* ── Drawer ───────────────────────────────────────────────────────── */}
      <AssetDrawer open={drawerOpen} onClose={closeDrawer} isEditing={dirty}>
        {template && (
          <div className="flex-1 flex flex-col h-full">
            {/* Header */}
            <div className={`h-11 pl-6 pr-10 border-b border-border-strong/40 flex justify-between items-center ${UI2_DRAWER_HEADER}`}>
              <div className="flex items-center gap-3">
                {isCreating ? (
                  <input
                    type="text"
                    placeholder="template-name"
                    value={newName}
                    onChange={(e) => setNewName(e.target.value)}
                    autoFocus
                    className={`bg-transparent border-none outline-none text-[14px] font-medium text-text-base placeholder-text-muted/50 w-64 ${UI2_DRAWER_TITLE}`}
                  />
                ) : isRenaming ? (
                  <input
                    type="text"
                    value={renameName}
                    onChange={(e) => setRenameName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleRename();
                      if (e.key === "Escape") setIsRenaming(false);
                    }}
                    onBlur={handleRename}
                    autoFocus
                    className={`bg-transparent border-none outline-none text-[14px] font-medium text-text-base placeholder-text-muted/50 w-64 ${UI2_DRAWER_TITLE}`}
                  />
                ) : (
                  <h3
                    className={`text-[14px] font-medium text-text-base cursor-text ${UI2_DRAWER_TITLE}`}
                    onDoubleClick={startRename}
                    title="Double-click to rename"
                  >
                    {selectedName}
                  </h3>
                )}
              </div>

              <div className="flex items-center gap-2">
                {saveStatus && (
                  <span className={`text-[12px] ${saveStatus === "saving" ? "text-text-muted" : "text-icon-skill ui2:text-success-text"}`}>
                    {saveStatus === "saving" ? "Saving..." : saveStatus}
                  </span>
                )}
                {applyStatus && (
                  <span className="text-[12px] text-icon-skill ui2:text-success-text">{applyStatus}</span>
                )}
                {!isCreating && selectedName && (
                  <>
                    <button
                      onClick={handleDuplicate}
                      className={`flex h-[26px] items-center gap-1.5 px-2.5 bg-bg-input hover:bg-surface-hover text-text-base rounded text-[11px] font-medium border border-border-strong transition-colors shadow-sm ${UI2_QUIET_BUTTON} ui2:text-[12px] ui2:text-text-muted ui2:shadow-none ui2:hover:text-text-base`}
                    >
                      <Copy size={12} /> Duplicate
                    </button>
                    {/* New project from template */}
                    {onCreateProjectFromTemplate && (
                      <button
                        onClick={() => onCreateProjectFromTemplate(selectedName)}
                        className={`flex h-[26px] items-center gap-1.5 px-2.5 bg-bg-input hover:bg-surface-hover text-text-base rounded text-[11px] font-medium border border-border-strong transition-colors shadow-sm ${UI2_BUTTON}`}
                        title="Create a new project using this template"
                      >
                        <FolderPlus size={12} /> New project...
                      </button>
                    )}
                    {/* Apply to project */}
                    <button
                      onClick={() => {
                        setApplyTargetProject(null);
                        setShowApplyPicker(true);
                      }}
                      className={
                        ui2 && dirty
                          ? "flex h-[30px] items-center rounded-lg border border-line px-2.5 text-[12px] font-medium text-text-base transition-colors hover:bg-hovered"
                          : `flex h-[26px] items-center gap-1.5 px-2.5 bg-brand hover:bg-brand-hover text-white rounded text-[11px] font-medium transition-colors shadow-sm ${UI2_PRIMARY_BUTTON} ui2:text-[12px]`
                      }
                    >
                      Apply to project...
                    </button>
                  </>
                )}
                {dirty && (
                    <button
                      onClick={handleSave}
                      disabled={isCreating && !newName.trim()}
                      className={`flex h-[26px] items-center gap-1.5 px-2.5 bg-brand hover:bg-brand-hover text-white rounded text-[11px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed shadow-sm border border-transparent ${UI2_PRIMARY_BUTTON} ui2:text-[12px]`}
                    >
                    <Check size={12} /> Save
                  </button>
                )}
              </div>
            </div>

            {/* Body */}
            <div className="flex-1 overflow-y-auto p-6 custom-scrollbar" onClick={() => { setConfirmDelete(null); }}>
              <div className="max-w-2xl space-y-8">

                {/* Author */}
                <section className="pb-2 border-b border-border-strong/40 ui2:border-line">
                  <AuthorSection descriptor={template._author ?? { type: "local" }} />
                </section>

                {/* Description */}
                {(template.description || isCreating || dirty) && (
                  <div>
                    <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                      Description
                    </label>
                    <textarea
                      value={template.description}
                      onChange={(e) => updateField("description", e.target.value)}
                      placeholder="What is this template for? What kind of projects should use it?"
                      rows={2}
                      className={`w-full bg-bg-input border border-border-strong/40 hover:border-border-strong focus:border-brand rounded-md px-3 py-2 text-[13px] text-text-base placeholder-text-muted/40 outline-none resize-none transition-colors ${UI2_FIELD}`}
                    />
                  </div>
                )}

                {/* Agents */}
                <AgentSelector
                  agentIds={template.agents}
                  availableAgents={availableAgents}
                  onAdd={(id) => addItem("agents", id)}
                  onRemove={(idx) => removeItem("agents", idx)}
                />

                {/* Sub-Agents */}
                <SubAgentSelector
                  agentIds={template.user_agents}
                  available={availableUserAgents}
                  onAdd={(id) => addItem("user_agents", id)}
                  onRemove={(idx) => removeItem("user_agents", idx)}
                />

                {/* Commands */}
                <CommandSelector
                  commandIds={template.user_commands}
                  available={availableUserCommands}
                  onAdd={(id) => addItem("user_commands", id)}
                  onRemove={(idx) => removeItem("user_commands", idx)}
                />

                {/* Hooks */}
                <HookSelector
                  hookIds={template.hooks}
                  available={availableHooks}
                  onAdd={(id) => addItem("hooks", id)}
                  onRemove={(idx) => removeItem("hooks", idx)}
                />

                {/* Unified Project Instruction */}
                <div>
                  <div className="flex items-center justify-between mb-3">
                    <div className="flex items-center gap-2">
                      <Files size={13} className="text-brand ui2:text-text-subtle" />
                      <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_HEADING}`}>
                        Unified Project Instruction
                      </span>
                      {template.unified_instruction && template.unified_instruction.trim() && (
                        <span className={`text-[10px] text-brand bg-brand/10 px-1.5 py-0.5 rounded ${UI2_PLAIN_PILL}`}>Active</span>
                      )}
                    </div>
                    <div className="flex items-center gap-1.5">
                      {availableFileTemplates.length > 0 && (
                        <button
                          onClick={(e) => { e.stopPropagation(); setShowUnifiedTemplatePicker(!showUnifiedTemplatePicker); }}
                          className="text-[11px] text-text-muted hover:text-text-base flex items-center gap-1 transition-colors px-1.5 py-0.5 hover:bg-bg-sidebar rounded"
                          title="Load from file template"
                        >
                          <LayoutTemplate size={11} /> Template
                        </button>
                      )}
                      {!unifiedEditing ? (
                        <button
                          onClick={() => setUnifiedEditing(true)}
                          className={`text-[11px] text-brand hover:text-brand-hover flex items-center gap-1 transition-colors ${UI2_TEXT_ACTION}`}
                        >
                          <Edit2 size={11} /> Edit
                        </button>
                      ) : (
                        <button
                          onClick={() => setUnifiedEditing(false)}
                          className="text-[11px] text-text-muted hover:text-text-base transition-colors"
                        >
                          Done
                        </button>
                      )}
                    </div>
                  </div>

                  {/* Template picker dropdown */}
                  {showUnifiedTemplatePicker && (
                    <div className={`mb-2 p-2 bg-bg-input border border-border-strong/40 rounded-lg ${UI2_BOX}`} onClick={(e) => e.stopPropagation()}>
                      <p className="text-[10px] text-text-muted mb-1.5 px-1">Load from file template:</p>
                      <div className="space-y-0.5 max-h-32 overflow-y-auto custom-scrollbar">
                        {availableFileTemplates.map((ft) => (
                          <button
                            key={ft}
                            onClick={async () => {
                              try {
                                const content: string = await invoke("read_instruction", { name: ft });
                                updateField("unified_instruction", content);
                                setUnifiedEditing(true);
                              } catch { /* ignore */ }
                              setShowUnifiedTemplatePicker(false);
                            }}
                            className="w-full flex items-center gap-2 px-2 py-1.5 hover:bg-bg-sidebar rounded text-left transition-colors ui2:hover:bg-hovered"
                          >
                            <LayoutTemplate size={11} className="text-accent shrink-0 ui2:text-text-subtle" />
                            <span className="text-[12px] text-text-base">{ft}</span>
                          </button>
                        ))}
                      </div>
                      <button
                        onClick={() => setShowUnifiedTemplatePicker(false)}
                        className="mt-1.5 w-full text-[11px] text-text-muted hover:text-text-base transition-colors text-left px-1"
                      >
                        Cancel
                      </button>
                    </div>
                  )}

                  {unifiedEditing ? (
                    <textarea
                      value={template.unified_instruction || ""}
                      onChange={(e) => updateField("unified_instruction", e.target.value)}
                      placeholder="Write project instructions here. This becomes the single unified instruction file (CLAUDE.md / AGENTS.md etc.) when applied to a project."
                      rows={10}
                      className={`w-full bg-bg-input-dark border border-border-strong/40 hover:border-border-strong focus:border-brand rounded-md px-3 py-2 text-[12px] text-text-base placeholder-text-muted/40 outline-none resize-y transition-colors font-mono leading-relaxed ${UI2_FIELD}`}
                      onClick={(e) => e.stopPropagation()}
                    />
                  ) : (
                    <div
                      className={`min-h-[48px] bg-bg-input border border-border-strong/40 rounded-md px-3 py-2 cursor-pointer hover:border-border-strong transition-colors ${UI2_BOX}`}
                      onClick={() => setUnifiedEditing(true)}
                    >
                      {template.unified_instruction && template.unified_instruction.trim() ? (
                        <pre className="text-[12px] text-text-base font-mono whitespace-pre-wrap line-clamp-4 leading-relaxed">
                          {template.unified_instruction}
                        </pre>
                      ) : (
                        <span className="text-[12px] text-text-muted italic">
                          No unified instruction yet. Click Edit to write one or load from a template.
                        </span>
                      )}
                    </div>
                  )}

                  {/* Rules selection */}
                  <div className="mt-3 pt-3 border-t border-border-strong/40 ui2:border-line">
                    <div className="flex items-center gap-2 mb-2">
                      <ScrollText size={12} className="text-accent-hover ui2:text-text-subtle" />
                      <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_HEADING}`}>Rules</span>
                      {(template.unified_rules || []).length > 0 && (
                        <span className={`text-[10px] text-accent-hover bg-accent-hover/10 px-1.5 py-0.5 rounded ${UI2_PLAIN_PILL}`}>
                          {(template.unified_rules || []).length}
                        </span>
                      )}
                    </div>
                    {availableRules.length > 0 ? (
                      <div className="flex flex-wrap gap-1.5">
                        {availableRules.map((rule) => {
                          const isSelected = (template.unified_rules || []).includes(rule.id);
                          return (
                            <button
                              key={rule.id}
                              onClick={() => {
                                const current = template.unified_rules || [];
                                const updated = isSelected
                                  ? current.filter((r) => r !== rule.id)
                                  : [...current, rule.id];
                                updateField("unified_rules", updated);
                              }}
                              className={`px-2.5 py-1 text-[12px] rounded border transition-colors flex items-center gap-1.5 ${
                                isSelected
                                ? "bg-bg-sidebar border-brand/40 font-medium text-text-base ui2:rounded-md ui2:bg-selected"
                                : `bg-bg-sidebar border-border-strong/40 text-text-muted hover:text-text-base hover:border-border-strong ${UI2_ROW_BUTTON}`
                              }`}
                            >
                              <ScrollText size={10} className={isSelected ? "text-brand ui2:text-text-subtle" : ""} />
                              {rule.name}
                              {isSelected && <Check size={10} className="text-brand ui2:text-text-subtle" />}
                            </button>
                          );
                        })}
                        {/* Rules the template lists but the library no longer holds.
                            Without a chip they could never be unticked. */}
                        {(template.unified_rules || [])
                          .filter((ruleId) => !availableRules.some((rule) => rule.id === ruleId))
                          .map((ruleId) => (
                            <button
                              key={ruleId}
                              onClick={() =>
                                updateField(
                                  "unified_rules",
                                  (template.unified_rules || []).filter((r) => r !== ruleId)
                                )
                              }
                              title="This rule is no longer in the library. Click to remove it from the template."
                              className="px-2.5 py-1 text-[12px] rounded border transition-colors flex items-center gap-1.5 bg-warning/10 border-warning/40 text-warning hover:bg-warning/20 ui2:text-warning-text"
                            >
                              <AlertTriangle size={10} />
                              {ruleId}
                              <span className="text-[10px] uppercase tracking-wide ui2:text-[11px] ui2:normal-case ui2:tracking-normal">Missing</span>
                              <X size={10} />
                            </button>
                          ))}
                      </div>
                    ) : (
                      <p className="text-[11px] text-text-muted italic">
                        No rules created yet. Create rules in the Rules section to attach them here.
                      </p>
                    )}
                  </div>
                </div>

                {/* Skills */}
                <SkillSelector
                  skills={template.skills}
                  availableSkills={availableSkills}
                  onAddMany={addSkills}
                  onRemove={(idx) => removeItem("skills", idx)}
                  showRemoveButtonAlways
                />

                {/* MCP Servers */}
                <McpSelector
                  servers={template.mcp_servers}
                  availableServers={availableMcpServers}
                  onAdd={(s) => addItem("mcp_servers", s)}
                  onRemove={(idx) => removeItem("mcp_servers", idx)}
                  showRemoveButtonAlways
                />

                {/* Applied to */}
                {!isCreating && appliedProjects.length > 0 && (
                  <div>
                    <div className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-3 ${UI2_HEADING}`}>
                      Applied to
                    </div>
                    <div className="flex flex-wrap gap-2">
                      {appliedProjects.map((p) => (
                        <button
                          key={templateProjectKey(p)}
                          onClick={() => onNavigateToProject?.(templateProjectKey(p))}
                          className={`px-2.5 py-1 bg-bg-sidebar border border-border-strong/40 rounded-md text-[12px] text-text-base font-medium hover:border-border-strong hover:text-text-base hover:bg-bg-hover transition-colors cursor-pointer ${UI2_ROW_BUTTON}`}
                        >
                          <ProjectNameLabel label={projectLabelFor(labels, templateProjectKey(p), p.name)} />
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                {/* Delete */}
                {!isCreating && selectedName && !dirty && (
                  <div className="pt-2 border-t border-border-strong/40 flex items-center justify-between ui2:border-line">
                    <p className="text-[11px] text-text-muted">
                      Deleting this template will not affect projects that used it.
                    </p>
                    {confirmDelete === selectedName ? (
                      <div className="flex items-center gap-2">
                        <span className="text-[11px] text-text-muted">Are you sure?</span>
                        <button
                          onClick={() => handleDelete(selectedName)}
                          className="px-2.5 py-1 text-[12px] font-medium text-white bg-danger hover:bg-danger-hover rounded transition-colors"
                        >
                          Delete
                        </button>
                        <button
                          onClick={() => setConfirmDelete(null)}
                          className="px-2.5 py-1 text-[12px] text-text-muted hover:text-text-base bg-bg-sidebar hover:bg-surface rounded transition-colors"
                        >
                          Cancel
                        </button>
                      </div>
                    ) : (
                      <button
                        onClick={() => handleDelete(selectedName)}
                        className="flex items-center gap-1.5 px-3 py-1.5 text-text-muted hover:text-danger text-[12px] transition-colors"
                      >
                        <Trash2 size={12} /> Delete
                      </button>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>
        )}
      </AssetDrawer>

      {/* Apply-to-project modal */}
      {showApplyPicker && template && (
        <ApplyToProjectModal
          projects={[...allProjects]
            .filter((p) => p.local_archived !== true)
            .sort((a, b) => a.name.localeCompare(b.name))}
          appliedProjectKeys={appliedProjects.map(templateProjectKey)}
          labels={labels}
          selected={applyTargetProject}
          onSelect={setApplyTargetProject}
          onCancel={() => {
            setShowApplyPicker(false);
            setApplyTargetProject(null);
          }}
          onConfirm={() => {
            if (!applyTargetProject) return;
            const target = applyTargetProject;
            setApplyTargetProject(null);
            applyToProject(target);
          }}
        />
      )}
    </div>
  );
}

/** The key a project is addressed by: its local_key, else its name. */
function templateProjectKey(p: Project): string {
  return p.local_key !== undefined && p.local_key !== "" ? p.local_key : p.name;
}

function ApplyToProjectModal({
  projects,
  appliedProjectKeys,
  labels,
  selected,
  onSelect,
  onCancel,
  onConfirm,
}: {
  projects: Project[];
  /** local_keys of projects the template is already applied to. */
  appliedProjectKeys: string[];
  /** Display labels keyed by local_key, so duplicated names show their folder. */
  labels: ReadonlyMap<string, ProjectLabel>;
  /** local_key of the chosen project. */
  selected: string | null;
  onSelect: (projectKey: string) => void;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const [filter, setFilter] = useState("");
  const trimmed = filter.trim().toLowerCase();
  const labelOf = (p: Project): ProjectLabel => projectLabelFor(labels, templateProjectKey(p), p.name);
  const visible = trimmed
    ? projects.filter((p) => projectLabelText(labelOf(p)).toLowerCase().includes(trimmed))
    : projects;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div className="absolute inset-0 bg-black/50" onClick={onCancel} />
      <div className="relative bg-bg-input border border-border-strong rounded-xl shadow-2xl w-full max-w-md mx-4 flex flex-col max-h-[80vh]">
        <div className="flex items-center justify-between px-5 py-4 border-b border-border-strong/40 flex-shrink-0">
          <h2 className="text-[15px] font-semibold text-text-base">Apply Template to Project</h2>
          <button
            onClick={onCancel}
            className="p-1 text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded transition-colors"
          >
            <X size={16} />
          </button>
        </div>

        <div className="px-5 pt-3 pb-2 flex-shrink-0">
          <p className="text-[12px] text-text-muted leading-relaxed mb-3">
            Select a project to apply this template to. Resources will only be added — existing
            project configuration will not be overwritten or removed.
          </p>
          {projects.length > 0 && (
            <div className="flex items-center gap-2 px-3 py-2 bg-bg-base border border-border-strong/40 rounded-md">
              <Search size={12} className="text-text-muted shrink-0" />
              <input
                type="text"
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="Filter projects..."
                autoFocus
                className="flex-1 bg-transparent outline-none text-[13px] text-text-base placeholder-text-muted/50"
              />
              {filter && (
                <button
                  onClick={() => setFilter("")}
                  className="text-text-muted hover:text-text-base transition-colors"
                >
                  <X size={11} />
                </button>
              )}
            </div>
          )}
        </div>

        <div className="flex-1 overflow-y-auto custom-scrollbar px-3 pb-3 min-h-0">
          {projects.length === 0 ? (
            <div className="px-3 py-8 text-[12px] text-text-muted text-center">
              No projects yet. Create a project first.
            </div>
          ) : visible.length === 0 ? (
            <div className="px-3 py-8 text-[12px] text-text-muted text-center">
              No projects match.
            </div>
          ) : (
            <ul className="space-y-1">
              {visible.map((p) => {
                const key = templateProjectKey(p);
                const isSelected = selected === key;
                const alreadyApplied = appliedProjectKeys.includes(key);
                return (
                  <li key={key}>
                    <button
                      onClick={() => onSelect(key)}
                      onDoubleClick={() => { onSelect(key); onConfirm(); }}
                      className={`w-full flex items-center gap-3 px-3 py-2.5 rounded-lg text-left transition-colors ${
                        isSelected
                          ? "bg-brand/15 border border-brand/40"
                          : "border border-transparent hover:bg-bg-sidebar"
                      }`}
                    >
                      <Folder size={14} className={isSelected ? "text-brand flex-shrink-0" : "text-text-muted flex-shrink-0"} />
                      <div className="flex-1 min-w-0">
                        <div className="text-[13px] font-medium text-text-base truncate"><ProjectNameLabel label={labelOf(p)} /></div>
                        {p.directory && (
                          <div className="text-[11px] text-text-muted truncate">{p.directory}</div>
                        )}
                      </div>
                      {alreadyApplied && (
                        <span className="flex items-center gap-1 text-[10px] text-icon-skill flex-shrink-0">
                          <Check size={11} /> Applied
                        </span>
                      )}
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-5 py-3 border-t border-border-strong/40 flex-shrink-0">
          <button
            onClick={onCancel}
            className="flex h-[28px] items-center px-3 text-[12px] text-text-muted hover:text-text-base bg-bg-sidebar hover:bg-surface rounded transition-colors"
          >
            Cancel
          </button>
          <button
            onClick={onConfirm}
            disabled={!selected}
            className="flex h-[28px] items-center gap-1.5 px-3 bg-brand hover:bg-brand-hover text-white rounded text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed shadow-sm"
          >
            <Check size={12} /> Apply
          </button>
        </div>
      </div>
    </div>
  );
}
