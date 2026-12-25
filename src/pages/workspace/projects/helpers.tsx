// Pure helper functions for the Projects workspace feature.
//
// Extracted verbatim from Projects.tsx as part of a behavior-preserving refactor.
// This file is `.tsx` because `activityMeta` returns JSX.

import {
  Check,
  Code,
  Server,
  Bot,
  FolderOpen,
  RefreshCw,
  History,
  Flag,
  Brain,
  GitCommitHorizontal,
} from "lucide-react";
import type { ItemProvider } from "../../../components/ProtectionBadge";
import type { ProfileContribution, Project, ProjectDriftState, ProjectProfile, ProjectToolEntry, ProfileLockMap } from "./types";
import { PROFILE_RESOURCE_KINDS } from "./types";

/**
 * The text of a rejected `invoke`. Tauri commands reject with the backend's
 * message as a plain string; anything else is shown as best it can be.
 */
export function checkErrorText(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  return String(err);
}

/** A drift check that ran and found the files in sync (`false`) or drifted. */
export function driftChecked(drifted: boolean): ProjectDriftState {
  return { status: "checked", drifted };
}

/** A drift check that could not run, with the reason the backend gave. */
export function driftCheckFailed(err: unknown): ProjectDriftState {
  return { status: "failed", error: checkErrorText(err) };
}

/** True only for a check that ran and found drift. */
export function isDrifted(state: ProjectDriftState | undefined): boolean {
  return state?.status === "checked" && state.drifted;
}

/** True only for a check that ran and found no drift. */
export function isInSync(state: ProjectDriftState | undefined): boolean {
  return state?.status === "checked" && !state.drifted;
}

/** True when the last check could not run. */
export function isCheckFailed(state: ProjectDriftState | undefined): state is { status: "failed"; error: string } {
  return state?.status === "failed";
}

/** One line of the editor's "check failed" banner. */
export interface CheckFailureNotice {
  title: string;
  error: string;
}

/**
 * The lines to show when the drift check, the problems check, or both could
 * not run. Both checks read the same server configs, so they often fail for
 * the same reason. The same message is then shown once.
 */
export function checkFailureNotices(
  driftError: string | null,
  problemsError: string | null,
): CheckFailureNotice[] {
  if (driftError !== null && driftError === problemsError) {
    return [{ title: "Could not check this project for changes or problems.", error: driftError }];
  }
  const notices: CheckFailureNotice[] = [];
  if (driftError !== null) {
    notices.push({ title: "Could not check this project for changes.", error: driftError });
  }
  if (problemsError !== null) {
    notices.push({ title: "Could not check this project for problems.", error: problemsError });
  }
  return notices;
}

export function parseInvokeResult<T>(value: unknown): T {
  if (typeof value === "string") {
    return JSON.parse(value) as T;
  }

  return value as T;
}

/** Map a Settings::active_agent ID to a human-readable display label. */
export function agentIdToLabel(id: string): string {
  const labels: Record<string, string> = {
    anthropic: "Claude",
    openai: "OpenAI",
    "github-models": "GitHub Models",
    "workers-ai": "Workers AI",
    zai: "Z.ai",
    "opencode-zen": "OpenCode Zen",
  };
  return labels[id] ?? id;
}

/** Returns a relative time string ("just now", "5 min ago", "2 days ago", etc.) */
export function relativeTime(iso: string): string {
  const now = Date.now();
  const then = new Date(iso).getTime();
  if (Number.isNaN(then)) return "";
  const diffMs = now - then;
  if (diffMs < 0) return "just now";
  const diffSec = Math.floor(diffMs / 1000);
  if (diffSec < 60) return "just now";
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin} min ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  const diffDay = Math.floor(diffHr / 24);
  if (diffDay === 1) return "Yesterday";
  if (diffDay < 7) return `${diffDay} days ago`;
  const diffWk = Math.floor(diffDay / 7);
  if (diffWk === 1) return "1 week ago";
  if (diffWk < 5) return `${diffWk} weeks ago`;
  return new Date(iso).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/** Returns icon + dot colour for a given event kind */
