import { uiText } from "../../lib/i18n";
import { useState, useEffect, useMemo, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  loadProjectSummaries,
  membersWithoutProject,
  projectKeyOf,
  projectLabelFor,
  projectLabels,
  projectLabelText,
  visibleProjects,
  type ProjectLabel,
} from "../../lib/projectIdentity";
import { ProjectNameLabel } from "../../components/ProjectNameLabel";
import { emitGroupsUpdated } from "../../lib/groupEvents";
import type { ProjectSummary } from "./projects/types";
import { ask } from "@tauri-apps/plugin-dialog";
import { Plus, X, Edit2, Check, Layers, FolderOpen } from "lucide-react";
import { GroupContextsSection } from "./contexts/GroupContextsSection";
import { GroupProfilesSection } from "./projects/GroupProfilesSection";
import { GroupEditAcrossSection } from "./projects/GroupEditAcrossSection";

// ── Types ─────────────────────────────────────────────────────────────────────

interface ProjectGroup {
  name: string;
  description: string;
  projects: string[];
  /** Context slugs attached to the group. Changed only through attach/detach_context. */
  contexts?: string[];
  /** Profile names attached to the group. Changed only through attach/detach_profile_to/from_group. */
  profiles?: string[];
  /** "Allow agents to edit across this group". Changed only through set_group_agents_edit_across_group. */
  agents_edit_across_group?: boolean;
  created_at: string;
  updated_at: string;
}

/**
 * Contexts, profiles and the edit-across switch change through their own
 * commands, possibly from an agent over MCP while this page is open. Take
 * them from disk so a save of another field never writes back an old value.
 */
async function withLatestGroupSettings(updated: ProjectGroup): Promise<ProjectGroup> {
  try {
    const raw: string = await invoke("read_group", { name: updated.name });
    const latest: ProjectGroup = JSON.parse(raw);
    return {
      ...updated,
      contexts: latest.contexts ?? [],
      profiles: latest.profiles ?? [],
      agents_edit_across_group: latest.agents_edit_across_group === true,
    };
  } catch {
    // A new group has no file yet, so there is nothing to preserve.
    return updated;
  }
}

/**
 * The group as `save_group` should receive it. The edit-across switch is left
 * out, so the backend keeps the stored value while it holds the file, rather
 * than taking a copy this page read earlier.
 */
export function groupSavePayload(group: ProjectGroup): string {
  const { agents_edit_across_group: _omitted, ...rest } = group;
  return JSON.stringify(rest);
}

/** The names this page accepts for a new or renamed group. `rename_group` applies the same rule. */
const GROUP_NAME_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9 _-]*$/;
const GROUP_NAME_RULE = "Name may only contain letters, numbers, spaces, hyphens, and underscores.";

/** What deleting a group does, including the profiles its projects lose. */
function deleteGroupWarning(profiles: string[]): string {
  const base = "This will not delete the projects themselves.";
  if (profiles.length === 0) return base;
  const one = profiles.length === 1;
  return `${base}\n\nIts projects will lose the ${one ? "profile" : "profiles"} this group provides (${profiles.join(", ")}) and everything ${one ? "that profile" : "those profiles"} added.`;
}

/**
 * A group profile change rewrites member projects. The project editor reloads
 * its open project on `profiles-updated`, so reuse that event.
 */
function notifyProjectProfilesChanged() {
  window.dispatchEvent(new CustomEvent("profiles-updated"));
}

interface ProjectGroupsProps {
  /** Opens a project by local_key (or by name when it has no key). */
  onNavigateToProject?: (projectKey: string) => void;
  initialGroup?: string | null;
  onInitialGroupConsumed?: () => void;
}

// ── Component ─────────────────────────────────────────────────────────────────

