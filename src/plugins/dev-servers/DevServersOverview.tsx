import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, ArrowUpRight, ChevronDown, ExternalLink, Loader2, Play, Server as ServerIcon, Square, X } from "lucide-react";
import { openExternalUrl } from "../../lib/externalLinks";
import { loadProjectSummaries, projectLabelFor, projectLabels, rowProjectKey } from "../../lib/projectIdentity";
import { ChoiceSelect } from "../../components/ChoiceSelect";
import { ProjectNameLabel } from "../../components/ProjectNameLabel";
import type { ProjectSummary } from "../../pages/workspace/projects/types";
import { describeServerDetails, formatServerUrlLabel, packageManagerBadge, type DevServerStatus } from "./types";
import {
  SERVER_SORT_ORDERS,
  loadServerSortOrder,
  parseServerSortOrder,
  saveServerSortOrder,
  sortServerGroups,
  type ServerGroup,
  type ServerSortOrder,
} from "./sortServers";
import {
  UI2_BOX,
  UI2_PLAIN_PILL,
  UI2_QUIET,
  UI2_TEXT_ACTION,
  UI2_TITLE_ICON,
  UI2_TOOL_SCROLL,
  UI2_TOOL_TITLE,
} from "../../lib/ui2Classes";

const STATUS_POLL_MS = 3000;

interface DevServersOverviewProps {
  /** Opens a project's Servers area by local_key (or by name for an orphan status). */
  onNavigateToProject: (projectKey: string) => void;
}

/** Statuses grouped by project key (local_key, else the name). */
function groupByProject(statuses: DevServerStatus[]): Map<string, DevServerStatus[]> {
  const groups = new Map<string, DevServerStatus[]>();
  for (const status of statuses) {
    const key = rowProjectKey(status);
    const existing = groups.get(key);
    if (existing) existing.push(status);
    else groups.set(key, [status]);
  }
  return groups;
}

// A watch-mode supervisor keeps the tree alive after the real server dies,
// so `running` alone would show green. The backend reports the crash line.
function isCrashed(status: DevServerStatus): boolean {
  return status.running && Boolean(status.last_error);
}

