import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { onSignInSettled } from "./integrationSignIns";
import type { Integration } from "./integrations";
import { mergedRefresh } from "./mergedRefresh";
import { useProjectSweepFinished } from "./projectSweeps";

/** The installed integrations, as a screen reads them. */
export interface IntegrationsList {
  /** Null until the first read succeeds. */
  items: Integration[] | null;
  /** Why the last read failed, or null. Items already read stay. */
  error: string | null;
  /** Reads the list again. Never rejects: a failure is in `error`. */
  reload: () => Promise<void>;
}

/** Sent when an account, an attachment or an active copy has changed. It has no payload. */
export const INTEGRATIONS_CHANGED_EVENT = "integrations-changed";

/** Calls `onChanged` after each change to an integration, here or on another screen. */
export function useIntegrationsChanged(onChanged: () => void | Promise<void>): void {
  const latest = useRef(onChanged);
  latest.current = onChanged;
  useEffect(() => {
    const unlisten = listen(INTEGRATIONS_CHANGED_EVENT, () => void latest.current());
    const forget = onSignInSettled(() => latest.current());
    return () => {
      forget();
      unlisten.then((fn) => fn());
    };
  }, []);
}

/**
 * Reads the integrations on mount, after each change to one, and after each
 * background project update.
 */
export function useIntegrations(): IntegrationsList {
  const [items, setItems] = useState<Integration[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const read = useMemo(
    () =>
      mergedRefresh(async () => {
        setItems(await invoke<Integration[]>("list_integrations"));
        setError(null);
      }),
    [],
  );
  const reload = useCallback(
    () => read().catch((err: unknown) => setError(`Integrations could not be loaded: ${err}`)),
    [read],
  );

  useEffect(() => void reload(), [reload]);
  useIntegrationsChanged(reload);
  useProjectSweepFinished(() => void reload());

  return { items, error, reload };
}