export default function ProjectGroups({ onNavigateToProject, initialGroup, onInitialGroupConsumed }: ProjectGroupsProps) {
  const [groups, setGroups] = useState<string[]>([]);
  const [selectedName, setSelectedName] = useState<string | null>(null);
  // Event handlers read the selection here. A handler bound in an earlier
  // render would otherwise still see a group that was deleted since.
  const selectedNameRef = useRef<string | null>(null);
  selectedNameRef.current = selectedName;
  const [group, setGroup] = useState<ProjectGroup | null>(null);
  // `read_group` lists members by local_key; names come from the summaries.
  const [summaries, setSummaries] = useState<ProjectSummary[]>([]);
  const labels = useMemo(() => projectLabels(summaries), [summaries]);
  const knownKeys = useMemo(() => new Set(summaries.map(projectKeyOf)), [summaries]);

  // Edit state
  const [isEditing, setIsEditing] = useState(false);
  const [editDescription, setEditDescription] = useState("");

  // Rename state
  const [isRenaming, setIsRenaming] = useState(false);
  const [renameValue, setRenameValue] = useState("");

  // Create state
  const [isCreating, setIsCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [newDescription, setNewDescription] = useState("");

  const [error, setError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  // Load group list and all available projects on mount.
  useEffect(() => {
    loadGroups();
    loadAllProjects();
  }, []);

  // Reload when any component signals a group change
  useEffect(() => {
    // Keep a description being edited: a switch or attach elsewhere on the
    // page fires this too.
    // A selected group that is no longer listed was deleted, so move on
    // rather than read it again.
    const handler = async () => {
      const list = await loadGroups();
      const current = selectedNameRef.current;
      if (!current || list === null) return;
      if (list.includes(current)) loadGroup(current, true);
      else await showFirstGroup(list);
    };
    window.addEventListener("groups-updated", handler);
    return () => window.removeEventListener("groups-updated", handler);
  }, []);

  // Select initial group when provided
  useEffect(() => {
    if (initialGroup && groups.includes(initialGroup) && selectedName !== initialGroup) {
      loadGroup(initialGroup);
      if (onInitialGroupConsumed) onInitialGroupConsumed();
    }
  }, [initialGroup, groups]);

  /** Load the sorted group list. Returns it, or null when it could not be read. */
  const loadGroups = async (): Promise<string[] | null> => {
    try {
      const result: string[] = await invoke("list_groups");
      const sorted = result.sort((a, b) => a.localeCompare(b));
      setGroups(sorted);
      setError(null);
      return sorted;
    } catch (err: any) {
      setError(uiText("Failed to load groups: {0}", err));
      return null;
    }
  };

  /** Open the first group in `list`, or the empty state when there is none. */
  const showFirstGroup = async (list: string[]) => {
    const first = list[0];
    if (first !== undefined) {
      await loadGroup(first);
      return;
    }
    selectedNameRef.current = null;
    setSelectedName(null);
    setGroup(null);
    setIsEditing(false);
  };

  const loadAllProjects = async () => {
    try {
      const result = await loadProjectSummaries();
      setSummaries([...result].sort((a, b) => a.name.localeCompare(b.name)));
    } catch {
      // Non-fatal.
    }
  };

  const loadGroup = async (name: string, keepEdit = false) => {
    try {
      const raw: string = await invoke("read_group", { name });
      const g: ProjectGroup = JSON.parse(raw);
      setGroup(g);
      setSelectedName(name);
      if (!keepEdit) {
        setEditDescription(g.description);
        setIsEditing(false);
        setIsRenaming(false);
      }
      setError(null);
    } catch (err: any) {
      // Stay on the group: the panel offers Delete, the one way to clear a
      // damaged file from here.
      setGroup(null);
      setSelectedName(name);
      setIsEditing(false);
      setError(uiText("Failed to load group: {0}", err));
    }
  };

  const handleSelectGroup = (name: string) => {
    // No group loaded means the last read failed, so a click retries it.
    if (selectedName === name && group && !isCreating) return;
    setIsCreating(false);
    loadGroup(name);
  };

  // ── Save description ──────────────────────────────────────────────────────

  const handleSaveDescription = async () => {
    if (!group) return;
    setIsSaving(true);
    try {
      const updated: ProjectGroup = await withLatestGroupSettings({
        ...group,
        description: editDescription,
        updated_at: new Date().toISOString(),
      });
      await invoke("save_group", {
        name: group.name,
        data: groupSavePayload(updated),
      });
      setGroup(updated);
      setIsEditing(false);
      setError(null);
    } catch (err: any) {
      setError(uiText("Failed to save group: {0}", err));
    } finally {
      setIsSaving(false);
    }
  };

  // ── Create group ──────────────────────────────────────────────────────────

  const handleStartCreate = () => {
    setIsCreating(true);
    setSelectedName(null);
    setGroup(null);
    setNewName("");
    setNewDescription("");
    setError(null);
  };

  const handleCreateGroup = async () => {
    const name = newName.trim();
    if (!name) {
      setError(uiText("Group name is required."));
      return;
    }
    if (!GROUP_NAME_PATTERN.test(name)) {
      setError(GROUP_NAME_RULE);
      return;
    }
    setIsSaving(true);
    try {
      const now = new Date().toISOString();
      const newGroup: ProjectGroup = {
        name,
        description: newDescription.trim(),
        projects: [],
        created_at: now,
        updated_at: now,
      };
      await invoke("save_group", { name, data: JSON.stringify(newGroup) });
      await loadGroups();
      setIsCreating(false);
      loadGroup(name);
      window.dispatchEvent(new CustomEvent("groups-updated"));
    } catch (err: any) {
      setError(uiText("Failed to create group: {0}", err));
    } finally {
      setIsSaving(false);
    }
  };

  // ── Rename group ──────────────────────────────────────────────────────────

  const handleStartRename = () => {
    if (!group) return;
    setRenameValue(group.name);
    setIsRenaming(true);
    setError(null);
  };

  const handleRenameGroup = async () => {
    if (!group) return;
    const oldName = group.name;
    const name = renameValue.trim();
    if (!name) {
      setError(uiText("Enter a name for the group."));
      return;
    }
    if (name === oldName) {
      setIsRenaming(false);
      return;
    }
    if (!GROUP_NAME_PATTERN.test(name)) {
      setError(GROUP_NAME_RULE);
      return;
    }
    // The backend refuses this too. Checking here gives the reason without a round trip.
    const clash = groups.find((g) => g !== oldName && g.toLowerCase() === name.toLowerCase());
    if (clash !== undefined) {
      setError(uiText("A group named \"{0}\" already exists.", clash));
      return;
    }
    setIsSaving(true);
    try {
      await invoke("rename_group", { oldName, newName: name });
      // Set before the event, so the listener reloads the renamed group.
      selectedNameRef.current = name;
      setIsRenaming(false);
      setError(null);
      await loadGroups();
      await loadGroup(name, true);
      emitGroupsUpdated({ from: oldName, to: name });
      // Project editors show which group provides a profile.
      if ((group.profiles ?? []).length > 0) notifyProjectProfilesChanged();
    } catch (err: any) {
      setError(uiText("Failed to rename group: {0}", err));
    } finally {
      setIsSaving(false);
    }
  };

  // ── Delete group ──────────────────────────────────────────────────────────

  const handleDeleteGroup = async (name: string) => {
    // Profiles can change while this page is open, so prefer the copy on disk.
    // The list only words the warning. An unreadable group must still be
    // deletable, so fall back to the copy on screen.
    let groupProfiles: string[] = group?.name === name ? group.profiles ?? [] : [];
    let unreadable = false;
    try {
      const raw: string = await invoke("read_group", { name });
      const latest: ProjectGroup = JSON.parse(raw);
      groupProfiles = latest.profiles ?? [];
    } catch (err) {
      console.warn(`Could not re-read group '${name}' before delete:`, err);
      unreadable = group?.name !== name;
    }
    const warning = unreadable
      ? `${deleteGroupWarning([])}\n\nThis group's file could not be read. Its projects will lose whatever it provides the next time they are saved.`
      : deleteGroupWarning(groupProfiles);
    const confirmed = await ask(uiText("Delete group \"{0}\"? {1}", name, warning), {
      title: uiText("Delete Group"),
      kind: "warning",
    });
    if (!confirmed) return;
    try {
      await invoke("delete_group", { name });
      const wasShown = selectedNameRef.current === name;
      if (wasShown) {
        // Clear the ref now: the groups-updated listener must not read the
        // deleted group before the next render.
        selectedNameRef.current = null;
        setSelectedName(null);
        setGroup(null);
        setIsEditing(false);
      }
      const remaining = await loadGroups();
      if (wasShown && remaining !== null) await showFirstGroup(remaining);
      window.dispatchEvent(new CustomEvent("groups-updated"));
      if (groupProfiles.length > 0) notifyProjectProfilesChanged();
    } catch (err: any) {
      setError(uiText("Failed to delete group: {0}", err));
    }
  };

  // ── Project membership ────────────────────────────────────────────────────

  const handleAddProject = async (projectKey: string) => {
    if (!group) return;
    if (group.projects.includes(projectKey)) return;
    const updated: ProjectGroup = {
      ...group,
      projects: [...group.projects, projectKey],
      updated_at: new Date().toISOString(),
    };
    // Sync ALL projects in the group, not just the newly added one.
    // Each project's group block lists peer projects, so adding a project
    // means all existing projects need their peer list updated.
    await persistGroup(updated, updated.projects, [projectKey]);
  };

  const handleRemoveProject = async (projectKey: string) => {
    if (!group) return;
    const updated: ProjectGroup = {
      ...group,
      projects: membersWithoutProject(group.projects, projectKey, summaries),
      updated_at: new Date().toISOString(),
    };
    // Sync all remaining projects (peer lists change) and the removed
    // checkouts (to remove the group block from their instruction files).
    const toSync = [...group.projects];
    await persistGroup(updated, toSync);
  };

  /** Save the group then re-sync each affected project so instruction files
   *  are updated immediately without requiring a manual sync. */
  const persistGroup = async (changed: ProjectGroup, syncProjects: string[] = [], joining: string[] = []) => {
    try {
      const updated = await withLatestGroupSettings(changed);
      await invoke("save_group", {
        name: updated.name,
        data: groupSavePayload(updated),
        joining,
      });
      setGroup(updated);
      setError(null);
      // Fire-and-forget syncs — errors are non-fatal (instruction files will be
      // updated on the next explicit sync if this fails).
      for (const name of syncProjects) {
        invoke("sync_project", { name }).catch((e: unknown) => {
          console.warn(`Group sync: could not re-sync project '${name}':`, e);
        });
      }
      window.dispatchEvent(new CustomEvent("groups-updated"));
    } catch (err: any) {
      setError(uiText("Failed to update group: {0}", err));
    }
  };

  // ── Projects not yet in this group ───────────────────────────────────────

  // Archived projects are not offered. Members already in the group stay
  // listed with an Archived tag.
  const availableProjects = visibleProjects(summaries, false)
    .map(projectKeyOf)
    .filter((key) => group && !group.projects.includes(key))
    .map((key) => ({ key, label: projectLabelFor(labels, key) }));

  // ── Render ────────────────────────────────────────────────────────────────

  return (
    <div className="flex h-full">
      {/* Sidebar list */}
      <aside className="w-52 flex-shrink-0 border-r border-border-strong/40 flex flex-col">
        <div className="flex items-center justify-between px-4 py-3 border-b border-border-strong/40">
          <span className="text-[12px] font-semibold text-text-muted uppercase tracking-wider">{uiText("Groups")}</span>
          <button
            onClick={handleStartCreate}
            className="flex items-center justify-center w-[22px] h-[22px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors"
            title={uiText("New group")}
          >
            <Plus size={13} />
          </button>
        </div>
        <ul className="flex-1 overflow-y-auto py-1 custom-scrollbar">
          {groups.length === 0 && !isCreating && (
            <li className="px-4 py-3 text-[12px] text-text-muted">{uiText("No groups yet.")}</li>
          )}
          {groups.map((name) => (
            <li key={name}>
              <button
                onClick={() => handleSelectGroup(name)}
                className={`w-full flex items-center gap-2 px-3 py-1.5 text-[13px] transition-colors ${
                  selectedName === name && !isCreating
                    ? "bg-bg-sidebar text-text-base"
                    : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
                }`}
              >
                <Layers size={13} className="shrink-0" />
                <span className="flex-1 text-left truncate">{name}</span>
              </button>
            </li>
          ))}
        </ul>
      </aside>

      {/* Main panel */}
      <div className="flex-1 flex flex-col min-w-0 overflow-y-auto custom-scrollbar">
        {error && (
          <div className="mx-6 mt-4 px-3 py-2 rounded bg-red-500/10 border border-red-500/30 text-red-400 text-[12px]">
            {error}
          </div>
        )}

        {/* Create form */}
        {isCreating && (
          <div className="p-6 max-w-xl">
            <h2 className="text-[15px] font-semibold text-text-base mb-4">{uiText("New Project Group")}</h2>
            <div className="space-y-3">
              <div>
                <label className="block text-[12px] font-medium text-text-muted mb-1">
                  {uiText("Name")} <span className="text-red-400">*</span>
                </label>
                <input
                  type="text"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  placeholder={uiText("e.g. monorepo-services")}
                  className="w-full px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/50 text-text-base text-[13px] placeholder:text-text-muted/50 focus:outline-none focus:border-brand/60"
                  autoFocus
                  onKeyDown={(e) => {
                    if (e.key === "Enter") handleCreateGroup();
                    if (e.key === "Escape") setIsCreating(false);
                  }}
                />
              </div>
              <div>
                <label className="block text-[12px] font-medium text-text-muted mb-1">
                  {uiText("Description")}
                  <span className="ml-1.5 font-normal opacity-60">{uiText("— injected into all member project instructions")}</span>
                </label>
                <input
                  type="text"
                  value={newDescription}
                  onChange={(e) => setNewDescription(e.target.value)}
                  placeholder={uiText("e.g. Backend services sharing a common API contract")}
                  className="w-full px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/50 text-text-base text-[13px] placeholder:text-text-muted/50 focus:outline-none focus:border-brand/60"
                  onKeyDown={(e) => {
                    if (e.key === "Enter") handleCreateGroup();
                    if (e.key === "Escape") setIsCreating(false);
                  }}
                />
              </div>
              <div className="flex gap-2 pt-1">
                <button
                  onClick={handleCreateGroup}
                  disabled={isSaving || !newName.trim()}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                >
                  <Check size={13} />
                  {uiText("Create")}
                </button>
                <button
                  onClick={() => setIsCreating(false)}
                  className="px-3 py-1.5 rounded-md text-[12px] font-medium text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors"
                >
                  {uiText("Cancel")}
                </button>
              </div>
            </div>
          </div>
        )}

        {/* Group that could not be read */}
        {selectedName && !group && !isCreating && (
          <div className="p-6 max-w-2xl">
            <div className="flex items-start justify-between">
              <div className="flex items-center gap-2">
                <Layers size={18} className="text-text-muted shrink-0" />
                <h2 className="text-[16px] font-semibold text-text-base">{selectedName}</h2>
              </div>
              <button
                onClick={() => handleDeleteGroup(selectedName)}
                className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors"
                title={uiText("Delete group")}
              >
                <X size={14} />
              </button>
            </div>
            <p className="mt-2 text-[13px] text-text-muted">
              {uiText("This group's file could not be read. Repair the file, or delete the group. Its members keep what it provides for now.")}
            </p>
          </div>
        )}

        {/* Group detail */}
        {group && !isCreating && (
          <div className="p-6 space-y-6 max-w-2xl">
            {/* Header */}
            <div className="flex items-start justify-between">
              {isRenaming ? (
                <div className="flex-1 space-y-2 mr-3">
                  <label htmlFor="rename-group" className="block text-[12px] font-medium text-text-muted">
                    {uiText("Group name")}
                  </label>
                  <input
                    id="rename-group"
                    type="text"
                    value={renameValue}
                    onChange={(e) => setRenameValue(e.target.value)}
                    className="w-full px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/50 text-text-base text-[13px] focus:outline-none focus:border-brand/60"
                    autoFocus
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleRenameGroup();
                      if (e.key === "Escape") setIsRenaming(false);
                    }}
                  />
                  <div className="flex gap-2">
                    <button
                      onClick={handleRenameGroup}
                      disabled={isSaving || !renameValue.trim()}
                      className="flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
                    >
                      <Check size={11} />
                      {uiText("Rename")}
                    </button>
                    <button
                      onClick={() => setIsRenaming(false)}
                      className="px-2.5 py-1 rounded text-[11px] text-text-muted hover:text-text-base transition-colors"
                    >
                      {uiText("Cancel")}
                    </button>
                  </div>
                </div>
              ) : (
                <div className="flex items-center gap-2">
                  <Layers size={18} className="text-text-muted shrink-0" />
                  <h2 className="text-[16px] font-semibold text-text-base">{group.name}</h2>
                  <button
                    onClick={handleStartRename}
                    className="text-text-muted hover:text-text-base transition-colors"
                    title={uiText("Rename group")}
                  >
                    <Edit2 size={12} />
                  </button>
                </div>
              )}
              <button
                onClick={() => handleDeleteGroup(group.name)}
                className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors"
                title={uiText("Delete group")}
              >
                <X size={14} />
              </button>
            </div>

            {/* Description */}
            <div>
              <div className="flex items-center gap-2 mb-1">
                <span className="text-[12px] font-semibold text-text-muted uppercase tracking-wider">{uiText("Description")}</span>
                {!isEditing && (
                  <button
                    onClick={() => {
                      // A background reload keeps the draft, so start from the latest text.
                      setEditDescription(group.description);
                      setIsEditing(true);
                    }}
                    className="text-text-muted hover:text-text-base transition-colors"
                    title={uiText("Edit description")}
                  >
                    <Edit2 size={11} />
                  </button>
                )}
              </div>
              {isEditing ? (
                <div className="space-y-2">
                  <input
                    type="text"
                    value={editDescription}
                    onChange={(e) => setEditDescription(e.target.value)}
                    placeholder={uiText("e.g. Backend services sharing a common API contract")}
                    className="w-full px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/50 text-text-base text-[13px] placeholder:text-text-muted/50 focus:outline-none focus:border-brand/60"
                    autoFocus
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleSaveDescription();
                      if (e.key === "Escape") {
                        setEditDescription(group.description);
                        setIsEditing(false);
                      }
                    }}
                  />
                  <div className="flex gap-2">
                    <button
                      onClick={handleSaveDescription}
                      disabled={isSaving}
                      className="flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-50"
                    >
                      <Check size={11} />
                      {uiText("Save")}
                    </button>
                    <button
                      onClick={() => {
                        setEditDescription(group.description);
                        setIsEditing(false);
                      }}
                      className="px-2.5 py-1 rounded text-[11px] text-text-muted hover:text-text-base transition-colors"
                    >
                      {uiText("Cancel")}
                    </button>
                  </div>
                </div>
              ) : (
                <p className="text-[13px] text-text-muted">
                  {group.description.trim() || (
                    <span className="italic opacity-60">{uiText("No description. Add one — it will be injected into all member project instructions.")}</span>
                  )}
                </p>
              )}
            </div>

            {/* Projects in group */}
            <div>
              <div className="flex items-center gap-2 mb-3">
                <span className="text-[12px] font-semibold text-text-muted uppercase tracking-wider">{uiText("Projects")}</span>
                <span className="text-[11px] text-text-muted bg-bg-sidebar px-1.5 rounded">
                  {group.projects.length}
                </span>
              </div>

              {group.projects.length === 0 ? (
                <p className="text-[13px] text-text-muted italic opacity-60">
                  {uiText("No projects in this group yet. Add projects below.")}
                </p>
              ) : (
                <ul className="space-y-1.5">
                  {group.projects.map((member) => {
                    // A member no registered project has (a deleted project)
                    // is shown as stored so it can still be removed.
                    const known = knownKeys.has(member);
                    const label = projectLabelFor(labels, member);
                    const text = projectLabelText(label);
                    const canOpen = known && onNavigateToProject !== undefined;
                    return (
                    <li
                      key={member}
                      className="flex items-center gap-2 px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/30"
                    >
                      <FolderOpen size={13} className="text-text-muted shrink-0" />
                      <span
                        className={`flex-1 text-[13px] text-text-base truncate ${canOpen ? "cursor-pointer hover:text-brand transition-colors" : ""}`}
                        onClick={() => { if (canOpen) onNavigateToProject?.(member); }}
                        title={canOpen ? uiText("Open {0}", text) : known ? text : uiText("{0} (not a registered project)", text)}
                      >
                        <ProjectNameLabel label={label} />
                      </span>
                      <button
                        onClick={() => handleRemoveProject(member)}
                        className="flex items-center justify-center w-[20px] h-[20px] rounded text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors shrink-0"
                        title={uiText("Remove {0} from group", text)}
                      >
                        <X size={11} />
                      </button>
                    </li>
                    );
                  })}
                </ul>
              )}

              {/* Add project picker */}
              {availableProjects.length > 0 && (
                <div className="mt-3">
                  <AddProjectPicker
                    projects={availableProjects}
                    onAdd={handleAddProject}
                  />
                </div>
              )}
            </div>

            {/* Group configuration */}
            <div className="pt-5 border-t border-border-strong/40 space-y-5">
              <div>
                <h3 className="text-[14px] font-semibold text-text-base">{uiText("Group configuration")}</h3>
                <p className="text-[12px] text-text-muted mt-0.5">
                  {uiText("Settings here apply to every project in the group.")}
                </p>
              </div>

              <GroupProfilesSection
                groupName={group.name}
                profiles={group.profiles ?? []}
                // The groups-updated listener reloads this group from disk.
                onChanged={() => {
                  window.dispatchEvent(new CustomEvent("groups-updated"));
                  notifyProjectProfilesChanged();
                }}
              />

              <GroupContextsSection
                groupName={group.name}
                contexts={group.contexts ?? []}
                // The groups-updated listener reloads this group from disk.
                onChanged={() => window.dispatchEvent(new CustomEvent("groups-updated"))}
              />

              <GroupEditAcrossSection
                groupName={group.name}
                enabled={group.agents_edit_across_group === true}
                // The groups-updated listener reloads this group from disk.
                onChanged={() => window.dispatchEvent(new CustomEvent("groups-updated"))}
              />
            </div>

            {/* Info callout */}
            <div className="rounded-md bg-bg-input border border-border-strong/30 px-3 py-2.5 text-[12px] text-text-muted space-y-1">
              <p className="font-medium text-text-base">{uiText("How groups work")}</p>
              <p>
                {uiText("When a project in this group is synced, Automatic injects a context block into its agent instruction files. The block lists all related projects — with their descriptions and relative paths — so your agent can recognise and navigate between them.")}
              </p>
              <p>
                {uiText("Profiles and contexts under Group configuration reach every project in the group, and are removed here.")}
              </p>
            </div>
          </div>
        )}

        {/* Empty state */}
        {!selectedName && !group && !isCreating && (
          <div className="flex-1 flex flex-col items-center justify-center text-center p-8">
            <Layers size={32} className="text-text-muted/30 mb-3" />
            <p className="text-[14px] font-medium text-text-base mb-1">{uiText("No group selected")}</p>
            <p className="text-[13px] text-text-muted max-w-sm">
              {uiText("Select a group from the sidebar, or create one to start linking related projects.")}
            </p>
            <button
              onClick={handleStartCreate}
              className="mt-4 flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand hover:bg-brand-hover text-white transition-colors"
            >
              <Plus size={13} />
              {uiText("New Group")}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

// ── AddProjectPicker ──────────────────────────────────────────────────────────

interface AddProjectPickerProps {
  /** Projects to offer, by local_key, with their display labels. */
  projects: { key: string; label: ProjectLabel }[];
  onAdd: (projectKey: string) => void;
}

function AddProjectPicker({ projects, onAdd }: AddProjectPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");

  // Matches the folder hint too, so a repeated name can be narrowed down.
  const filtered = projects.filter((p) =>
    projectLabelText(p.label).toLowerCase().includes(query.toLowerCase())
  );

  if (!open) {
    return (
      <button
        onClick={() => setOpen(true)}
        className="flex items-center gap-1.5 px-2.5 py-1 rounded text-[12px] text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors border border-dashed border-border-strong/40"
      >
        <Plus size={12} />
        {uiText("Add project")}
      </button>
    );
  }

  return (
    <div className="border border-border-strong/40 rounded-md bg-bg-input overflow-hidden">
      <input
        type="text"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={uiText("Search projects…")}
        className="w-full px-3 py-1.5 bg-transparent border-b border-border-strong/30 text-[13px] text-text-base placeholder:text-text-muted/50 focus:outline-none"
        autoFocus
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setOpen(false);
            setQuery("");
          }
        }}
      />
      <ul className="max-h-48 overflow-y-auto custom-scrollbar">
        {filtered.length === 0 && (
          <li className="px-3 py-2 text-[12px] text-text-muted">{uiText("No matching projects.")}</li>
        )}
        {filtered.map(({ key, label }) => (
          <li key={key}>
            <button
              onClick={() => {
                onAdd(key);
                setOpen(false);
                setQuery("");
              }}
              className="w-full flex items-center gap-2 px-3 py-1.5 text-[13px] text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors text-left"
            >
              <FolderOpen size={12} className="shrink-0" />
              <ProjectNameLabel label={label} />
            </button>
          </li>
        ))}
      </ul>
      <div className="border-t border-border-strong/30 px-3 py-1.5">
        <button
          onClick={() => {
            setOpen(false);
            setQuery("");
          }}
          className="text-[11px] text-text-muted hover:text-text-base transition-colors"
        >
          {uiText("Cancel")}
        </button>
      </div>
    </div>
  );
}
