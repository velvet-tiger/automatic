/**
 * Integrations as `list_integrations` returns them, and what the screens work
 * out from them. The types mirror `core::integrations::view`.
 */
import type { McpConnectionState, McpConnectionStatus } from "../components/McpConnectionBadge";

/** One remote MCP server an integration sets up. */
export interface IntegrationServer {
  name: string;
  url: string;
  needs_sign_in: boolean;
}

/** One skill an integration sets up. */
export interface IntegrationSkill {
  name: string;
  description: string;
}

/** One way to sign in. `none` means the servers are open. */
export interface IntegrationSignIn {
  method: "mcp_oauth" | "none";
  scopes: string[] | null;
}

/** An account the user connected. `server` is the MCP server that holds its sign-in. */
export interface IntegrationConnection {
  id: string;
  label: string;
  server: string;
  /** The user picked a server they already had. Automatic did not create it. */
  adopted: boolean;
  status: McpConnectionStatus;
}

/** A project that uses an integration, and the account it uses. */
export interface IntegrationProjectUse {
  name: string;
  local_key: string | null;
  connection_id: string | null;
}

/**
 * A newer version that waits for approval. `digest` names the exact content
 * the user reviewed, so approving cannot accept a later change.
 */
export interface IntegrationUpdate {
  version: string;
  changes: string[];
  digest: string;
}

/** One installed integration. */
export interface Integration {
  id: string;
  name: string;
  provider: string;
  description: string;
  /** Brand domain, such as "linear.app". */
  icon: string;
  docs_url: string | null;
  version: string;
  category: string;
  servers: IntegrationServer[];
  skills: IntegrationSkill[];
  /** Rule machine names. */
  rules: string[];
  sign_in: IntegrationSignIn[];
  connections: IntegrationConnection[];
  /** Servers the user already has that point at the same service. */
  adoptable: { server: string }[];
  projects: IntegrationProjectUse[];
  update: IntegrationUpdate | null;
}

/** Whether the integration only works with a connected account. */
export function needsAccount(item: Integration): boolean {
  return item.sign_in.some((option) => option.method === "mcp_oauth");
}

/**
 * Whether the user has taken the integration up: it is ready without an
 * account, it has an account, or a project uses it.
 */
export function isAdded(item: Integration): boolean {
  return !needsAccount(item) || item.connections.length > 0 || item.projects.length > 0;
}

function counted(count: number, one: string): string[] {
  return count === 0 ? [] : [`${count} ${one}${count === 1 ? "" : "s"}`];
}

/** What an integration holds, as short facts: "1 MCP server", "2 skills". */
export function partFacts(item: Integration): string[] {
  return [
    ...counted(item.servers.length, "MCP server"),
    ...counted(item.skills.length, "skill"),
    ...counted(item.rules.length, "rule"),
  ];
}

/** "a", "a and b", "a, b and c". */
export function joinWords(words: readonly string[]): string {
  if (words.length < 2) return words.join("");
  return `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`;
}

const SIGN_IN_AGAIN_STATES: ReadonlySet<McpConnectionState> = new Set([
  "sign_in_needed",
  "token_expired",
  "token_rejected",
]);

const HEALTHY_STATES: ReadonlySet<McpConnectionState> = new Set(["signed_in", "api_key", "open"]);

/** Whether a new sign-in would fix the account. */
export function needsSignInAgain(status: McpConnectionStatus): boolean {
  return SIGN_IN_AGAIN_STATES.has(status.state);
}

/** Whether the account works, as far as the last check knows. */
export function isHealthy(status: McpConnectionStatus): boolean {
  return HEALTHY_STATES.has(status.state);
}

/** The account to show for the whole integration: one to sign in again, then any other fault, then the first. */
export function accountToShow(connections: readonly IntegrationConnection[]): IntegrationConnection | undefined {
  return (
    connections.find((account) => needsSignInAgain(account.status)) ??
    connections.find((account) => !isHealthy(account.status)) ??
    connections[0]
  );
}

/** `items` with each account's newer live check result, keyed by server name. */
export function withLiveStatus(
  items: readonly Integration[],
  live: Readonly<Record<string, McpConnectionStatus>>,
): Integration[] {
  return items.map((item) => ({
    ...item,
    connections: item.connections.map((account) => ({ ...account, status: live[account.server] ?? account.status })),
  }));
}

/**
 * `base`, or `base 2`, `base 3` and so on when an account already has the
 * name. The backend refuses a repeated name and ignores case.
 */
export function freeAccountName(base: string, connections: readonly IntegrationConnection[]): string {
  const taken = new Set(connections.map((account) => account.label.trim().toLowerCase()));
  let name = base;
  for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${base} ${n}`;
  return name;
}

/** A readable name for a rule that only has a machine name: "linear-basics" is "Linear basics". */
export function readableName(machineName: string): string {
  const words = machineName.replace(/[-_]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** Whether `item` matches a search on its name, provider, category or description. */
export function matchesIntegrationSearch(item: Integration, query: string): boolean {
  const text = `${item.name} ${item.provider} ${item.category} ${item.description}`.toLowerCase();
  return text.includes(query.trim().toLowerCase());
}
