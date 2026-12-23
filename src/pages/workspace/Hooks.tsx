import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import {
  Check,
  ChevronDown,
  Edit2,
  Plus,
  Search,
  Webhook,
  X,
} from "lucide-react";
import type { AgentInfo } from "../../components/AgentSelector";
import { LineNumberedTextarea } from "../../components/LineNumberedTextarea";
import { useRecentlyAdded } from "../../lib/useRecentlyAdded";
import { AssetTable } from "../../components/AssetTable";
import { AssetDrawer } from "../../components/AssetDrawer";
import { ChoiceSelect } from "../../components/ChoiceSelect";
import { LockCell } from "../../components/ProtectionBadge";
import { useBulkSelection } from "../../lib/useBulkSelection";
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
  UI2_PRIMARY_BUTTON,
  UI2_QUIET,
  UI2_QUIET_BUTTON,
  UI2_ROW,
  UI2_ROW_ICON,
  UI2_ROW_OFF,
  UI2_ROW_ON,
  UI2_SEARCH,
  UI2_TOOLBAR,
  UI2_TOOLBAR_ROW,
} from "../../lib/ui2Classes";

// ── Types ──────────────────────────────────────────────────────────────────
//
// Per-agent hook event catalogues are no longer hardcoded here. Each
// `AgentInfo` fetched from the backend carries its own `hook_events`, sourced
// from `Agent::hook_events()` in src-tauri/src/agent/*.rs — see
// `eventsByAgent` below.

interface HookEntry {
  id: string;
  name: string;
  agent: string;
  event: string;
  plugin_id?: string | null;
}

type HookHandler =
  | { kind: "command"; command: string }
  | { kind: "script"; interpreter: string; script: string }
  | { kind: "path"; path: string; interpreter?: string | null };

interface Hook {
  name: string;
  agent: string;
  event: string;
  matcher?: string | null;
  handler: HookHandler;
  timeout_sec?: number | null;
  plugin_id?: string | null;
}

interface EditorState {
  name: string;
  agent: string;
  event: string;
  matcher: string;
  handlerKind: "command" | "script" | "path";
  command: string;
  interpreter: string;
  script: string;
  scriptPath: string;
  timeoutSec: string;
}

const DEFAULT_EDITOR: EditorState = {
  name: "",
  agent: "claude",
  // Left blank rather than hardcoded to a Claude-specific event name: the
  // valid event set now comes from the backend (`eventsByAgent`) and is not
  // known at module load time. `startCreate()` and the agent picker's
  // onChange fill in a real default once the agent list has loaded.
  event: "",
  matcher: "",
  handlerKind: "command",
  command: "",
  interpreter: "bash",
  script: "",
  scriptPath: "",
  timeoutSec: "",
};

// Hooks provided by a plugin cannot be edited or deleted from here.
const isDeletable = (entry: HookEntry) => !entry.plugin_id;

/** Convert a freeform display name into a machine-name slug. */
function toMachineName(raw: string): string {
  return raw
    .toLowerCase()
    .replace(/[^a-z0-9-]/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^-+|-+$/g, "");
}

function buildEditorFromHook(id: string, hook: Hook): EditorState {
  const handler = hook.handler;
  let command = "";
  let interpreter = "bash";
  let script = "";
  let scriptPath = "";
  if (handler.kind === "command") {
    command = handler.command;
  } else if (handler.kind === "script") {
    interpreter = handler.interpreter;
    script = handler.script;
  } else if (handler.kind === "path") {
    scriptPath = handler.path;
    interpreter = handler.interpreter ?? "";
  }
  return {
    name: hook.name,
    agent: hook.agent,
    event: hook.event,
    matcher: hook.matcher ?? "",
    handlerKind: handler.kind,
    command,
    interpreter,
    script,
    scriptPath,
    timeoutSec: hook.timeout_sec != null ? String(hook.timeout_sec) : "",
    // Keep `id` referenced so editing the same hook re-loads the same slug.
    // Not stored here — handled by the parent component.
    ...({} as Partial<{ _id: string }>),
    _id: id,
  } as EditorState & { _id: string };
}

