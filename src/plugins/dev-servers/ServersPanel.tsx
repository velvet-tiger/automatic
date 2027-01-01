import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  ExternalLink,
  Loader2,
  MessageSquareShare,
  Pencil,
  Play,
  Plus,
  Server as ServerIcon,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { openExternalUrl } from "../../lib/externalLinks";
import { terminalChatMessage } from "../../lib/terminal";
import {
  formatServerUrlLabel,
  PACKAGE_MANAGERS,
  applyDetectedPackageManager,
  describeServerCommand,
  describeServerDetails,
  packageManagerBadge,
  packageManagerLabel,
  scriptFieldExample,
  scriptFieldHint,
  scriptFieldLabel,
  scriptRequiredMessage,
  serverDisplayName,
  suggestedServerName,
  suggestionSource,
  type DevServerStatus,
  type LogLine,
  type PackageManager,
  type ScriptSuggestion,
  type ServerConfig,
} from "./types";

const STATUS_POLL_MS = 2000;
const LOG_POLL_MS = 1500;

/** True while the user has text selected in an open server log. */
function isLogTextSelected(): boolean {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed) return false;
  return selection.anchorNode?.parentElement?.closest("[data-server-log]") != null;
}

const RUNNER_OPTIONS = PACKAGE_MANAGERS.map((pm) => ({ value: pm, label: packageManagerLabel(pm) }));

interface ServersPanelProps {
  /** The project's local_key. */
  projectKey: string;
  projectDirectory: string;
  /**
   * Puts a server's output in a new agent session's message box, for the
   * user to review and send. Unset hides "Send to agent", such as while
   * agents are off.
   */
  onSendToAgent?: (message: string) => void;
  /** The id of a server to expand and scroll to, once. */
  initialServerId?: string | null;
  /** Called when that server is shown, so it is not shown again. */
  onInitialServerConsumed?: () => void;
}

interface FormState {
  id: string;
  name: string;
  packageManager: PackageManager;
  /** The user picked the runner, or it was saved. Detection must then leave it alone. */
  userChoseRunner: boolean;
  script: string;
  /**
   * The script text that came, or may have come, from the project's files.
   * It must not reach the shell line of a custom command.
   */
  suggestedScript: string | null;
  subdirectory: string;
  port: string;
}

const EMPTY_FORM: FormState = {
  id: "",
  name: "",
  packageManager: "npm",
  userChoseRunner: false,
  script: "",
  suggestedScript: null,
  subdirectory: "",
  port: "",
};

/** The runner a folder's files point to, or null when none do. */
function detectRunner(projectDir: string, subdirectory: string): Promise<PackageManager | null> {
  return invoke<PackageManager | null>("detect_dev_server_package_manager", {
    projectDir,
    subdirectory: subdirectory || undefined,
  });
}

/** What `packageManager` can start in a folder. Empty when its file is missing or cannot be read. */
async function listSuggestions(
  projectDir: string,
  subdirectory: string,
  packageManager: PackageManager
): Promise<ScriptSuggestion[]> {
  try {
    return await invoke<ScriptSuggestion[]>("list_dev_server_scripts", {
      projectDir,
      subdirectory: subdirectory || undefined,
      packageManager,
    });
  } catch (err) {
    // Suggestions are optional: the user can still type the value.
    console.warn(`No ${packageManager} suggestions:`, err);
    return [];
  }
}

function statusFor(statuses: DevServerStatus[], id: string): DevServerStatus | undefined {
  return statuses.find((s) => s.id === id);
}

