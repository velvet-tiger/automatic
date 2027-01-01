import { useCallback, useEffect, useMemo, useState } from "react";
import { mergedRefresh } from "../../lib/mergedRefresh";
import { useIntegrationsChanged } from "../../lib/useIntegrations";
import { listKeyAccounts, toTaskError } from "./api";
import type { KeyAccounts, TaskError } from "./types";

/** The Linear accounts that have an API key, as a screen reads them. */
export interface LinearAccounts {
  /** Null until the first read succeeds. */
  accounts: KeyAccounts | null;
  /** Why the last read failed, or null. Accounts already read stay. */
  error: TaskError | null;
  /** Reads the accounts again. Never rejects. */
  reload: () => Promise<void>;
}

/** Reads the accounts on mount and after each change to one, on any screen. It reads no key. */
export function useLinearAccounts(): LinearAccounts {
  const [accounts, setAccounts] = useState<KeyAccounts | null>(null);
  const [error, setError] = useState<TaskError | null>(null);
  const read = useMemo(
    () =>
      mergedRefresh(async () => {
        setAccounts(await listKeyAccounts());
        setError(null);
      }),
    [],
  );
  const reload = useCallback(() => read().catch((raised: unknown) => setError(toTaskError(raised))), [read]);
  useEffect(() => void reload(), [reload]);
  useIntegrationsChanged(reload);
  return { accounts, error, reload };
}
