/**
 * Agent sessions: run the user's installed Claude Code or Codex CLI inside
 * Automatic. Mirrors `src-tauri/src/agent_sessions/events.rs` and the
 * commands in `src-tauri/src/commands/agent_sessions.rs`.
 *
 * Spike, behind the `agent_sessions` flag. See
 * automatic-meta/general/plans/harness/exploration.md.
 */
import { invoke } from "@tauri-apps/api/core";

// ── Backend shapes ───────────────────────────────────────────────────────────

/** The event name every session event arrives on. */
export const AGENT_SESSION_EVENT = "agent-session-event";

export type AgentId = "claude" | "codex";

/** Mirrors `SetupState` in `agent_sessions/setup.rs`. */
export type SetupState = "ready" | "apiKey" | "signedOut" | "tooOld" | "notInstalled" | "unknown";

export interface AgentSetup {
  agent: AgentId;
  label: string;
  state: SetupState;
  version: string | null;
  /** What is wrong, in a sentence. Null when ready. */
  message: string | null;
  /** The terminal command that fixes it. */
  fix: string | null;
}

/** Whether a session can start. An API-key login can, with a warning. */
export function canStartWith(setup: AgentSetup): boolean {
  return setup.state === "ready" || setup.state === "apiKey";
}

/** Mirrors `SettingKind` in `agent_sessions/trust.rs`. */
export type SettingKind =
  | "hook"
  | "mcpServer"
  | "helper"
  | "allowedTool"
  | "permissionMode"
  | "providerSwitch"
  | "env"
  | "other"
  | "unreadable";

export interface RepoSetting {
  /** Relative to the session folder, such as `.claude/settings.json`. */
  file: string;
  kind: SettingKind;
  detail: string;
  addedByAutomatic: boolean;
}

export interface FolderTrust {
  folder: string;
  trusted: boolean;
  settings: RepoSetting[];
  /** Sent back unchanged to trust the folder. */
  fingerprint: string;
}

export type ToolStatus = "completed" | "failed" | "declined";
export type TurnStop = "completed" | "cancelled" | "failed";

export interface PermissionOption {
  id: string;
  label: string;
  allows: boolean;
}

export type SessionEvent =
  | { type: "started"; agentSessionId: string; model: string | null }
  | { type: "turnStarted" }
  | { type: "messageChunk"; text: string }
  | { type: "thoughtChunk"; text: string }
  | { type: "toolCall"; toolCallId: string; name: string; title: string }
  | { type: "toolCallUpdate"; toolCallId: string; status: ToolStatus; output: string }
  | {
      type: "permissionRequested";
      requestId: string;
      title: string;
      /** The concrete action, built from the tool input. */
      detail: string;
      /** The model's own explanation. Secondary: it can be wrong. */
      reason: string | null;
      options: PermissionOption[];
      /** False when `detail` was cut short. Only refusing options are offered then. */
      complete: boolean;
    }
  | { type: "permissionResolved"; requestId: string }
  | { type: "turnEnded"; stop: TurnStop; message: string | null }
  | { type: "authRequired"; hint: string }
  | { type: "error"; message: string }
  | { type: "exited"; code: number | null };

export interface SessionEventPayload {
  sessionId: string;
  event: SessionEvent;
}

// ── Commands ─────────────────────────────────────────────────────────────────

export function listAgents(): Promise<AgentSetup[]> {
  return invoke<AgentSetup[]>("agent_session_list_agents");
}

/** Whether `project`'s folder is trusted, and what its settings would do. */
export function folderTrust(project: string): Promise<FolderTrust> {
  return invoke<FolderTrust>("agent_session_folder_trust", { project });
}

/** Trust `project`'s folder. Fails if its settings changed since `fingerprint`. */
export function trustFolder(project: string, fingerprint: string): Promise<void> {
  return invoke<void>("agent_session_trust_folder", { project, fingerprint });
}

/** Start a session in `project`'s folder. `project` is a local_key or name. */
export function startSession(project: string, agent: AgentId): Promise<string> {
  return invoke<string>("agent_session_start", { project, agent });
}

export function sendPrompt(sessionId: string, text: string): Promise<void> {
  return invoke<void>("agent_session_prompt", { sessionId, text });
}

export function cancelTurn(sessionId: string): Promise<void> {
  return invoke<void>("agent_session_cancel", { sessionId });
}

export function respondPermission(sessionId: string, requestId: string, optionId: string): Promise<void> {
  return invoke<void>("agent_session_respond_permission", { sessionId, requestId, optionId });
}

