/**
 * The beta "Enable agent map" setting. The Workspace's All and group pages
 * show the Map area only while this and "Enable agents" are both on.
 *
 * The value lives in settings.json as `agent_map_enabled`. A module store
 * shares it, so ticking the box in Settings updates the Workspace at once,
 * the way `orchestratorsSetting.ts` does for orchestrators. Until it is
 * read it is null, so callers can tell "not loaded yet" from "off".
 */

import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";

const FIELD = "agent_map_enabled";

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
export async function loadAgentMapEnabled(): Promise<void> {
  const settings = await invoke<Record<string, unknown>>("read_settings");
  enabled = settings[FIELD] === true;
  notify();
}

/**
 * Save the setting. Reads the current settings first, so every other
 * setting is written back unchanged. Throws when the save fails, and the
 * shown value stays as it was.
 */
export async function setAgentMapEnabled(value: boolean): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await invoke("write_settings", { settings: { ...current, [FIELD]: value } });
  enabled = value;
  notify();
}

/** Whether the user turned on the agent map, or null until the setting is read. */
export function useAgentMapEnabled(): boolean | null {
  return useSyncExternalStore(subscribe, () => enabled, () => null);
}

/** Test hook: forget the loaded value. */
export function resetAgentMapEnabledForTests(): void {
  enabled = null;
  notify();
}

// A settings.json that cannot be read shows the map off.
void loadAgentMapEnabled().catch((e: unknown) => {
  console.warn("[agentMapSetting] could not read the setting, so the agent map stays off:", e);
  enabled = false;
  notify();
});