function buildPayloadFromEditor(state: EditorState): {
  name: string;
  agent: string;
  event: string;
  matcher: string | null;
  handler: HookHandler;
  timeoutSec: number | null;
} {
  const trimmedMatcher = state.matcher.trim();
  const matcher = trimmedMatcher.length > 0 ? trimmedMatcher : null;

  let handler: HookHandler;
  if (state.handlerKind === "command") {
    handler = { kind: "command", command: state.command };
  } else if (state.handlerKind === "script") {
    handler = {
      kind: "script",
      interpreter: state.interpreter.trim() || "bash",
      script: state.script,
    };
  } else {
    handler = {
      kind: "path",
      path: state.scriptPath.trim(),
      interpreter:
        state.interpreter.trim().length > 0 ? state.interpreter.trim() : null,
    };
  }

  let timeoutSec: number | null = null;
  if (state.timeoutSec.trim().length > 0) {
    const parsed = Number(state.timeoutSec);
    if (Number.isFinite(parsed) && parsed > 0) {
      timeoutSec = Math.floor(parsed);
    }
  }

  return {
    name: state.name.trim(),
    agent: state.agent,
    event: state.event,
    matcher,
    handler,
    timeoutSec,
  };
}

// ── Component ─────────────────────────────────────────────────────────────

