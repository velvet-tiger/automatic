/**
 * Agent sessions: run the user's installed Claude Code or Codex CLI inside
 * Automatic. Mirrors `src-tauri/src/agent_sessions/events.rs` and the
 * commands in `src-tauri/src/commands/agent_sessions.rs`.
 *
 * Shown only when the user ticks Settings > Workspace > Enable agents
 * (`src/lib/agentSessionsSetting.ts`), a beta. See
 * automatic-meta/general/plans/harness/exploration.md.
 */
import { invoke } from "@tauri-apps/api/core";

// ── Backend shapes ───────────────────────────────────────────────────────────

/** The event name every session event arrives on. */
export const AGENT_SESSION_EVENT = "agent-session-event";

/** Session events after which a session list should be read again. */
export const LIST_CHANGING_EVENTS: ReadonlySet<string> = new Set(["started", "userPrompt", "exited"]);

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
  /**
   * The file marks this hook as written by Automatic's sync. The folder can
   * set that marker too, so it is a hint, never a reason to hide the hook.
   */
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
  | { type: "userPrompt"; text: string }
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
  /** Increases by one per event in a session, across resumes. */
  seq: number;
  event: SessionEvent;
}

/** One event as saved in a session's transcript. */
export interface SavedEvent {
  seq: number;
  event: SessionEvent;
}

/** A saved session. Mirrors `SessionSummary` in `commands/agent_sessions.rs`. */
export interface SessionSummary {
  id: string;
  agent: AgentId;
  /** The project's local key or name. */
  project: string;
  folder: string;
  title: string | null;
  /** The CLI's own id. A session without one cannot be resumed. */
  agentSessionId: string | null;
  startedAt: string;
  updatedAt: string;
  running: boolean;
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

/** Continue a saved session that is not running. */
export function resumeSession(sessionId: string): Promise<void> {
  return invoke<void>("agent_session_resume", { sessionId });
}

/** Every saved session, most recently used first. */
export function listSessions(): Promise<SessionSummary[]> {
  return invoke<SessionSummary[]>("agent_session_list");
}

/** A session's saved events, in order. */
export function loadTranscript(sessionId: string): Promise<SavedEvent[]> {
  return invoke<SavedEvent[]>("agent_session_transcript", { sessionId });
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

/**
 * Apply one session event to the view. Pure: returns a new view.
 * Text and thought chunks join the entry before them when it is the same
 * kind, so a streamed reply shows as one block.
 */
export function applyEvent(view: SessionView, event: SessionEvent): SessionView {
  switch (event.type) {
    case "started":
      // A resumed session starts again after its earlier end.
      return { ...view, model: event.model, exited: false };
    case "userPrompt":
      return { ...view, entries: [...view.entries, { kind: "user", text: event.text }] };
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

// ── Following one session ────────────────────────────────────────────────────

/**
 * The page's view of one session. Live events can arrive while its saved
 * transcript is still loading, so they wait in `buffer`. Once loaded, an
 * event applies only if its `seq` is past the last one applied, so the
 * overlap between the transcript and the live events counts once.
 */
export interface SessionFeed {
  sessionId: string;
  loaded: boolean;
  lastSeq: number;
  buffer: SessionEventPayload[];
  view: SessionView;
}

export function newFeed(sessionId: string): SessionFeed {
  return { sessionId, loaded: false, lastSeq: 0, buffer: [], view: EMPTY_SESSION };
}

function applyNumbered(feed: SessionFeed, seq: number, event: SessionEvent): SessionFeed {
  if (seq <= feed.lastSeq) return feed;
  return { ...feed, lastSeq: seq, view: applyEvent(feed.view, event) };
}

/** Apply the saved transcript, then every buffered live event after it. */
export function withTranscript(feed: SessionFeed, saved: SavedEvent[]): SessionFeed {
  const fromSaved = saved.reduce((f, e) => applyNumbered(f, e.seq, e.event), feed);
  const fromBuffer = [...feed.buffer]
    .sort((a, b) => a.seq - b.seq)
    .reduce((f, p) => applyNumbered(f, p.seq, p.event), fromSaved);
  return { ...fromBuffer, loaded: true, buffer: [] };
}

/** Take one live event. Events for other sessions leave the feed as it is. */
export function withLiveEvent(feed: SessionFeed, payload: SessionEventPayload): SessionFeed {
  if (payload.sessionId !== feed.sessionId) return feed;
  if (!feed.loaded) return { ...feed, buffer: [...feed.buffer, payload] };
  return applyNumbered(feed, payload.seq, payload.event);
}

// ── Folder trust ─────────────────────────────────────────────────────────────

export type SettingTone = "danger" | "warning" | "neutral";

/** A short label and a tone for one kind of folder setting. */
export function settingLabel(kind: SettingKind): { label: string; tone: SettingTone } {
  switch (kind) {
    case "hook":
      return { label: "Runs a command", tone: "danger" };
    case "helper":
      return { label: "Runs a command", tone: "danger" };
    case "allowedTool":
      return { label: "Skips approval", tone: "danger" };
    case "permissionMode":
      return { label: "Changes approvals", tone: "danger" };
    case "providerSwitch":
      return { label: "Changes billing", tone: "danger" };
    case "mcpServer":
      return { label: "Starts a server", tone: "warning" };
    case "env":
      return { label: "Sets a variable", tone: "warning" };
    case "unreadable":
      return { label: "Could not read", tone: "warning" };
    case "other":
      return { label: "Other settings", tone: "neutral" };
  }
}

/**
 * Every setting, riskiest first, in the order found within a tone. Hooks
 * marked as Automatic's stay in the list: the marker is in the folder's
 * own file, so the folder could set it on any hook.
 */
export function sortTrustSettings(settings: RepoSetting[]): RepoSetting[] {
  const rank: Record<SettingTone, number> = { danger: 0, warning: 1, neutral: 2 };
  return settings
    .map((s, i) => ({ s, i }))
    .sort((a, b) => rank[settingLabel(a.s.kind).tone] - rank[settingLabel(b.s.kind).tone] || a.i - b.i)
    .map(({ s }) => s);
}

/** The files a folder's settings came from, each once, in order. */
export function settingFiles(settings: RepoSetting[]): string[] {
  return [...new Set(settings.map((s) => s.file))];
}

// ── Labels ───────────────────────────────────────────────────────────────────

/** "just now", "5 min ago", "3 h ago", "yesterday", or a date. */
export function whenLabel(iso: string, now: Date = new Date()): string {
  const then = new Date(iso);
  const minutes = Math.floor((now.getTime() - then.getTime()) / 60_000);
  if (Number.isNaN(minutes)) return "";
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  if (hours < 48) return "yesterday";
  return then.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}