export function activityMeta(event: string): { icon: React.ReactNode; dot: string } {
  switch (event) {
    case "sync":
      return { icon: <Check size={12} className="text-success" />, dot: "bg-success" };
    case "skill_added":
      return { icon: <Code size={12} className="text-icon-skill" />, dot: "bg-icon-skill" };
    case "skill_removed":
      return { icon: <Code size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "mcp_server_added":
      return { icon: <Server size={12} className="text-icon-mcp" />, dot: "bg-icon-mcp" };
    case "mcp_server_removed":
      return { icon: <Server size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "agent_added":
      return { icon: <Bot size={12} className="text-brand" />, dot: "bg-brand" };
    case "agent_removed":
      return { icon: <Bot size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "project_created":
      return { icon: <FolderOpen size={12} className="text-brand" />, dot: "bg-brand" };
    case "project_updated":
      return { icon: <RefreshCw size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "feature_created":
    case "feature_updated":
    case "feature_state_changed":
      return { icon: <Flag size={12} className="text-brand" />, dot: "bg-brand" };
    case "feature_deleted":
      return { icon: <Flag size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "memory_stored":
      return { icon: <Brain size={12} className="text-brand" />, dot: "bg-brand" };
    case "memory_deleted":
    case "memory_cleared":
      return { icon: <Brain size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "auto_committed":
      return { icon: <GitCommitHorizontal size={12} className="text-success" />, dot: "bg-success" };
    case "auto_commit_skipped":
      return { icon: <GitCommitHorizontal size={12} className="text-text-muted" />, dot: "bg-text-muted" };
    case "auto_commit_failed":
      return { icon: <GitCommitHorizontal size={12} className="text-danger" />, dot: "bg-danger" };
    default:
      return { icon: <History size={12} className="text-text-muted" />, dot: "bg-text-muted" };
  }
}

export function emptyProject(name: string): Project {
  return {
    name,
    description: "",
    directory: "",
    skills: [],
    mcp_servers: [],
    disabled_mcp_servers: [],
    providers: [],
    agents: [],
    user_agents: [],
    user_commands: [],
    hooks: [],
    created_at: new Date().toISOString(),
    updated_at: new Date().toISOString(),
    file_rules: {},
    instruction_mode: "per-agent",
    custom_commands: [],
    profiles: [],
    profile_contributions: {},
    integrations: [],
    integration_contributions: {},
    contexts: [],
    group_context_contributions: {},
    group_profile_contributions: {},
  };
}

/**
 * Fill in array fields the Rust serializer omits when empty
 * (`skip_serializing_if = "Vec::is_empty"` on hooks, rules, user_agents,
 * user_commands, contexts). Call this after `JSON.parse` of
 * `read_project_profile`. Unknown fields are kept, so saving the result does
 * not drop them.
 */
export function normaliseProfile(name: string, parsed: Partial<ProjectProfile>): ProjectProfile {
  return {
    ...parsed,
    name: parsed.name || name,
    description: parsed.description || "",
    skills: parsed.skills || [],
    mcp_servers: parsed.mcp_servers || [],
    providers: parsed.providers || [],
    agents: parsed.agents || [],
    user_agents: parsed.user_agents || [],
    user_commands: parsed.user_commands || [],
    hooks: parsed.hooks || [],
    rules: parsed.rules || [],
    contexts: parsed.contexts || [],
    _author: parsed._author,
  };
}

/**
 * Invert `profile_contributions` and `integration_contributions` into
 * "resource name → provider" per kind, so panels can lock and badge inherited
 * entries with one lookup. A profile wins an entry both provide.
 * `integrationNames` maps an integration id to its display name.
 */
export function profileLockMap(
  project: Pick<Project, "profile_contributions" | "integration_contributions"> | null | undefined,
  integrationNames: ReadonlyMap<string, string> = new Map(),
): ProfileLockMap {
  const map = Object.fromEntries(
    PROFILE_RESOURCE_KINDS.map((kind) => [kind, {} as Record<string, ItemProvider>]),
  ) as ProfileLockMap;
  const lock = (contribution: ProfileContribution, by: ItemProvider) => {
    for (const kind of PROFILE_RESOURCE_KINDS) {
      for (const name of contribution[kind] ?? []) {
        if (!(name in map[kind])) map[kind][name] = by;
      }
    }
  };
  for (const [name, contribution] of Object.entries(project?.profile_contributions ?? {})) {
    lock(contribution, { kind: "profile", name });
  }
  for (const [id, contribution] of Object.entries(project?.integration_contributions ?? {})) {
    lock(contribution, { kind: "integration", name: integrationNames.get(id) ?? null });
  }
  return map;
}

export function isHttpDocPath(path: string): boolean {
  return path.startsWith("http://") || path.startsWith("https://");
}

export function isManagedDocNotePath(path: string): boolean {
  return path.startsWith(".automatic/docs/");
}

export function getProjectRelativeDocPath(projectDirectory: string | undefined, path: string): string | null {
  if (!projectDirectory) return null;

  const normalizedDirectory = projectDirectory.replace(/\/+$/, "");
  const normalizedPath = path.replace(/\/+$/, "");

  if (normalizedPath === normalizedDirectory) {
    return ".";
  }

  const prefix = `${normalizedDirectory}/`;
  if (!normalizedPath.startsWith(prefix)) {
    return null;
  }

  return normalizedPath.slice(prefix.length);
}

export function projectToolKindLabel(kind: ProjectToolEntry["kind"]): string {
  switch (kind) {
    case "cli":      return "CLI";
    case "doc_gen":  return "Doc Generator";
    case "analyser": return "Analyser";
    case "planning": return "Planning";
    case "server":   return "Server";
    default:         return "Other";
  }
}
