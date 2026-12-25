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

/** How a status reads at a glance. */
export type StatusTone = "good" | "neutral" | "warning" | "danger";

const STATE_DISPLAY: Record<McpConnectionState, { label: string; tone: StatusTone }> = {
  signed_in: { label: "Signed in", tone: "good" },
  sign_in_needed: { label: "Sign-in needed", tone: "warning" },
  api_key: { label: "API key", tone: "neutral" },
  open: { label: "Open", tone: "neutral" },
  token_expired: { label: "Token expired", tone: "warning" },
  token_rejected: { label: "Token rejected", tone: "danger" },
  command_missing: { label: "Command not found", tone: "danger" },
  unreachable: { label: "Unreachable", tone: "danger" },
  check_failed: { label: "Check failed", tone: "warning" },
};

const DOT_CLASS: Record<StatusTone, string> = {
  good: "bg-success",
  neutral: "bg-text-muted",
  warning: "bg-warning",
  danger: "bg-danger",
};

const TEXT_CLASS: Record<StatusTone, string> = {
  good: "text-success ui2:text-success-text",
  neutral: "text-text-muted",
  warning: "text-warning ui2:text-warning-text",
  danger: "text-danger ui2:text-danger-text",
};

/** A dot and a short label. `pulse` marks a check in progress. */
export function StatusDotLabel({
  label,
  tone,
  title,
  pulse = false,
}: {
  label: string;
  tone: StatusTone;
  title: string;
  pulse?: boolean;
}) {
  return (
    <span
      className={`shrink-0 inline-flex items-center gap-1.5 text-[10px] font-medium leading-none ${TEXT_CLASS[tone]}`}
      title={title}
    >
      <span className={`h-1.5 w-1.5 rounded-full ${DOT_CLASS[tone]} ${pulse ? "animate-pulse" : ""}`} />
      {label}
    </span>
  );
}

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
    return <StatusDotLabel label="Checking…" tone="neutral" title="Checking the connection…" pulse />;
  }

  const { label, tone } = STATE_DISPLAY[status.state];
  const title = checking
    ? `${status.message ?? label} Checking again…`
    : status.message ?? label;
  return <StatusDotLabel label={label} tone={tone} title={title} pulse={checking} />;
}
