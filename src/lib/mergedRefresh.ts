/**
 * Wraps an async list read so that at most one read runs at a time, with at
 * most one follow-up behind it.
 *
 * Each change event used to start its own read. Each read holds file
 * descriptors while it runs, so a burst of events could exhaust the app's
 * limit. Here, a call starts a read at once when none runs. While a read
 * runs, every call shares one follow-up. The follow-up starts when the
 * running read settles, so a caller's read always starts after its call.
 *
 * A read that rejects rejects only the callers that shared it, and the
 * follow-up still runs. A read that throws before it returns a promise counts
 * as a rejected read, so it does not stop later calls.
 *
 * @param read Reads the list and stores the result. The wrapper does not
 *   handle its errors. It passes them to the callers that shared the read.
 * @returns A function of the same type. Each call returns the promise of the
 *   read that will reflect it.
 */
export function mergedRefresh(read: () => Promise<void>): () => Promise<void> {
  /** The read in progress, or null. */
  let running: Promise<void> | null = null;
  /** The one follow-up that waits for `running` to settle, or null. */
  let followUp: Promise<void> | null = null;

  const start = (): Promise<void> => {
    // The read has started, so no follow-up waits any more.
    followUp = null;
    // The executor turns a synchronous throw into a rejection.
    const attempt = new Promise<void>((resolve) => resolve(read()));
    running = attempt;
    // Attached before any follow-up, so it runs first when the read settles.
    const settled = () => {
      if (running === attempt) running = null;
    };
    attempt.then(settled, settled);
    return attempt;
  };

  return () => {
    if (followUp !== null) return followUp;
    if (running !== null) {
      // Starts after `running` settles. A failed read starts it too.
      followUp = running.then(start, start);
      return followUp;
    }
    return start();
  };
}
