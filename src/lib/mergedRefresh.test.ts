import { describe, expect, it, vi } from "vitest";
import { mergedRefresh } from "./mergedRefresh";

/** A read the test settles by hand. */
interface Gate {
  promise: Promise<void>;
  resolve: () => void;
  reject: (error: unknown) => void;
}

function gate(): Gate {
  let resolve: () => void = () => {};
  let reject: (error: unknown) => void = () => {};
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** A read that records each start, and waits on its own gate. */
function gatedRead() {
  const gates: Gate[] = [];
  const read = () => {
    const next = gate();
    gates.push(next);
    return next.promise;
  };
  return { gates, read, started: () => gates.length };
}

describe("mergedRefresh", () => {
  it("starts a read at once when none is running, and returns that read's promise", async () => {
    const reads = gatedRead();
    const refresh = mergedRefresh(reads.read);
    const first = refresh();
    expect(reads.started()).toBe(1);
    reads.gates[0].resolve();
    await expect(first).resolves.toBeUndefined();
  });

  it("starts one follow-up after the running read settles, shared by every call made meanwhile", async () => {
    const reads = gatedRead();
    const refresh = mergedRefresh(reads.read);
    const first = refresh();
    const second = refresh();
    const third = refresh();
    // A call made meanwhile starts no read of its own; the follow-up waits.
    expect(reads.started()).toBe(1);
    expect(second).toBe(third);
    reads.gates[0].resolve();
    await expect(first).resolves.toBeUndefined();
    await vi.waitFor(() => expect(reads.started()).toBe(2));
    reads.gates[1].resolve();
    await expect(second).resolves.toBeUndefined();
    await expect(third).resolves.toBeUndefined();
    expect(reads.started()).toBe(2);
  });

  it("runs at most one follow-up for any number of calls made while a read runs", async () => {
    const reads = gatedRead();
    const refresh = mergedRefresh(reads.read);
    refresh();
    for (let i = 0; i < 100; i += 1) refresh();
    expect(reads.started()).toBe(1);
    reads.gates[0].resolve();
    await vi.waitFor(() => expect(reads.started()).toBe(2));
    reads.gates[1].resolve();
    await new Promise((done) => setTimeout(done, 0));
    expect(reads.started()).toBe(2);
  });

  it("rejects only the callers of a failed read, and still runs the follow-up", async () => {
    const reads = gatedRead();
    const refresh = mergedRefresh(reads.read);
    const failing = refresh();
    const queued = refresh();
    reads.gates[0].reject(new Error("denied"));
    await expect(failing).rejects.toThrow("denied");
    await vi.waitFor(() => expect(reads.started()).toBe(2));
    reads.gates[1].resolve();
    await expect(queued).resolves.toBeUndefined();
  });

  it("does not wedge when a read throws before it returns a promise", async () => {
    let calls = 0;
    const refresh = mergedRefresh(() => {
      calls += 1;
      if (calls === 1) throw new Error("thrown at once");
      return Promise.resolve();
    });
    await expect(refresh()).rejects.toThrow("thrown at once");
    await expect(refresh()).resolves.toBeUndefined();
    expect(calls).toBe(2);
  });

  it("starts a new read after a follow-up settles", async () => {
    const reads = gatedRead();
    const refresh = mergedRefresh(reads.read);
    refresh();
    const queued = refresh();
    reads.gates[0].resolve();
    await vi.waitFor(() => expect(reads.started()).toBe(2));
    reads.gates[1].resolve();
    await queued;
    const later = refresh();
    expect(reads.started()).toBe(3);
    reads.gates[2].resolve();
    await expect(later).resolves.toBeUndefined();
  });
});
