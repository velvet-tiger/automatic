import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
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

/**
 * Reads the integrations on mount and after each background project update,
 * which is when accounts and project use change outside this screen.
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
  useProjectSweepFinished(() => void reload());

  return { items, error, reload };
}
