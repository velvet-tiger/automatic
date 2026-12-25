import type { McpConnectionState, McpConnectionStatus } from "../components/McpConnectionBadge";
import type { Integration, IntegrationConnection } from "../lib/integrations";

export function connectionStatus(state: McpConnectionState, message: string | null = null): McpConnectionStatus {
  return { state, message, checked_at: null };
}

export function account(id: string, label: string, overrides: Partial<IntegrationConnection> = {}): IntegrationConnection {
  return { id, label, server: `server-${id}`, adopted: false, status: connectionStatus("signed_in"), ...overrides };
}

/** An installed integration that needs an account and has none. */
export function integration(overrides: Partial<Integration> = {}): Integration {
  return {
    id: "linear-id",
    name: "Linear",
    provider: "Linear",
    description: "Plan and track work.",
    icon: "linear.app",
    docs_url: null,
    version: "1.0.0",
    category: "Planning",
    servers: [{ name: "linear", url: "https://mcp.linear.app/mcp", needs_sign_in: true }],
    skills: [{ name: "linear-workflow", description: "How to move issues through their states" }],
    rules: [],
    sign_in: [{ method: "mcp_oauth", scopes: null }],
    connections: [],
    adoptable: [],
    projects: [],
    update: null,
    ...overrides,
  };
}

/** A promise the test settles by hand, for a command that is still running. */
export function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void; reject: (reason: unknown) => void } {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** What `connect_integration` answers. */
export function connectReply(connection: IntegrationConnection, warning: string | null = null) {
  return { connection, warning };
}

/** The attempt id the screen sends with a sign-in. */
export const ATTEMPT_ID = /^[0-9a-f]{32}$/;
