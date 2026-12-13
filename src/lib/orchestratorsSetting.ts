/**
 * The beta "Enable orchestrators" setting. The Sessions area shows
 * orchestrators only while this and "Enable agents" are both on.
 *
 * The value lives in settings.json as `orchestrators_enabled`. A module
 * store shares it, so ticking the box in Settings updates the Sessions area
 * at once, the way `agentSessionsSetting.ts` does for agents. Until it is
 * read it is null, so callers can tell "not loaded yet" from "off".
 */

import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";

const FIELD = "orchestrators_enabled";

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
export async function loadOrchestratorsEnabled(): Promise<void> {
  const settings = await invoke<Record<string, unknown>>("read_settings");
  enabled = settings[FIELD] === true;
  notify();
}

/**
 * Save the setting. Reads the current settings first, so every other
 * setting is written back unchanged. Throws when the save fails, and the
 * shown value stays as it was.
 */
export async function setOrchestratorsEnabled(value: boolean): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await invoke("write_settings", { settings: { ...current, [FIELD]: value } });
  enabled = value;
  notify();
}

/** Whether the user turned on orchestrators, or null until the setting is read. */
export function useOrchestratorsEnabled(): boolean | null {
  return useSyncExternalStore(subscribe, () => enabled, () => null);
}

/** Test hook: forget the loaded value. */
export function resetOrchestratorsEnabledForTests(): void {
  enabled = null;
  notify();
}

// A settings.json that cannot be read shows orchestrators off here. The
// backend router keeps the value it last read until settings can be read
// again, so a router that was already running may keep running. Backend
// commands fail while settings cannot be read.
void loadOrchestratorsEnabled().catch((e: unknown) => {
  console.warn("[orchestratorsSetting] could not read the setting, so orchestrators stay off:", e);
  enabled = false;
  notify();
});
