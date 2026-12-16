/**
 * How often the pull request list refreshes on its own: one rate while a
 * Pull Requests page is open, another while none is. Set in Settings >
 * Workspace.
 *
 * The rates live in settings.json as `pull_requests_refresh_open_minutes`
 * and `pull_requests_refresh_closed_minutes`, in minutes. Null means no
 * timed refresh. A missing field means the default. A module store shares
 * the rates, so a change in Settings reaches the background refresh at
 * once. Until they are read the store is null, so callers can tell "not
 * loaded yet" from "No refresh".
 */

import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";

/** Which rate: while a Pull Requests page is open, or while none is. */
export type RefreshWhen = "open" | "closed";

/** Minutes between refreshes, or null for no timed refresh. */
export type RefreshMinutes = number | null;

export interface PullRequestRefreshRates {
  open: RefreshMinutes;
  closed: RefreshMinutes;
}

const FIELDS: Record<RefreshWhen, string> = {
  open: "pull_requests_refresh_open_minutes",
  closed: "pull_requests_refresh_closed_minutes",
};

/** The rates a settings.json without the fields gets. Match `core::settings`. */
export const DEFAULT_REFRESH_RATES: PullRequestRefreshRates = { open: 5, closed: 30 };

let rates: PullRequestRefreshRates | null = null;
const subscribers = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

/**
 * One rate from settings.json. A missing field is the default and null is
 * no refresh. Anything else that is not a whole number of minutes above
 * zero is logged and read as the default, since the backend would not have
 * written it.
 */
function parseRate(raw: unknown, when: RefreshWhen): RefreshMinutes {
  if (raw === undefined) return DEFAULT_REFRESH_RATES[when];
  if (raw === null) return null;
  if (typeof raw === "number" && Number.isInteger(raw) && raw > 0) return raw;
  console.warn(`[pullRequestRefreshSetting] ${FIELDS[when]} is not a number of minutes, so the default applies:`, raw);
  return DEFAULT_REFRESH_RATES[when];
}

/** Both rates from a settings.json object. */
export function parseRefreshRates(settings: Record<string, unknown>): PullRequestRefreshRates {
  return { open: parseRate(settings[FIELDS.open], "open"), closed: parseRate(settings[FIELDS.closed], "closed") };
}

/** Read the rates from settings.json and tell every subscriber. Throws when the read fails. */
export async function loadPullRequestRefreshRates(): Promise<void> {
  const settings = await invoke<Record<string, unknown>>("read_settings");
  rates = parseRefreshRates(settings);
  notify();
}

/**
 * Save one rate. Reads the current settings first, so every other setting
 * is written back unchanged. Throws when the save fails, and the shared
 * value stays as it was.
 */
export async function setPullRequestRefreshMinutes(when: RefreshWhen, minutes: RefreshMinutes): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await invoke("write_settings", { settings: { ...current, [FIELDS[when]]: minutes } });
  rates = { ...(rates ?? parseRefreshRates(current)), [when]: minutes };
  notify();
}

/** The rates, or null until they are read. */
export function usePullRequestRefreshRates(): PullRequestRefreshRates | null {
  return useSyncExternalStore(subscribe, () => rates, () => null);
}

/** The rates now, for code outside React. Null until they are read. */
export function pullRequestRefreshRates(): PullRequestRefreshRates | null {
  return rates;
}

/** Test hook: forget the loaded rates. */
export function resetPullRequestRefreshRatesForTests(): void {
  rates = null;
  notify();
}

// A settings.json that cannot be read gets the app's own banner, and the
// next save reports the error. Meanwhile the default rates apply.
void loadPullRequestRefreshRates().catch((e: unknown) => {
  console.warn("[pullRequestRefreshSetting] could not read the refresh rates, so the defaults apply:", e);
  rates = DEFAULT_REFRESH_RATES;
  notify();
});
