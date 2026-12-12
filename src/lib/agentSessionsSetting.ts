/**
 * The beta "Enable agents" setting, which shows each project's Sessions area in Workspace.
 *
 * The value lives in settings.json as `agent_sessions_enabled`. A module
 * store shares it, so ticking the box in Settings updates the top bar at
 * once, the way `usePlugin` does for plugins. Until it is read it is null,
 * so callers can tell "not loaded yet" from "off".
 */

import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";

const FIELD = "agent_sessions_enabled";

let enabled: boolean | null = null;
const subscribers = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

/** Read the setting from settings.json and tell every subscriber. */
export async function loadAgentSessionsEnabled(): Promise<void> {
  const settings = await invoke<Record<string, unknown>>("read_settings");
  enabled = settings[FIELD] === true;
  notify();
}

/**
 * Save the setting. Reads the current settings first, so every other
 * setting is written back unchanged. Throws when the save fails, and the
 * shown value stays as it was.
 */
export async function setAgentSessionsEnabled(value: boolean): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await invoke("write_settings", { settings: { ...current, [FIELD]: value } });
  enabled = value;
  notify();
}

/** Whether the user turned on agents, or null until the setting is read. */
export function useAgentSessionsEnabled(): boolean | null {
  return useSyncExternalStore(subscribe, () => enabled, () => null);
}

/** Test hook: forget the loaded value. */
export function resetAgentSessionsEnabledForTests(): void {
  enabled = null;
  notify();
}

// A settings.json that cannot be read gets the app's own banner, and the
// next save reports the error. Meanwhile the beta stays off.
void loadAgentSessionsEnabled().catch((e: unknown) => {
  console.warn("[agentSessionsSetting] could not read the setting, so agents stay off:", e);
  enabled = false;
  notify();
});
