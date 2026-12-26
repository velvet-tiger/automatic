/**
 * New session defaults: what a new agent chat starts with when its project
 * has no last pick. Set in Settings > Workspace.
 *
 * The value lives in settings.json as `agent_session_defaults`. A module
 * store shares it, so a change in Settings reaches an open new-session
 * screen at once. Until it is read it is null, so callers can tell "not
 * loaded yet" from the defaults themselves.
 */

import { useEffect, useMemo, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  DEFAULT_CHOICE,
  parseSessionDefaults,
  type AgentId,
  type ModelChoice,
  type SessionDefaults,
  type StartLayer,
} from "./agentSessions";

const FIELD = "agent_session_defaults";

let defaults: SessionDefaults | null = null;
/** The running read, so several screens share one. */
let loading: Promise<void> | null = null;
/** The last read failed, so `defaults` stays null until another one succeeds. */
let failed = false;
const subscribers = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

/** Read the defaults from settings.json and tell every subscriber. Throws when the read fails. */
export async function loadSessionDefaults(): Promise<void> {
  const settings = await invoke<Record<string, unknown>>("read_settings");
  defaults = parseSessionDefaults(settings[FIELD]);
  failed = false;
  notify();
}

/**
 * Save `next`. Reads the current settings first, so every other setting is
 * written back unchanged. Allow all is never saved. Throws when the save
 * fails, and the shared value stays as it was.
 */
export async function saveSessionDefaults(next: SessionDefaults): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await writeSessionDefaults(current, next);
}

/** Write `next` into the settings `current` and tell every subscriber. Allow all is never saved. */
async function writeSessionDefaults(current: Record<string, unknown>, next: SessionDefaults): Promise<void> {
  const safe: SessionDefaults = next.permission_mode === "allowAll" ? { ...next, permission_mode: "ask" } : next;
  await invoke("write_settings", { settings: { ...current, [FIELD]: safe } });
  defaults = safe;
  failed = false;
  notify();
}

/**
 * Save `choice` as the model and effort new `agent` chats start with,
 * leaving every other default as it is. Throws when the read or the save
 * fails.
 */
export async function saveAgentDefaultChoice(agent: AgentId, choice: ModelChoice): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await writeSessionDefaults(current, { ...parseSessionDefaults(current[FIELD]), [agent]: choice });
}

/** Clear `agent`'s model and effort default, so new chats use the CLI's own. Throws as {@link saveAgentDefaultChoice}. */
export function clearAgentDefaultChoice(agent: AgentId): Promise<void> {
  return saveAgentDefaultChoice(agent, DEFAULT_CHOICE);
}

/**
 * Save the work type the New session screen starts with, by id, leaving
 * every other default as it is. Throws as {@link saveAgentDefaultChoice}.
 */
export async function saveDefaultWorkType(id: string): Promise<void> {
  const current = await invoke<Record<string, unknown>>("read_settings");
  await writeSessionDefaults(current, { ...parseSessionDefaults(current[FIELD]), work_type: id });
}

/**
 * The saved defaults, or null until they are read. The first caller starts
 * the read. A read that fails is logged and leaves null, so new chats use
 * the built-in fallbacks.
 */
export function useSessionDefaults(): SessionDefaults | null {
  useEffect(() => {
    if (defaults !== null || loading !== null) return;
    loading = loadSessionDefaults()
      .catch((e: unknown) => {
        console.warn("[sessionDefaults] could not read the new session defaults:", e);
        failed = true;
        notify();
      })
      .finally(() => {
        loading = null;
      });
  }, []);
  return useSyncExternalStore(subscribe, () => defaults, () => null);
}

/**
 * True once the read that {@link useSessionDefaults} starts has ended, also
 * when it failed and the fallbacks apply.
 */
export function useSessionDefaultsSettled(): boolean {
  return useSyncExternalStore(subscribe, () => defaults !== null || failed, () => false);
}

/**
 * The layers that come after a project's last pick, in priority order, for
 * every place that picks a starting model, effort or mode. Today that is
 * only the Settings default, once read. A project's own defaults will go
 * first.
 */
export function useSessionStartLayers(): StartLayer[] {
  const defaults = useSessionDefaults();
  return useMemo(() => (defaults ? [defaults] : []), [defaults]);
}

/** Test hook: forget the loaded value. */
export function resetSessionDefaultsForTests(): void {
  defaults = null;
  loading = null;
  failed = false;
  notify();
}