export default function ServersPanel({
  projectKey,
  projectDirectory,
  onSendToAgent,
  initialServerId = null,
  onInitialServerConsumed,
}: ServersPanelProps) {
  const [configs, setConfigs] = useState<ServerConfig[]>([]);
  const [statuses, setStatuses] = useState<DevServerStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyIds, setBusyIds] = useState<Set<string>>(new Set());
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [logLines, setLogLines] = useState<LogLine[]>([]);
  const [form, setForm] = useState<FormState | null>(null);
  const [detectedScripts, setDetectedScripts] = useState<ScriptSuggestion[]>([]);
  const [formError, setFormError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // Counts the form's suggestion requests, so a late answer to an earlier
  // one can be told apart and dropped.
  const suggestionRequest = useRef(0);

  // Quick-add suggestions shown in the empty state, detected from the
  // project root's files. Only relevant while no servers are
  // configured yet — once one exists, the suggestions are no longer shown.
  const [suggestedScripts, setSuggestedScripts] = useState<ScriptSuggestion[]>([]);
  const [suggestedPackageManager, setSuggestedPackageManager] = useState<PackageManager>("npm");
  const [addingScript, setAddingScript] = useState<string | null>(null);

  const setBusy = (id: string, busy: boolean) => {
    setBusyIds((prev) => {
      const next = new Set(prev);
      if (busy) next.add(id);
      else next.delete(id);
      return next;
    });
  };

  const loadConfigs = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const result = await invoke<ServerConfig[]>("list_dev_server_configs", { project: projectKey });
      setConfigs(result);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, [projectKey]);

  const refreshStatuses = useCallback(async () => {
    try {
      const result = await invoke<DevServerStatus[]>("list_dev_server_statuses", { project: projectKey });
      setStatuses(result);
    } catch (err) {
      console.error("Failed to refresh dev server statuses:", err);
    }
  }, [projectKey]);

  useEffect(() => {
    void loadConfigs();
    void refreshStatuses();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectKey]);

  useEffect(() => {
    const interval = setInterval(() => void refreshStatuses(), STATUS_POLL_MS);
    return () => clearInterval(interval);
  }, [refreshStatuses]);

  // Waits until the list holds the server, as the list loads after the panel opens.
  useEffect(() => {
    if (initialServerId === null || loading) return;
    const index = configs.findIndex((config) => config.id === initialServerId);
    if (index === -1) return;
    setExpandedId(initialServerId);
    listRef.current?.children[index]?.scrollIntoView({ block: "start" });
    onInitialServerConsumed?.();
  }, [initialServerId, loading, configs, onInitialServerConsumed]);

  useEffect(() => {
    if (!expandedId) {
      setLogLines([]);
      return;
    }
    let cancelled = false;
    const load = async () => {
      try {
        const lines = await invoke<LogLine[]>("get_dev_server_log", { id: expandedId });
        // New lines would scroll the log, or shift the text under the
        // selection once old lines drop off, so wait until it is cleared.
        if (!cancelled && !isLogTextSelected()) setLogLines(lines);
      } catch (err) {
        console.error("Failed to load dev server log:", err);
      }
    };
    void load();
    const interval = setInterval(load, LOG_POLL_MS);
    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [expandedId]);

  useEffect(() => {
    if (loading || configs.length > 0) {
      setSuggestedScripts([]);
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        const pm = await detectRunner(projectDirectory, "");
        const scripts = pm ? await listSuggestions(projectDirectory, "", pm) : [];
        if (cancelled) return;
        if (pm) setSuggestedPackageManager(pm);
        setSuggestedScripts(scripts);
      } catch {
        if (!cancelled) setSuggestedScripts([]);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [loading, configs.length, projectDirectory]);

  const handleQuickAdd = async (script: ScriptSuggestion) => {
    setAddingScript(script.name);
    setError(null);
    try {
      const payload: ServerConfig = {
        id: "",
        name: suggestedServerName(suggestedPackageManager, script.name),
        package_manager: suggestedPackageManager,
        script: script.name,
        subdirectory: "",
        port: null,
        created_at: "",
      };
      await invoke("save_dev_server_config", { project: projectKey, config: payload });
      await loadConfigs();
    } catch (err) {
      setError(String(err));
    } finally {
      setAddingScript(null);
    }
  };

  const handleStart = async (config: ServerConfig) => {
    setBusy(config.id, true);
    setError(null);
    try {
      await invoke("start_dev_server", { project: projectKey, id: config.id });
      await refreshStatuses();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(config.id, false);
    }
  };

  const handleStop = async (config: ServerConfig) => {
    setBusy(config.id, true);
    setError(null);
    try {
      await invoke("stop_dev_server", { id: config.id });
      await refreshStatuses();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(config.id, false);
    }
  };

  const handleDelete = async (config: ServerConfig) => {
    const confirmed = await ask(`Delete "${serverDisplayName(config)}"? This cannot be undone.`, {
      title: "Delete server",
      kind: "warning",
    });
    if (!confirmed) return;

    setBusy(config.id, true);
    setError(null);
    try {
      await invoke("delete_dev_server_config", { project: projectKey, id: config.id });
      if (expandedId === config.id) setExpandedId(null);
      await loadConfigs();
      await refreshStatuses();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(config.id, false);
    }
  };

  /**
   * Refresh the form's suggestions for its runner and folder, first
   * detecting the runner if the user has not chosen one. The old suggestions
   * stay until the new ones arrive, so a click that also leaves the
   * subdirectory field does not have its target move away.
   */
  const refreshSuggestions = useCallback(
    async ({ packageManager, userChoseRunner, subdirectory }: FormState) => {
      const request = ++suggestionRequest.current;
      const isStale = () => request !== suggestionRequest.current;
      const folder = subdirectory.trim();
      let runner = packageManager;
      if (!userChoseRunner) {
        try {
          runner = applyDetectedPackageManager(runner, await detectRunner(projectDirectory, folder), userChoseRunner);
        } catch (err) {
          console.warn("Failed to detect how the project runs:", err);
        }
        if (isStale()) return;
        setForm((prev) => (prev ? { ...prev, packageManager: runner } : prev));
      }
      const scripts = await listSuggestions(projectDirectory, folder, runner);
      if (!isStale()) setDetectedScripts(scripts);
    },
    [projectDirectory]
  );

  /** Hand `config`'s captured output to the agent, with the command and the folder it ran in. */
  const sendLog = (config: ServerConfig, send: (message: string) => void) => {
    send(
      terminalChatMessage({
        cwd: config.subdirectory ? `${projectDirectory}/${config.subdirectory}` : projectDirectory,
        command: describeServerCommand(config),
        text: logLines.map((line) => line.text).join("\n"),
      })
    );
  };

  const openCreateForm = () => {
    setFormError(null);
    setForm({ ...EMPTY_FORM });
    setDetectedScripts([]);
    void refreshSuggestions(EMPTY_FORM);
  };

  const openEditForm = (config: ServerConfig) => {
    setFormError(null);
    const saved: FormState = {
      id: config.id,
      name: config.name,
      packageManager: config.package_manager,
      userChoseRunner: true,
      script: config.script,
      // A saved server does not record whether its script was typed or picked.
      suggestedScript: config.package_manager === "command" ? null : config.script,
      subdirectory: config.subdirectory,
      port: config.port ? String(config.port) : "",
    };
    setForm(saved);
    setDetectedScripts([]);
    void refreshSuggestions(saved);
  };

  const closeForm = () => {
    suggestionRequest.current += 1;
    setForm(null);
    setFormError(null);
  };

  const handleSubdirectoryBlur = () => {
    if (form) void refreshSuggestions(form);
  };

  const handleRunnerChange = (packageManager: PackageManager) => {
    if (!form) return;
    const next: FormState = { ...form, packageManager, userChoseRunner: true };
    if (packageManager === "command" && form.script.trim() === form.suggestedScript?.trim()) {
      next.script = "";
    }
    setForm(next);
    setDetectedScripts([]);
    void refreshSuggestions(next);
  };

  const handleSave = async () => {
    if (!form) return;
    // A blank name is saved as empty, so the server is shown by its
    // command line (see serverDisplayName).
    const name = form.name.trim();
    const script = form.script.trim();
    if (!script) {
      setFormError(scriptRequiredMessage(form.packageManager));
      return;
    }
    let port: number | null = null;
    if (form.port.trim()) {
      const parsed = Number(form.port.trim());
      if (!Number.isInteger(parsed) || parsed <= 0 || parsed > 65535) {
        setFormError("Port must be a whole number between 1 and 65535.");
        return;
      }
      port = parsed;
    }

    setSaving(true);
    setFormError(null);
    try {
      const payload: ServerConfig = {
        id: form.id,
        name,
        package_manager: form.packageManager,
        script,
        subdirectory: form.subdirectory.trim(),
        port,
        created_at: "",
      };
      await invoke("save_dev_server_config", { project: projectKey, config: payload });
      closeForm();
      await loadConfigs();
    } catch (err) {
      setFormError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const rows = useMemo(
    () =>
      configs.map((config) => ({
        config,
        status: statusFor(statuses, config.id),
      })),
    [configs, statuses]
  );

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <div className="flex items-start justify-between gap-4 px-6 py-5 border-b border-border-strong/40 shrink-0">
        <div className="flex items-start gap-3">
          <div className="p-2.5 rounded-lg bg-brand/10 border border-brand/20 shrink-0">
            <ServerIcon size={18} className="text-brand" />
          </div>
          <div>
            <h2 className="text-[15px] font-semibold text-text-base">Servers</h2>
            <p className="text-[12px] text-text-muted mt-0.5 max-w-xl">
              Start, stop, and monitor dev servers for this project.
            </p>
          </div>
        </div>
        <button
          onClick={openCreateForm}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand text-white hover:bg-brand/90 transition-colors shrink-0"
        >
          <Plus size={13} />
          New Server
        </button>
      </div>

      {error && (
        <div className="mx-6 mt-4 flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-red-500/10 border border-red-500/20 text-red-400 text-[12px] shrink-0">
          <div className="flex items-center gap-2">
            <AlertCircle size={13} className="shrink-0" />
            <span>{error}</span>
          </div>
          <button onClick={() => setError(null)} className="text-red-400/70 hover:text-red-400">
            <X size={13} />
          </button>
        </div>
      )}

      <div className="flex-1 overflow-y-auto custom-scrollbar p-6">
        {loading ? (
          <div className="flex items-center justify-center py-16 text-text-muted text-[12px]">
            <Loader2 size={16} className="animate-spin mr-2" />
            Loading servers…
          </div>
        ) : rows.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-16 text-center">
            <ServerIcon size={24} className="text-text-muted mb-3" />
            <p className="text-[13px] text-text-base font-medium mb-1">No servers configured</p>
            <p className="text-[12px] text-text-muted max-w-sm">
              Add a server to run a package script, a make target or any other command for this project, and monitor its output here.
            </p>
            {suggestedScripts.length > 0 && (
              <div className="mt-5 w-full max-w-sm">
                <p className="text-[11px] text-text-muted mb-2">
                  Detected in {suggestionSource(suggestedPackageManager)}. Add as a server:
                </p>
                <div className="flex flex-wrap justify-center gap-1.5">
                  {suggestedScripts.map((s) => (
                    <button
                      key={s.name}
                      onClick={() => void handleQuickAdd(s)}
                      disabled={addingScript !== null}
                      title={s.command}
                      className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[11px] border border-border-strong/50 bg-bg-input text-text-base hover:border-brand/50 hover:text-brand transition-colors disabled:opacity-50 disabled:pointer-events-none"
                    >
                      {addingScript === s.name ? (
                        <Loader2 size={11} className="animate-spin" />
                      ) : (
                        <Plus size={11} />
                      )}
                      {s.name}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        ) : (
          <div ref={listRef} className="space-y-2">
            {rows.map(({ config, status }) => (
              <ServerRow
                key={config.id}
                config={config}
                status={status}
                busy={busyIds.has(config.id)}
                expanded={expandedId === config.id}
                logLines={expandedId === config.id ? logLines : []}
                onToggleExpand={() => setExpandedId((prev) => (prev === config.id ? null : config.id))}
                onStart={() => handleStart(config)}
                onStop={() => handleStop(config)}
                onEdit={() => openEditForm(config)}
                onDelete={() => handleDelete(config)}
                onSendToAgent={onSendToAgent && (() => sendLog(config, onSendToAgent))}
              />
            ))}
          </div>
        )}
      </div>

      {form && (
        <ServerFormDialog
          form={form}
          setForm={setForm}
          detectedScripts={detectedScripts}
          error={formError}
          saving={saving}
          isEditing={!!form.id}
          onRunnerChange={handleRunnerChange}
          onSubdirectoryBlur={handleSubdirectoryBlur}
          onCancel={closeForm}
          onSave={handleSave}
        />
      )}
    </div>
  );
}

// ── Server row ──────────────────────────────────────────────────────────────

interface ServerRowProps {
  config: ServerConfig;
  status?: DevServerStatus;
  busy: boolean;
  expanded: boolean;
  logLines: LogLine[];
  onToggleExpand: () => void;
  onStart: () => void;
  onStop: () => void;
  onEdit: () => void;
  onDelete: () => void;
  /** Hands the shown log to an agent. Unset hides the button. */
  onSendToAgent?: () => void;
}

// Pixel threshold from the bottom that still counts as "at the bottom" —
// covers sub-pixel rounding and lets a nearly-pinned view keep tracking.
const STICK_TO_BOTTOM_PX = 8;

function ServerRow({
  config,
  status,
  busy,
  expanded,
  logLines,
  onToggleExpand,
  onStart,
  onStop,
  onEdit,
  onDelete,
  onSendToAgent,
}: ServerRowProps) {
  const running = status?.running ?? false;
  const lastError = status?.last_error ?? null;
  // A watch-mode supervisor (tsx watch, nodemon, vite) keeps the process
  // tree alive after the real server dies, so `running` alone would show
  // green. The backend reports the crash line separately.
  const crashed = running && lastError !== null;
  const details = describeServerDetails(
    { ...config, name: serverDisplayName(config), checkout: status?.checkout },
    running ? status?.pid : null
  );
  const logScrollRef = useRef<HTMLDivElement>(null);
  const stickToBottomRef = useRef(true);
  const [copied, setCopied] = useState(false);

  const isAtBottom = useCallback((el: HTMLDivElement) => {
    return el.scrollHeight - el.scrollTop - el.clientHeight <= STICK_TO_BOTTOM_PX;
  }, []);

  // When the pane expands, snap to the bottom once so users see the tail
  // first; from then on, scroll position is user-controlled.
  useEffect(() => {
    if (!expanded) return;
    const el = logScrollRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    stickToBottomRef.current = true;
  }, [expanded]);

  // Only auto-scroll on new output if the user was already at the bottom.
  useEffect(() => {
    if (!expanded) return;
    const el = logScrollRef.current;
    if (!el) return;
    if (stickToBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [expanded, logLines]);

  const handleScroll = (e: React.UIEvent<HTMLDivElement>) => {
    stickToBottomRef.current = isAtBottom(e.currentTarget);
  };

  const handleCopy = async () => {
    const text = logLines.map((l) => l.text).join("\n");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch (err) {
      console.error("Failed to copy log:", err);
    }
  };

  return (
    <div className="rounded-lg border border-border-strong/40 bg-bg-input overflow-hidden">
      <div className="flex items-center gap-3 px-4 py-3">
        <button
          onClick={onToggleExpand}
          className="text-text-muted hover:text-text-base transition-colors shrink-0"
          aria-label={expanded ? "Collapse log" : "Expand log"}
        >
          {expanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
        </button>

        <span
          className={`w-2 h-2 rounded-full shrink-0 ${
            crashed ? "bg-warning" : running ? "bg-green-400" : "bg-text-muted/40"
          }`}
          aria-hidden="true"
        />

        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="text-[13px] font-medium text-text-base truncate">{serverDisplayName(config)}</span>
            <span className="text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-bg-sidebar text-text-muted shrink-0">
              {packageManagerBadge(config.package_manager)}
            </span>
          </div>
          {details && <p className="text-[11px] text-text-muted truncate mt-0.5">{details}</p>}
          {lastError && (
            <p className="text-[11px] text-warning truncate mt-0.5" title={lastError}>
              {lastError}
            </p>
          )}
        </div>

        <span
          className={`text-[11px] shrink-0 ${
            crashed ? "text-warning" : running ? "text-success" : "text-text-muted"
          }`}
        >
          {crashed ? "Crashed" : running ? "Running" : "Stopped"}
        </span>

        <div className="flex items-center gap-1 shrink-0">
          {busy ? (
            <div className="w-[26px] h-[26px] flex items-center justify-center text-text-muted">
              <Loader2 size={14} className="animate-spin" />
            </div>
          ) : running ? (
            <button
              onClick={onStop}
              className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors"
              title="Stop"
              aria-label="Stop server"
            >
              <Square size={13} />
            </button>
          ) : (
            <button
              onClick={onStart}
              className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-green-500/10 hover:text-green-400 transition-colors"
              title="Start"
              aria-label="Start server"
            >
              <Play size={13} />
            </button>
          )}
          <button
            onClick={onEdit}
            disabled={running}
            className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors disabled:opacity-30 disabled:pointer-events-none"
            title={running ? "Stop the server to edit it" : "Edit"}
            aria-label="Edit server"
          >
            <Pencil size={12} />
          </button>
          <button
            onClick={onDelete}
            disabled={running || busy}
            className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors disabled:opacity-30 disabled:pointer-events-none"
            title={running ? "Stop the server to delete it" : "Delete"}
            aria-label="Delete server"
          >
            <Trash2 size={12} />
          </button>
        </div>
      </div>

      {running && !crashed && (() => {
        const detected = status?.urls ?? [];
        const urls =
          detected.length > 0
            ? detected
            : config.port
              ? [`http://localhost:${config.port}`]
              : [];
        if (urls.length === 0) return null;
        return (
          <div className="border-t border-border-strong/40 bg-bg-base/40">
            {urls.map((url) => (
              <div
                key={url}
                className="flex items-center gap-3 px-4 py-2 border-b border-border-strong/20 last:border-b-0"
              >
                <button
                  onClick={() => void openExternalUrl(url)}
                  className="flex items-center gap-1.5 min-w-0 flex-1 text-left text-[12px] text-brand hover:underline"
                  title={`Open ${url}`}
                >
                  <ExternalLink size={11} className="shrink-0" />
                  <span className="truncate">{formatServerUrlLabel(url)}</span>
                </button>
                <button
                  onClick={onStop}
                  disabled={busy}
                  className="w-[24px] h-[24px] flex items-center justify-center rounded-md text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors shrink-0 disabled:opacity-40 disabled:pointer-events-none"
                  title="Stop server"
                  aria-label="Stop server"
                >
                  {busy ? <Loader2 size={12} className="animate-spin" /> : <Square size={12} />}
                </button>
              </div>
            ))}
          </div>
        );
      })()}

      {expanded && (
        <div className="border-t border-border-strong/40 bg-bg-base relative">
          <div className="absolute top-2 right-2 z-10 flex items-center gap-1.5">
            {onSendToAgent && (
              <button
                onClick={onSendToAgent}
                disabled={logLines.length === 0}
                className="flex items-center gap-1 px-2 py-1 rounded-md text-[11px] bg-bg-input/90 border border-border-strong/50 text-text-muted hover:text-text-base hover:border-brand/60 transition-colors disabled:opacity-40 disabled:pointer-events-none"
                title="Start a new session with this output in the message box. Nothing is sent until you send it."
                aria-label="Send to agent"
              >
                <MessageSquareShare size={11} />
                Send to agent
              </button>
            )}
            <button
              onClick={handleCopy}
              disabled={logLines.length === 0}
              className="flex items-center gap-1 px-2 py-1 rounded-md text-[11px] bg-bg-input/90 border border-border-strong/50 text-text-muted hover:text-text-base hover:border-brand/60 transition-colors disabled:opacity-40 disabled:pointer-events-none"
              title="Copy output"
              aria-label="Copy output"
            >
              {copied ? <Check size={11} /> : <Copy size={11} />}
              {copied ? "Copied" : "Copy"}
            </button>
          </div>
          <div
            ref={logScrollRef}
            onScroll={handleScroll}
            data-server-log
            // The app body is select-none, so the log opts back in.
            className="select-text max-h-64 overflow-y-auto custom-scrollbar px-4 py-3 font-mono text-[11px] leading-relaxed"
          >
            {logLines.length === 0 ? (
              <p className="text-text-muted">No output captured yet.</p>
            ) : (
              logLines.map((line, idx) => (
                <div
                  key={idx}
                  className={line.stream === "stderr" ? "text-red-400" : "text-text-base"}
                >
                  {line.text}
                </div>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  );
}

// ── Create / edit form ───────────────────────────────────────────────────────

interface ServerFormDialogProps {
  form: FormState;
  setForm: (updater: (prev: FormState | null) => FormState | null) => void;
  detectedScripts: ScriptSuggestion[];
  error: string | null;
  saving: boolean;
  isEditing: boolean;
  onRunnerChange: (packageManager: PackageManager) => void;
  onSubdirectoryBlur: () => void;
  onCancel: () => void;
  onSave: () => void;
}

function ServerFormDialog({
  form,
  setForm,
  detectedScripts,
  error,
  saving,
  isEditing,
  onRunnerChange,
  onSubdirectoryBlur,
  onCancel,
  onSave,
}: ServerFormDialogProps) {
  const update = (patch: Partial<FormState>) => setForm((prev) => (prev ? { ...prev, ...patch } : prev));
  const fieldHint = scriptFieldHint(form.packageManager);
  const example = scriptFieldExample(form.packageManager);
  // Show the command as the name placeholder, since a blank name defaults to it.
  const namePlaceholder = serverDisplayName({
    name: "",
    package_manager: form.packageManager,
    script: form.script.trim() || example,
  });

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 px-4">
      <div className="w-full max-w-md rounded-xl border border-border-strong/40 bg-bg-input shadow-xl">
        <div className="flex items-center justify-between px-5 py-4 border-b border-border-strong/40">
          <h3 className="text-[14px] font-semibold text-text-base">
            {isEditing ? "Edit Server" : "New Server"}
          </h3>
          <button onClick={onCancel} className="text-text-muted hover:text-text-base transition-colors">
            <X size={15} />
          </button>
        </div>

        <div className="px-5 py-4 space-y-3.5">
          {error && (
            <div className="px-3 py-2 rounded-md bg-red-500/10 border border-red-500/20 text-red-400 text-[12px]">
              {error}
            </div>
          )}

          <div>
            <label className="block text-[11px] font-medium text-text-muted mb-1">
              Name <span className="text-text-muted/60">(optional, defaults to the command)</span>
            </label>
            <input
              type="text"
              value={form.name}
              onChange={(e) => update({ name: e.target.value })}
              placeholder={namePlaceholder}
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="w-full text-[12px] text-text-base bg-bg-input border border-border-strong/50 rounded-md px-2.5 py-1.5 focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 transition-colors"
            />
          </div>

          <div>
            <label className="block text-[11px] font-medium text-text-muted mb-1">Run with</label>
            <FooterSelect
              size="field"
              label="Run with"
              overPage
              value={form.packageManager}
              options={RUNNER_OPTIONS}
              onChange={onRunnerChange}
              onRepick={() => onRunnerChange(form.packageManager)}
            />
          </div>

          <div>
            <label className="block text-[11px] font-medium text-text-muted mb-1">
              {scriptFieldLabel(form.packageManager)}
              {fieldHint && <span className="text-text-muted/60"> ({fieldHint})</span>}
            </label>
            <input
              type="text"
              value={form.script}
              onChange={(e) => update({ script: e.target.value })}
              placeholder={example}
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="w-full text-[12px] text-text-base bg-bg-input border border-border-strong/50 rounded-md px-2.5 py-1.5 focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 transition-colors"
            />
            {detectedScripts.length > 0 && (
              <div className="flex flex-wrap gap-1.5 mt-2">
                {detectedScripts.map((s) => (
                  <button
                    key={s.name}
                    type="button"
                    onClick={() => update({ script: s.name, suggestedScript: s.name })}
                    title={s.command}
                    className={`px-2 py-0.5 rounded text-[11px] border transition-colors ${
                      form.script === s.name
                        ? "bg-brand/15 border-brand/40 text-brand"
                        : "bg-bg-sidebar border-border-strong/40 text-text-muted hover:text-text-base"
                    }`}
                  >
                    {s.name}
                  </button>
                ))}
              </div>
            )}
          </div>

          <div>
            <label className="block text-[11px] font-medium text-text-muted mb-1">
              Subdirectory <span className="text-text-muted/60">(optional, for monorepos)</span>
            </label>
            <input
              type="text"
              value={form.subdirectory}
              onChange={(e) => update({ subdirectory: e.target.value })}
              onBlur={onSubdirectoryBlur}
              placeholder="apps/web"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="w-full text-[12px] text-text-base bg-bg-input border border-border-strong/50 rounded-md px-2.5 py-1.5 focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 transition-colors"
            />
          </div>

          <div>
            <label className="block text-[11px] font-medium text-text-muted mb-1">
              Port{" "}
              <span className="text-text-muted/60">
                (optional — fallback Open link, only used if a URL can't be detected from the server's output)
              </span>
            </label>
            <input
              type="text"
              inputMode="numeric"
              value={form.port}
              onChange={(e) => update({ port: e.target.value })}
              placeholder="5173"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="w-full text-[12px] text-text-base bg-bg-input border border-border-strong/50 rounded-md px-2.5 py-1.5 focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 transition-colors"
            />
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 px-5 py-4 border-t border-border-strong/40">
          <button
            onClick={onCancel}
            className="px-3 py-1.5 rounded-md text-[12px] font-medium text-text-muted hover:text-text-base hover:bg-bg-sidebar transition-colors"
          >
            Cancel
          </button>
          <button
            onClick={onSave}
            disabled={saving}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand text-white hover:bg-brand/90 transition-colors disabled:opacity-60"
          >
            {saving && <Loader2 size={12} className="animate-spin" />}
            Save
          </button>
        </div>
      </div>
    </div>
  );
}