export default function Hooks() {
  const [hooks, setHooks] = useState<HookEntry[]>([]);
  const [agents, setAgents] = useState<AgentInfo[]>([]);
  const [recentRefresh, setRecentRefresh] = useState(0);
  const recentIds = useRecentlyAdded("hooks", recentRefresh);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [editor, setEditor] = useState<EditorState>(DEFAULT_EDITOR);
  const [editorMachineName, setEditorMachineName] = useState<string>("");
  const [isCreating, setIsCreating] = useState(false);
  const [isEditing, setIsEditing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [bulkDeleting, setBulkDeleting] = useState(false);
  const [bulkProgress, setBulkProgress] = useState<{ done: number; total: number } | null>(null);

  useEffect(() => {
    void loadHooks();
    void loadAgents();
  }, []);

  const hookCapableAgents = useMemo(
    () => agents.filter((a) => a.capabilities?.hooks),
    [agents],
  );

  const eventsByAgent = useMemo(
    () =>
      Object.fromEntries(
        agents.map((a) => [a.id, a.hook_events ?? []]),
      ) as Record<string, readonly string[]>,
    [agents],
  );

  const allowedEvents = useMemo(
    () => eventsByAgent[editor.agent] ?? [],
    [eventsByAgent, editor.agent],
  );

  async function loadHooks() {
    try {
      const result: HookEntry[] = await invoke("get_hooks");
      setHooks(result.sort((a, b) => a.id.localeCompare(b.id)));
      setError(null);
    } catch (err) {
      setError(`Failed to load hooks: ${err}`);
    }
  }

  async function loadAgents() {
    try {
      const parsed: AgentInfo[] = await invoke("list_agents");
      setAgents(parsed);
    } catch (err) {
      console.error("Failed to load agents", err);
    }
  }

  async function loadHook(id: string) {
    try {
      const raw: string = await invoke("read_hook", { machineName: id });
      const hook: Hook = JSON.parse(raw);
      const editorState = buildEditorFromHook(id, hook) as EditorState & {
        _id: string;
      };
      setSelectedId(id);
      setEditor(editorState);
      setEditorMachineName(id);
      setIsCreating(false);
      setIsEditing(false);
      setError(null);
    } catch (err) {
      setError(`Failed to read hook: ${err}`);
    }
  }

  function startCreate() {
    const defaultAgentId =
      hookCapableAgents[0]?.id ?? "claude";
    const defaultEvent = eventsByAgent[defaultAgentId]?.[0] ?? "";
    setSelectedId(null);
    setEditor({
      ...DEFAULT_EDITOR,
      agent: defaultAgentId,
      event: defaultEvent,
    });
    setEditorMachineName("");
    setIsCreating(true);
    setIsEditing(true);
    setError(null);
  }

  function closeDrawer() {
    setSelectedId(null);
    setEditor(DEFAULT_EDITOR);
    setEditorMachineName("");
    setIsCreating(false);
    setIsEditing(false);
    setError(null);
  }

  function cancelEdit() {
    setIsEditing(false);
    setError(null);
    if (isCreating) {
      closeDrawer();
    } else if (selectedId) {
      void loadHook(selectedId);
    }
  }

  async function handleSave() {
    const id = isCreating ? toMachineName(editorMachineName) : selectedId;
    if (!id) {
      setError("Provide a machine name (lowercase letters, digits, hyphens).");
      return;
    }
    const payload = buildPayloadFromEditor(editor);
    if (!payload.name) {
      setError("Display name is required.");
      return;
    }
    if (payload.handler.kind === "command" && !payload.handler.command.trim()) {
      setError("Command is required.");
      return;
    }
    if (payload.handler.kind === "script" && !payload.handler.script.trim()) {
      setError("Script body is required.");
      return;
    }
    if (payload.handler.kind === "path" && !payload.handler.path.trim()) {
      setError("Script file path is required.");
      return;
    }

    try {
      const isNew = isCreating;
      await invoke("save_hook", {
        machineName: id,
        name: payload.name,
        agent: payload.agent,
        event: payload.event,
        matcher: payload.matcher,
        handler: payload.handler,
        timeoutSec: payload.timeoutSec,
      });
      await loadHooks();
      setSelectedId(id);
      setIsCreating(false);
      setIsEditing(false);
      setError(null);
      await loadHook(id);
      if (isNew) {
        setRecentRefresh(prev => prev + 1);
      }
    } catch (err) {
      setError(`Failed to save hook: ${err}`);
    }
  }

  async function handleDelete(id: string, e: React.MouseEvent) {
    e.stopPropagation();
    const confirmed = await ask(`Delete hook "${id}"?`, {
      title: "Delete Hook",
      kind: "warning",
    });
    if (!confirmed) return;
    try {
      await invoke("delete_hook", { machineName: id });
      selection.deselect([id]);
      if (selectedId === id) closeDrawer();
      await loadHooks();
    } catch (err) {
      setError(`Failed to delete hook: ${err}`);
    }
  }

  async function handleBulkDelete() {
    const targets = hooks.filter(h => selection.selectedIds.has(h.id) && isDeletable(h));
    if (targets.length === 0) return;

    const preview = targets.slice(0, 10).map(t => `• ${t.name}`).join("\n");
    const overflow = targets.length > 10 ? `\n…and ${targets.length - 10} more.` : "";
    const message = `Delete ${targets.length} hook${targets.length === 1 ? "" : "s"}?\n\n${preview}${overflow}\n\nThis cannot be undone.`;
    const confirmed = await ask(message, { title: "Delete Hooks", kind: "warning" });
    if (!confirmed) return;

    setBulkDeleting(true);
    setBulkProgress({ done: 0, total: targets.length });
    const failed: { id: string; error: string }[] = [];
    for (let i = 0; i < targets.length; i++) {
      const id = targets[i]!.id;
      try {
        await invoke("delete_hook", { machineName: id });
      } catch (err: any) {
        failed.push({ id, error: String(err) });
      }
      setBulkProgress({ done: i + 1, total: targets.length });
    }

    if (selectedId && targets.some(t => t.id === selectedId)) {
      closeDrawer();
    }

    await loadHooks();
    selection.clearSelection();
    setBulkDeleting(false);
    setBulkProgress(null);
    if (failed.length > 0) {
      const detail = failed.slice(0, 5).map(f => `${f.id}: ${f.error}`).join("\n");
      const more = failed.length > 5 ? `\n…and ${failed.length - 5} more.` : "";
      setError(`Failed to delete ${failed.length} hook${failed.length === 1 ? "" : "s"}:\n${detail}${more}`);
    } else {
      setError(null);
    }
  }

  const selectedEntry = hooks.find((h) => h.id === selectedId) ?? null;
  const isPluginOwned = !!selectedEntry?.plugin_id;

  const searchLower = search.trim().toLowerCase();
  const filteredHooks = hooks.filter(h =>
    !searchLower
    || h.name.toLowerCase().includes(searchLower)
    || h.agent.toLowerCase().includes(searchLower)
    || h.event.toLowerCase().includes(searchLower)
  );

  const selection = useBulkSelection(filteredHooks, h => h.id, isDeletable);
  const drawerOpen = isCreating || !!selectedEntry;

  const renderTableRow = (entry: HookEntry) => {
    const isRowSelected = selection.isSelected(entry.id);
    const isFocused = selectedId === entry.id && !isCreating;
    const deletable = isDeletable(entry);
    return (
      <tr
        key={entry.id}
        onClick={() => void loadHook(entry.id)}
        className={`group cursor-pointer border-b border-border-strong/20 last:border-b-0 transition-colors ${UI2_ROW} ${
          isFocused ? `bg-bg-sidebar/60 ${UI2_ROW_ON}` : `hover:bg-bg-input/70 ${UI2_ROW_OFF}`
        }`}
      >
        <td className="px-3 py-2 w-9" onClick={(e) => e.stopPropagation()}>
          {deletable ? (
            <input
              type="checkbox"
              checked={isRowSelected}
              onChange={() => selection.toggleSelected(entry.id)}
              aria-label={`Select ${entry.name}`}
              className="cursor-pointer accent-brand"
            />
          ) : (
            <LockCell tooltip={`Provided by plugin ${entry.plugin_id} — cannot be deleted.`} />
          )}
        </td>
        <td className="px-3 py-2 w-11">
          <div className={`w-8 h-8 rounded-md bg-icon-skill/15 flex items-center justify-center flex-shrink-0 ${UI2_ROW_ICON}`}>
            <Webhook size={15} className="text-icon-skill" />
          </div>
        </td>
        <td className="px-3 py-2 min-w-0">
          <div className="flex items-center gap-2 min-w-0">
            <div className="min-w-0">
              <div className="text-[13px] font-medium text-text-base truncate">{entry.name}</div>
              <div className={`text-[11px] text-text-muted truncate mt-0.5 ${UI2_QUIET}`}>{entry.agent} · {entry.event}</div>
            </div>
            {recentIds.has(entry.id) && (
              <span className={`shrink-0 px-1.5 py-0.5 rounded bg-brand/15 text-brand text-[9px] font-semibold uppercase tracking-wider ${UI2_NEW_MARK}`}>New</span>
            )}
          </div>
        </td>
        <td className="px-3 py-2 w-16 text-right" onClick={(e) => e.stopPropagation()}>
          {deletable ? (
            <button
              onClick={(e) => void handleDelete(entry.id, e)}
              className="opacity-0 group-hover:opacity-100 p-1 text-text-muted hover:text-danger rounded transition-all"
              title="Delete hook"
            >
              <X size={13} />
            </button>
          ) : null}
        </td>
      </tr>
    );
  };

  return (
    <div className="flex h-full w-full flex-col bg-bg-base">

      {/* ── Top Toolbar ──────────────────────────────────────────────────── */}
      <div className={`shrink-0 border-b border-border-strong/40 bg-bg-input/40 ${UI2_TOOLBAR}`}>
        <div className={`flex items-center justify-between px-4 pt-3 pb-2 gap-3 ${UI2_TOOLBAR_ROW}`}>
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PAGE_TITLE}`}>
            Hooks
          </span>

          <div className="flex items-center gap-2 shrink-0">
            <div className="relative">
              <Search size={12} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" />
              <input
                type="text"
                placeholder="Search hooks…"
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
              title="New Hook"
            >
              <Plus size={12} /> New Hook
            </button>
          </div>
        </div>

        {/* Selection action bar — appears whenever anything is selected */}
        {selection.totalSelected > 0 && (
          <div className="flex items-center justify-between px-4 py-2 border-t border-border-strong/30 bg-brand/5">
            <span className="text-[12px] text-text-base">
              {selection.totalSelected} hook{selection.totalSelected === 1 ? "" : "s"} selected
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
                onClick={() => void handleBulkDelete()}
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
        <div className="border-b border-red-300/80 bg-red-50 p-3 text-[13px] text-red-950 flex items-center justify-between shrink-0">
          <div className="whitespace-pre-wrap">{error}</div>
          <button
            onClick={() => setError(null)}
            className="text-red-900/70 hover:text-red-950 transition-colors"
          >
            <X size={14} />
          </button>
        </div>
      )}

      {/* ── Table ────────────────────────────────────────────────────────── */}
      <AssetTable
        items={filteredHooks}
        getId={h => h.id}
        isEmpty={hooks.length === 0}
        emptyState={
          <>
            <div className={`w-14 h-14 mx-auto mb-5 rounded-2xl bg-icon-skill/12 border border-icon-skill/20 flex items-center justify-center ${UI2_EMPTY_ICON}`}>
              <Webhook size={22} className="text-icon-skill" strokeWidth={1.5} />
            </div>
            <h2 className="text-[15px] font-medium text-text-base mb-2">No hooks yet</h2>
            <p className="text-[13px] text-text-muted leading-relaxed max-w-xs mb-6">
              Hooks run shell commands or scripts on agent lifecycle events. Create one to react to session starts, tool use, prompt submission, and more.
            </p>
            <button
              onClick={startCreate}
              className="flex items-center gap-2 px-4 py-2 bg-brand hover:bg-brand-hover text-white rounded-lg text-[13px] font-medium transition-colors"
            >
              <Plus size={14} /> New Hook
            </button>
          </>
        }
        noMatchState={
          <p className="text-[13px] text-text-muted">
            {searchLower ? `No hooks match "${search}".` : "No hooks yet."}
          </p>
        }
        columns={[
          { key: "icon", header: "", className: "w-11" },
          { key: "name", header: "Name" },
          { key: "actions", header: "", className: "w-16" },
        ]}
        renderRow={renderTableRow}
        selection={{
          allSelected: selection.allSelected,
          someSelected: selection.someSelected,
          disabled: selection.deletableItems.length === 0,
          onToggleAll: selection.toggleSelectAllVisible,
          ariaLabel: "Select all visible deletable hooks",
        }}
        recentIds={recentIds}
      />

      {/* ── Drawer ───────────────────────────────────────────────────────── */}
      <AssetDrawer open={drawerOpen} onClose={closeDrawer} isEditing={isEditing} closeButtonTopClassName="top-4">
        <div className={`min-h-[44px] pl-5 pr-10 py-2 border-b border-border-strong/40 flex items-center justify-between bg-bg-base/30 shrink-0 ${UI2_DRAWER_HEADER}`}>
          <div className="flex items-center gap-3 min-w-0">
            <div className="w-8 h-8 rounded-md bg-icon-skill/15 flex items-center justify-center flex-shrink-0 ui2:hidden">
              <Webhook size={15} className="text-icon-skill" />
            </div>
            <div className="min-w-0">
              <div className={`text-[15px] font-semibold text-text-base truncate ${UI2_DRAWER_TITLE}`}>
                {isCreating ? "New hook" : selectedEntry?.name}
              </div>
              <div className="text-[11px] text-text-muted">
                {isCreating
                  ? "Define the event and handler"
                  : `${selectedEntry?.agent} · ${selectedEntry?.event}`}
              </div>
            </div>
          </div>
          <div className="flex items-center gap-2">
            {!isEditing && !isPluginOwned && (
              <button
                onClick={() => setIsEditing(true)}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-border-strong/50 text-[12px] text-text-base hover:bg-bg-sidebar transition-colors ${UI2_BUTTON}`}
              >
                <Edit2 size={12} /> Edit
              </button>
            )}
            {isEditing && (
              <>
                <button
                  onClick={cancelEdit}
                  className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-border-strong/50 text-[12px] text-text-muted hover:text-text-base hover:bg-bg-sidebar transition-colors ${UI2_QUIET_BUTTON}`}
                >
                  <X size={12} /> Cancel
                </button>
                <button
                  onClick={() => void handleSave()}
                  className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-brand text-white text-[12px] hover:bg-brand-hover transition-colors ${UI2_PRIMARY_BUTTON}`}
                >
                  <Check size={12} /> Save
                </button>
              </>
            )}
          </div>
        </div>

        <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar p-6 space-y-5">
          {isPluginOwned && (
            <div className={`rounded-lg border border-border-strong/40 bg-bg-input px-4 py-3 text-[12px] text-text-muted ${UI2_BOX}`}>
              This hook is provided by a plugin and cannot be edited from
              here. Remove it by uninstalling the owning plugin.
            </div>
          )}

          {/* Display name */}
          <Field label="Display name" required>
            <input
              type="text"
              value={editor.name}
              onChange={(e) =>
                setEditor((prev) => ({ ...prev, name: e.target.value }))
              }
              readOnly={!isEditing}
              placeholder="e.g. Log session start"
              className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 focus:border-brand transition-colors ${UI2_FIELD}`}
            />
          </Field>

          {/* Machine name (creation only) */}
          {isCreating && (
            <Field label="Machine name" required>
              <input
                type="text"
                value={editorMachineName}
                onChange={(e) =>
                  setEditorMachineName(toMachineName(e.target.value))
                }
                placeholder="log-session-start"
                className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 focus:border-brand font-mono transition-colors ${UI2_FIELD}`}
              />
              <p className="mt-1 text-[11px] text-text-muted">
                Lowercase letters, digits and hyphens. Cannot be changed
                later.
              </p>
            </Field>
          )}

          {/* Target agent */}
          <Field label="Target agent" required>
            <Dropdown
              value={editor.agent}
              disabled={!isEditing}
              onChange={(value) => {
                const events = eventsByAgent[value] ?? [];
                setEditor((prev) => ({
                  ...prev,
                  agent: value,
                  event: events.includes(prev.event)
                    ? prev.event
                    : events[0] ?? prev.event,
                }));
              }}
              options={hookCapableAgents.map((a) => ({
                value: a.id,
                label: a.label,
              }))}
              ariaLabel="Target agent"
            />
          </Field>

          {/* Event */}
          <Field label="Event" required>
            <Dropdown
              value={editor.event}
              disabled={!isEditing}
              onChange={(value) =>
                setEditor((prev) => ({ ...prev, event: value }))
              }
              options={allowedEvents.map((e) => ({
                value: e,
                label: e,
              }))}
              ariaLabel="Event"
            />
          </Field>

          {/* Matcher (optional) */}
          <Field label="Matcher (optional)">
            <input
              type="text"
              value={editor.matcher}
              onChange={(e) =>
                setEditor((prev) => ({ ...prev, matcher: e.target.value }))
              }
              readOnly={!isEditing}
              placeholder='e.g. Bash or "Bash|Edit" for PreToolUse'
              className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 focus:border-brand font-mono transition-colors ${UI2_FIELD}`}
            />
            <p className="mt-1 text-[11px] text-text-muted">
              Only used by events that support filtering (e.g.
              PreToolUse/PostToolUse).
            </p>
          </Field>

          {/* Handler kind */}
          <Field label="Handler" required>
            <div className="inline-flex rounded-md border border-border-strong/40 overflow-hidden ui2:rounded-lg ui2:border-line">
              {(
                [
                  { kind: "command", label: "Inline command" },
                  { kind: "script", label: "Inline script" },
                  { kind: "path", label: "Script file" },
                ] as const
              ).map(({ kind, label }) => {
                const active = editor.handlerKind === kind;
                return (
                  <button
                    key={kind}
                    type="button"
                    disabled={!isEditing}
                    onClick={() =>
                      setEditor((prev) => ({ ...prev, handlerKind: kind }))
                    }
                    className={`px-3 py-1.5 text-[12px] transition-colors ${
                      active
                        ? "bg-brand text-white ui2:bg-selected ui2:text-text-base"
                        : "bg-bg-sidebar text-text-muted hover:text-text-base ui2:bg-transparent"
                    } ${!isEditing ? "opacity-70 cursor-default ui2:opacity-100" : ""}`}
                  >
                    {label}
                  </button>
                );
              })}
            </div>
            <p className="mt-1.5 text-[11px] text-text-muted">
              {editor.handlerKind === "command" &&
                "Run a single shell snippet directly."}
              {editor.handlerKind === "script" &&
                "Write a script body here — Automatic writes it to .claude/hooks/ (or the agent's equivalent) and the hook references that file."}
              {editor.handlerKind === "path" &&
                "Point at a script file you already have on disk. Automatic does not write or own the file. You can use placeholders like ${CLAUDE_PROJECT_DIR}."}
            </p>
          </Field>

          {/* Handler body */}
          {editor.handlerKind === "command" && (
            <Field label="Command" required>
              <textarea
                value={editor.command}
                onChange={(e) =>
                  setEditor((prev) => ({ ...prev, command: e.target.value }))
                }
                readOnly={!isEditing}
                rows={3}
                placeholder='echo "session $CLAUDE_SESSION_ID started"'
                className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 font-mono leading-relaxed resize-y focus:border-brand transition-colors ${UI2_FIELD}`}
              />
            </Field>
          )}
          {editor.handlerKind === "script" && (
            <>
              <Field label="Interpreter" required>
                <input
                  type="text"
                  value={editor.interpreter}
                  onChange={(e) =>
                    setEditor((prev) => ({
                      ...prev,
                      interpreter: e.target.value,
                    }))
                  }
                  readOnly={!isEditing}
                  placeholder="bash"
                  className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 font-mono focus:border-brand transition-colors ${UI2_FIELD}`}
                />
                <p className="mt-1 text-[11px] text-text-muted">
                  Used to generate the shebang line on disk if your script
                  doesn't already have one.
                </p>
              </Field>
              <Field label="Script" required>
                <LineNumberedTextarea
                  value={editor.script}
                  onChange={(value) =>
                    isEditing
                      ? setEditor((prev) => ({ ...prev, script: value }))
                      : undefined
                  }
                  className="h-64"
                />
              </Field>
            </>
          )}
          {editor.handlerKind === "path" && (
            <>
              <Field label="Script file path" required>
                <input
                  type="text"
                  value={editor.scriptPath}
                  onChange={(e) =>
                    setEditor((prev) => ({
                      ...prev,
                      scriptPath: e.target.value,
                    }))
                  }
                  readOnly={!isEditing}
                  placeholder="${CLAUDE_PROJECT_DIR}/scripts/log-session.sh"
                  className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 font-mono focus:border-brand transition-colors ${UI2_FIELD}`}
                />
                <p className="mt-1 text-[11px] text-text-muted">
                  Absolute path, or a vendor placeholder like
                  <code className="px-1">${"{CLAUDE_PROJECT_DIR}"}</code>.
                  The file must be executable.
                </p>
              </Field>
              <Field label="Interpreter (optional)">
                <input
                  type="text"
                  value={editor.interpreter}
                  onChange={(e) =>
                    setEditor((prev) => ({
                      ...prev,
                      interpreter: e.target.value,
                    }))
                  }
                  readOnly={!isEditing}
                  placeholder="leave blank to use the file's shebang"
                  className={`w-full px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 font-mono focus:border-brand transition-colors ${UI2_FIELD}`}
                />
              </Field>
            </>
          )}

          {/* Timeout */}
          <Field label="Timeout (seconds, optional)">
            <input
              type="number"
              min={1}
              value={editor.timeoutSec}
              onChange={(e) =>
                setEditor((prev) => ({
                  ...prev,
                  timeoutSec: e.target.value,
                }))
              }
              readOnly={!isEditing}
              placeholder="60"
              className={`w-32 px-3 py-2 rounded-md bg-bg-sidebar border border-border-strong/40 outline-none text-[13px] text-text-base placeholder-text-muted/40 focus:border-brand transition-colors ${UI2_FIELD}`}
            />
          </Field>
        </div>
      </AssetDrawer>
    </div>
  );
}

// ── Small reusable controls ────────────────────────────────────────────────

function Field({
  label,
  required,
  children,
}: {
  label: string;
  required?: boolean;
  children: React.ReactNode;
}) {
  return (
    <div>
      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-1.5 ${UI2_HEADING}`}>
        {label}
        {required && <span className="text-red-400 ml-0.5 ui2:text-danger-text">*</span>}
      </label>
      {children}
    </div>
  );
}

function Dropdown({
  value,
  options,
  onChange,
  disabled,
  ariaLabel,
}: {
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
  disabled?: boolean;
  ariaLabel: string;
}) {
  return (
    <div className="relative">
      <ChoiceSelect
        value={value}
        disabled={disabled}
        onChange={onChange}
        options={options.length === 0 ? [{ value, label: value }] : options}
        label={ariaLabel}
        selectClassName="w-full appearance-none text-[12px] text-text-base bg-bg-input border border-border-strong/50 rounded-md px-2.5 pr-7 py-2 focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 transition-colors disabled:opacity-70"
        adornment={
          <ChevronDown
            size={12}
            className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2 text-text-muted"
          />
        }
      />
    </div>
  );
}