export default function DevServersOverview({ onNavigateToProject }: DevServersOverviewProps) {
  const [statuses, setStatuses] = useState<DevServerStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyIds, setBusyIds] = useState<Set<string>>(new Set());
  // Every registered project, only to label duplicated names with their folder.
  const [projectSummaries, setProjectSummaries] = useState<ProjectSummary[]>([]);
  const labels = useMemo(() => projectLabels(projectSummaries), [projectSummaries]);
  const [sortOrder, setSortOrder] = useState<ServerSortOrder>(loadServerSortOrder);

  const selectSortOrder = (order: ServerSortOrder) => {
    setSortOrder(order);
    saveServerSortOrder(order);
  };

  const setBusy = (id: string, busy: boolean) => {
    setBusyIds((prev) => {
      const next = new Set(prev);
      if (busy) next.add(id);
      else next.delete(id);
      return next;
    });
  };

  const refresh = useCallback(async (showSpinner: boolean) => {
    if (showSpinner) setLoading(true);
    try {
      const result = await invoke<DevServerStatus[]>("list_dev_server_statuses", { project: undefined });
      setStatuses(result);
      setError(null);
    } catch (err) {
      setError(String(err));
    } finally {
      if (showSpinner) setLoading(false);
    }
  }, []);

  // Loaded once, outside the status poll: the project list rarely changes here.
  useEffect(() => {
    loadProjectSummaries()
      .then(setProjectSummaries)
      .catch((err: unknown) => {
        // Non-fatal: headings fall back to plain project names.
        console.error("Failed to load project summaries:", err);
      });
  }, []);

  useEffect(() => {
    void refresh(true);
    const interval = setInterval(() => void refresh(false), STATUS_POLL_MS);
    return () => clearInterval(interval);
  }, [refresh]);

  const handleStart = async (status: DevServerStatus) => {
    setBusy(status.id, true);
    try {
      await invoke("start_dev_server", { project: rowProjectKey(status), id: status.id });
      await refresh(false);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(status.id, false);
    }
  };

  const handleStop = async (status: DevServerStatus) => {
    setBusy(status.id, true);
    try {
      await invoke("stop_dev_server", { id: status.id });
      await refresh(false);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(status.id, false);
    }
  };

  const groups: ServerGroup[] = sortServerGroups(
    Array.from(groupByProject(statuses).entries()).map(([projectKey, servers]) => ({
      projectKey,
      label: projectLabelFor(labels, projectKey, servers[0]?.project).name,
      servers,
    })),
    sortOrder,
  );
  const runningCount = statuses.filter((s) => s.running).length;

  return (
    <div className={`flex-1 h-full overflow-y-auto custom-scrollbar p-8 bg-bg-base ${UI2_TOOL_SCROLL}`}>
      <div className={`max-w-6xl mx-auto space-y-6 ui2:space-y-6`}>
        <div className="flex items-start gap-4">
          <div className={`p-3 rounded-xl bg-brand/10 border border-brand/20 shrink-0 ${UI2_TITLE_ICON}`}>
            <ServerIcon size={20} className="text-brand" />
          </div>
          <div className="flex-1 min-w-0">
            <h1 className={`text-2xl font-semibold text-text-base mb-2 ${UI2_TOOL_TITLE}`}>Servers</h1>
            <p className={`text-text-muted text-[13px] leading-relaxed max-w-2xl ${UI2_QUIET}`}>
              Every dev server configured across your projects, with its current status.
              {runningCount > 0 && ` ${runningCount} currently running.`}
            </p>
          </div>
          <div className="relative shrink-0">
            <ChoiceSelect
              value={sortOrder}
              options={SERVER_SORT_ORDERS.map(({ value, label }) => ({ value, label }))}
              onChange={(value) => selectSortOrder(parseServerSortOrder(value))}
              label="Sort servers"
              className="w-[140px]"
              selectClassName="h-7 min-w-[120px] appearance-none rounded-md border border-border-strong/50 bg-bg-input px-2.5 pr-7 text-[12px] text-text-base shadow-none focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60"
              adornment={
                <ChevronDown
                  size={12}
                  className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2 text-text-muted"
                />
              }
            />
          </div>
        </div>

        {error && (
          <div className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-red-500/10 border border-red-500/20 text-red-400 text-[12px] ui2:text-danger-text">
            <div className="flex items-center gap-2">
              <AlertCircle size={13} className="shrink-0" />
              <span>{error}</span>
            </div>
            <button onClick={() => setError(null)} className="text-red-400/70 hover:text-red-400 ui2:text-danger-text ui2:hover:text-danger-text">
              <X size={13} />
            </button>
          </div>
        )}

        {loading ? (
          <div className="flex items-center justify-center py-16 text-text-muted text-[12px]">
            <Loader2 size={16} className="animate-spin mr-2" />
            Loading servers…
          </div>
        ) : groups.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-16 text-center border border-dashed border-border-strong/40 rounded-xl ui2:border-line">
            <ServerIcon size={24} className="text-text-muted mb-3" />
            <p className="text-[13px] text-text-base font-medium mb-1">No servers configured yet</p>
            <p className="text-[12px] text-text-muted max-w-sm">
              Open a project's Servers tab to add one.
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 lg:grid-cols-2 2xl:grid-cols-3 gap-4" data-testid="dev-servers-grid">
            {groups.map(({ projectKey, label, servers }) => (
              <div
                key={projectKey}
                className={`min-w-0 rounded-xl border border-border-strong/40 bg-bg-input overflow-hidden ${UI2_BOX}`}
                data-testid="dev-servers-tile"
              >
                <button
                  onClick={() => onNavigateToProject(projectKey)}
                  className={`w-full flex items-center justify-between gap-2 px-4 py-2.5 border-b border-border-strong/40 bg-bg-sidebar/40 hover:bg-bg-sidebar/70 transition-colors text-left ui2:border-line ui2:bg-transparent ui2:hover:bg-hovered`}
                >
                  <ProjectNameLabel
                    label={projectLabelFor(labels, projectKey, label)}
                    className="text-[12px] font-semibold text-text-base truncate"
                  />
                  <ArrowUpRight size={12} className="text-text-muted shrink-0" />
                </button>
                <div className="divide-y divide-border-strong/20 ui2:divide-line">
                  {servers.map((status) => (
                    <div key={status.id} className="flex items-center gap-3 px-4 py-2.5">
                      <span
                        className={`w-2 h-2 rounded-full shrink-0 ${
                          isCrashed(status) ? "bg-warning" : status.running ? "bg-green-400" : "bg-text-muted/40"
                        }`}
                        aria-hidden="true"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="text-[12.5px] font-medium text-text-base truncate">{status.name}</span>
                          <span className={`text-[10px] uppercase tracking-wide px-1.5 py-0.5 rounded bg-bg-sidebar text-text-muted shrink-0 ${UI2_PLAIN_PILL} ui2:normal-case ui2:tracking-normal`}>
                            {packageManagerBadge(status.package_manager)}
                          </span>
                        </div>
                        {describeServerDetails(status) && (
                          <p className="text-[11px] text-text-muted truncate mt-0.5">
                            {describeServerDetails(status)}
                          </p>
                        )}
                        {status.last_error && (
                          <p className="text-[11px] text-warning truncate mt-0.5 ui2:text-warning-text" title={status.last_error}>
                            {status.last_error}
                          </p>
                        )}
                      </div>
                      <span
                        className={`text-[11px] shrink-0 ${
                          isCrashed(status) ? "text-warning ui2:text-warning-text" : status.running ? "text-success ui2:text-success-text" : "text-text-muted"
                        }`}
                      >
                        {isCrashed(status) ? "Crashed" : status.running ? "Running" : "Stopped"}
                      </span>
                      {status.running && !isCrashed(status) && status.urls && status.urls.length > 0 ? (
                        <div className="flex items-center gap-1.5 shrink-0">
                          {status.urls.map((url) => (
                            <button
                              key={url}
                              onClick={() => void openExternalUrl(url)}
                              className={`flex items-center gap-1 text-[11px] text-brand hover:underline ${UI2_TEXT_ACTION}`}
                              title={`Open ${url}`}
                            >
                              <ExternalLink size={11} />
                              {formatServerUrlLabel(url)}
                            </button>
                          ))}
                        </div>
                      ) : (
                        status.running &&
                        !isCrashed(status) &&
                        status.port && (
                          <button
                            onClick={() => void openExternalUrl(`http://localhost:${status.port}`)}
                            className={`flex items-center gap-1 text-[11px] text-brand hover:underline shrink-0 ${UI2_TEXT_ACTION}`}
                            title={`Open http://localhost:${status.port}`}
                          >
                            <ExternalLink size={11} />
                            :{status.port}
                          </button>
                        )
                      )}
                      {busyIds.has(status.id) ? (
                        <div className="w-[26px] h-[26px] flex items-center justify-center text-text-muted shrink-0">
                          <Loader2 size={14} className="animate-spin" />
                        </div>
                      ) : status.running ? (
                        <button
                          onClick={() => handleStop(status)}
                          className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-red-500/10 hover:text-red-400 transition-colors shrink-0"
                          title="Stop"
                          aria-label="Stop server"
                        >
                          <Square size={13} />
                        </button>
                      ) : (
                        <button
                          onClick={() => handleStart(status)}
                          className="w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted hover:bg-green-500/10 hover:text-green-400 transition-colors shrink-0"
                          title="Start"
                          aria-label="Start server"
                        >
                          <Play size={13} />
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
