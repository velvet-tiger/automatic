import { uiText } from "../lib/i18n";
/** Connection and sign-in status of one MCP server, as the Rust side
 *  `McpConnectionState` serialises it. */
export type McpConnectionState =
  | "signed_in"
  | "sign_in_needed"
  | "api_key"
  | "open"
  | "token_expired"
  | "token_rejected"
  | "command_missing"
  | "unreachable"
  | "check_failed";

/** `checked_at` is set (unix seconds) only for a live check's result. */
export interface McpConnectionStatus {
  state: McpConnectionState;
  message: string | null;
  checked_at: number | null;
}

/** Payload of the `mcp-connection-status` event, one per checked server. */
export interface McpConnectionStatusEvent {
  name: string;
  result: McpConnectionStatus;
}

/** Payload of the `mcp-connection-status-done` event, sent once per run. */
export interface McpConnectionStatusDoneEvent {
  run_id: number;
}

/**
 * Merge a snapshot of the cached live results into the results already
 * shown. The snapshot was taken when the request started, so an event that
 * arrived while the request was out can be newer:
 * - a server in both keeps the result with the later `checked_at`;
 * - a server only shown keeps its result if it was checked at or after
 *   `requestedAt` (unix seconds), and is dropped otherwise, because the
 *   backend forgot it when the server changed.
 */
export function mergeLiveStatus(
  shown: Record<string, McpConnectionStatus>,
  snapshot: Record<string, McpConnectionStatus>,
  requestedAt: number,
): Record<string, McpConnectionStatus> {
  const merged: Record<string, McpConnectionStatus> = { ...snapshot };
  for (const [name, status] of Object.entries(shown)) {
    if (status.checked_at === null) continue;
    const cached = merged[name];
    if (cached ? (cached.checked_at ?? 0) < status.checked_at : status.checked_at >= requestedAt) {
      merged[name] = status;
    }
  }
  return merged;
}

export const MCP_CONNECTION_STATUS_EVENT = "mcp-connection-status";
export const MCP_CONNECTION_STATUS_DONE_EVENT = "mcp-connection-status-done";

type Tone = "good" | "neutral" | "warning" | "danger";

const STATE_DISPLAY: Record<McpConnectionState, { label: string; tone: Tone }> = {
  signed_in: { get label() { return uiText("Signed in"); }, tone: "good" },
  sign_in_needed: { get label() { return uiText("Sign-in needed"); }, tone: "warning" },
  api_key: { get label() { return uiText("API key"); }, tone: "neutral" },
  open: { get label() { return uiText("Open"); }, tone: "neutral" },
  token_expired: { get label() { return uiText("Token expired"); }, tone: "warning" },
  token_rejected: { get label() { return uiText("Token rejected"); }, tone: "danger" },
  command_missing: { get label() { return uiText("Command not found"); }, tone: "danger" },
  unreachable: { get label() { return uiText("Unreachable"); }, tone: "danger" },
  check_failed: { get label() { return uiText("Check failed"); }, tone: "warning" },
};

const DOT_CLASS: Record<Tone, string> = {
  good: "bg-success",
  neutral: "bg-text-muted",
  warning: "bg-warning",
  danger: "bg-danger",
};

const TEXT_CLASS: Record<Tone, string> = {
  good: "text-success",
  neutral: "text-text-muted",
  warning: "text-warning",
  danger: "text-danger",
};

/**
 * A dot and a short label for a server's connection status. `checking` adds a
 * pulsing dot while a live check of a remote server is pending; with no
 * status yet it shows "Checking…" on its own. Renders nothing when there is
 * neither a status nor a pending check.
 */
export function McpConnectionBadge({
  status,
  checking = false,
}: {
  status: McpConnectionStatus | undefined;
  checking?: boolean;
}) {
  if (!status) {
    if (!checking) return null;
    return (
      <span
        className="shrink-0 inline-flex items-center gap-1.5 text-[10px] font-medium text-text-muted leading-none"
        title={uiText("Checking the connection…")}
      >
        <span className="h-1.5 w-1.5 rounded-full bg-text-muted animate-pulse" />
        {uiText("Checking…")}
      </span>
    );
  }

  const { label, tone } = STATE_DISPLAY[status.state];
  const title = checking
    ? `${status.message ?? label} Checking again…`
    : status.message ?? label;
  return (
    <span
      className={`shrink-0 inline-flex items-center gap-1.5 text-[10px] font-medium leading-none ${TEXT_CLASS[tone]}`}
      title={title}
    >
      <span className={`h-1.5 w-1.5 rounded-full ${DOT_CLASS[tone]} ${checking ? "animate-pulse" : ""}`} />
      {label}
    </span>
  );
}
