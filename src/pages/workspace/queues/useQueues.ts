import { useCallback, useEffect, useMemo, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { mergedRefresh } from "../../../lib/mergedRefresh";
import { QUEUES_CHANGED_EVENT, readQueues, type QueuesOverview } from "../../../lib/queues";

/** The queues, as the Queues area reads them. */
export interface QueuesState {
  /** Null until the first read succeeds. */
  overview: QueuesOverview | null;
  /** Why the last read failed, or null. Queues already read stay. */
  readError: string | null;
  /** Why changes cannot be followed, or null. */
  listenError: string | null;
  /** Read the queues again. Never rejects: a failure is in `readError`. */
  reload: () => Promise<void>;
}

/** Read the queues, and read them again after each change. A burst of changes shares one follow-up read. */
export function useQueues(): QueuesState {
  const [overview, setOverview] = useState<QueuesOverview | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [listenError, setListenError] = useState<string | null>(null);

  const read = useMemo(
    () =>
      mergedRefresh(async () => {
        setOverview(await readQueues());
        setReadError(null);
      }),
    [],
  );
  const reload = useCallback(() => read().catch((e: unknown) => setReadError(`Could not read the queues: ${String(e)}`)), [read]);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    void reload();
    listen(QUEUES_CHANGED_EVENT, () => void reload())
      .then((fn) => {
        if (!subscribed) {
          fn();
          return;
        }
        unlisten = fn;
        // A change between the first read and now sent an event nobody heard.
        void reload();
      })
      .catch((e: unknown) => setListenError(`Could not listen for queue changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [reload]);

  return { overview, readError, listenError, reload };
}
