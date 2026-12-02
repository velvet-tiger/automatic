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

export const MCP_CONNECTION_STATUS_EVENT = "mcp-connection-status";
export const MCP_CONNECTION_STATUS_DONE_EVENT = "mcp-connection-status-done";

type Tone = "good" | "neutral" | "warning" | "danger";

const STATE_DISPLAY: Record<McpConnectionState, { label: string; tone: Tone }> = {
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
        title="Checking the connection…"
      >
        <span className="h-1.5 w-1.5 rounded-full bg-text-muted animate-pulse" />
        Checking…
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