export function stopSession(sessionId: string): Promise<void> {
  return invoke<void>("agent_session_stop", { sessionId });
}

/** End every running session, including ones this page lost track of. */
export function stopAllSessions(): Promise<void> {
  return invoke<void>("agent_session_stop_all");
}

// ── Transcript state ─────────────────────────────────────────────────────────

/** A tool call's status in the transcript: running until its update arrives. */
export type ToolEntryStatus = ToolStatus | "running";

export type TranscriptEntry =
  | { kind: "user"; text: string }
  | { kind: "assistant"; text: string }
  | { kind: "thought"; text: string }
  | { kind: "tool"; toolCallId: string; name: string; title: string; status: ToolEntryStatus; output: string }
  | { kind: "notice"; tone: "info" | "error"; text: string };

export interface PendingPermission {
  requestId: string;
  title: string;
  detail: string;
  reason: string | null;
  options: PermissionOption[];
  complete: boolean;
}

/**
 * The answers a permission card offers. When the action was cut short the
 * user cannot see all of it, so only the options that refuse remain.
 */
export function answerableOptions(permission: PendingPermission): PermissionOption[] {
  return permission.complete ? permission.options : permission.options.filter((o) => !o.allows);
}

export interface SessionView {
  model: string | null;
  turnActive: boolean;
  exited: boolean;
  entries: TranscriptEntry[];
  permissions: PendingPermission[];
}

export const EMPTY_SESSION: SessionView = {
  model: null,
  turnActive: false,
  exited: false,
  entries: [],
  permissions: [],
};

/** Add the user's own prompt to the transcript. */
export function withUserPrompt(view: SessionView, text: string): SessionView {
  return { ...view, entries: [...view.entries, { kind: "user", text }] };
}

/**
 * Apply one session event to the view. Pure: returns a new view.
 * Text and thought chunks join the entry before them when it is the same
 * kind, so a streamed reply shows as one block.
 */
export function applyEvent(view: SessionView, event: SessionEvent): SessionView {
  switch (event.type) {
    case "started":
      return { ...view, model: event.model };
    case "turnStarted":
      return { ...view, turnActive: true };
    case "messageChunk":
      return { ...view, entries: appendText(view.entries, "assistant", event.text) };
    case "thoughtChunk":
      return { ...view, entries: appendText(view.entries, "thought", event.text) };
    case "toolCall":
      return {
        ...view,
        entries: [
          ...view.entries,
          { kind: "tool", toolCallId: event.toolCallId, name: event.name, title: event.title, status: "running", output: "" },
        ],
      };
    case "toolCallUpdate":
      return {
        ...view,
        entries: view.entries.map((entry) =>
          entry.kind === "tool" && entry.toolCallId === event.toolCallId
            ? { ...entry, status: event.status, output: event.output }
            : entry,
        ),
      };
    case "permissionRequested":
      return {
        ...view,
        permissions: [
          ...view.permissions.filter((p) => p.requestId !== event.requestId),
          {
            requestId: event.requestId,
            title: event.title,
            detail: event.detail,
            reason: event.reason,
            options: event.options,
            complete: event.complete,
          },
        ],
      };
    case "permissionResolved":
      return { ...view, permissions: view.permissions.filter((p) => p.requestId !== event.requestId) };
    case "turnEnded":
      return {
        ...view,
        turnActive: false,
        entries: event.stop === "completed" ? view.entries : [...view.entries, turnEndNotice(event.stop, event.message)],
      };
    case "authRequired":
      return { ...view, entries: [...view.entries, { kind: "notice", tone: "error", text: event.hint }] };
    case "error":
      return { ...view, entries: [...view.entries, { kind: "notice", tone: "error", text: event.message }] };
    case "exited":
      return {
        ...view,
        turnActive: false,
        exited: true,
        permissions: [],
        entries: [...view.entries, { kind: "notice", tone: "info", text: "The session has ended." }],
      };
  }
}

function appendText(entries: TranscriptEntry[], kind: "assistant" | "thought", text: string): TranscriptEntry[] {
  const last = entries[entries.length - 1];
  if (last !== undefined && last.kind === kind) {
    return [...entries.slice(0, -1), { kind, text: last.text + text }];
  }
  return [...entries, { kind, text }];
}

function turnEndNotice(stop: "cancelled" | "failed", message: string | null): TranscriptEntry {
  if (stop === "cancelled") return { kind: "notice", tone: "info", text: "Stopped." };
  return { kind: "notice", tone: "error", text: message ?? "The turn failed." };
}
