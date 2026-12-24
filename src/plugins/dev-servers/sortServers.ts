import { uiText } from "../../lib/i18n";
// Sorting for the Tools "Servers" view (VEL-446). Kept pure so each order
// can be tested without rendering the page.

import type { DevServerStatus } from "./types";

export type ServerSortOrder = "alphabetical" | "recent" | "active";

export const SERVER_SORT_ORDERS: { value: ServerSortOrder; label: string }[] = [
  { value: "alphabetical", get label() { return uiText("Alphabetical"); } },
  { value: "recent", get label() { return uiText("Recent"); } },
  { value: "active", get label() { return uiText("Active first"); } },
];

/** localStorage key for the chosen order, per machine. */
export const SERVER_SORT_STORAGE_KEY = "automatic.devServers.sortOrder";

/** One project tile: its key, the name shown on it, and its servers. */
export interface ServerGroup {
  projectKey: string;
  label: string;
  servers: DevServerStatus[];
}

/** The stored order, or "alphabetical" when nothing valid is stored. */
export function parseServerSortOrder(raw: string | null): ServerSortOrder {
  return raw === "recent" || raw === "active" || raw === "alphabetical" ? raw : "alphabetical";
}

/** Reads the stored order. Storage can be unavailable, so a failure means the default. */
export function loadServerSortOrder(): ServerSortOrder {
  try {
    return parseServerSortOrder(localStorage.getItem(SERVER_SORT_STORAGE_KEY));
  } catch (err) {
    console.error("Could not read the Servers sort order:", err);
    return "alphabetical";
  }
}

/** Stores the order. A storage failure only loses the preference. */
export function saveServerSortOrder(order: ServerSortOrder): void {
  try {
    localStorage.setItem(SERVER_SORT_STORAGE_KEY, order);
  } catch (err) {
    console.error("Could not save the Servers sort order:", err);
  }
}

function compareNames(a: string, b: string): number {
  return a.localeCompare(b, undefined, { sensitivity: "base" });
}

/**
 * Milliseconds for the "Recent" order. A server started this session uses
 * its start time. Otherwise it falls back to when it was configured. A
 * server with neither sorts last.
 */
export function serverRecency(status: DevServerStatus): number {
  for (const value of [status.started_at, status.created_at]) {
    if (value) {
      const ms = Date.parse(value);
      if (!Number.isNaN(ms)) return ms;
    }
  }
  return Number.NEGATIVE_INFINITY;
}

function compareServers(a: DevServerStatus, b: DevServerStatus, order: ServerSortOrder): number {
  if (order === "recent") {
    const diff = serverRecency(b) - serverRecency(a);
    if (diff !== 0 && !Number.isNaN(diff)) return diff > 0 ? 1 : -1;
  } else if (order === "active" && a.running !== b.running) {
    return a.running ? -1 : 1;
  }
  return compareNames(a.name, b.name);
}

function groupRecency(group: ServerGroup): number {
  return Math.max(Number.NEGATIVE_INFINITY, ...group.servers.map(serverRecency));
}

function compareGroups(a: ServerGroup, b: ServerGroup, order: ServerSortOrder): number {
  if (order === "recent") {
    const diff = groupRecency(b) - groupRecency(a);
    if (diff !== 0 && !Number.isNaN(diff)) return diff > 0 ? 1 : -1;
  } else if (order === "active") {
    const aActive = a.servers.some((s) => s.running);
    const bActive = b.servers.some((s) => s.running);
    if (aActive !== bActive) return aActive ? -1 : 1;
  }
  return compareNames(a.label, b.label);
}

/**
 * Tiles and the servers inside each tile, in `order`:
 * - alphabetical: by project name, then server name, ignoring case.
 * - recent: newest start (else configured) time first; a tile ranks by its newest server.
 * - active: tiles with a running server first, running servers first in a tile; then by name.
 */
export function sortServerGroups(groups: ServerGroup[], order: ServerSortOrder): ServerGroup[] {
  return groups
    .map((group) => ({ ...group, servers: [...group.servers].sort((a, b) => compareServers(a, b, order)) }))
    .sort((a, b) => compareGroups(a, b, order));
}
