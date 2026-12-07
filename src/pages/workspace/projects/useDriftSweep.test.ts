import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../test/tauriMock";
import { DRIFT_SWEEP_INTERVAL_MS, isSweepDue, msUntilSweepDue, projectsWithoutResult, resultsFor } from "./driftSweep";
import { clearDriftSweepCache, useDriftSweep } from "./useDriftSweep";
import { driftChecked } from "./helpers";

describe("drift sweep throttle rules (VEL-505)", () => {
  it("is due when no sweep has finished yet", () => {
    expect(isSweepDue(null, 1_000)).toBe(true);
    expect(msUntilSweepDue(null, 1_000)).toBe(0);
  });

  it("waits five minutes after the last sweep finished", () => {
    expect(DRIFT_SWEEP_INTERVAL_MS).toBe(300_000);
    expect(isSweepDue(0, DRIFT_SWEEP_INTERVAL_MS - 1)).toBe(false);
    expect(msUntilSweepDue(0, 60_000)).toBe(DRIFT_SWEEP_INTERVAL_MS - 60_000);
    expect(isSweepDue(0, DRIFT_SWEEP_INTERVAL_MS)).toBe(true);
    expect(msUntilSweepDue(0, DRIFT_SWEEP_INTERVAL_MS * 2)).toBe(0);
  });

  it("lists only projects with no result that are not read-only", () => {
    expect(
      projectsWithoutResult(["a", "b", "c", "d"], { a: driftChecked(false) }, new Set(["c"])),
    ).toEqual(["b", "d"]);
  });

  it("drops results for projects no longer listed, and keeps the object when none are", () => {
    const results = { a: driftChecked(false), b: driftChecked(true) };
    expect(resultsFor(results, ["a"])).toEqual({ a: driftChecked(false) });
    expect(resultsFor(results, ["a", "b", "c"])).toBe(results);
  });
});

const checked = (): string[] =>
  invokeMock.mock.calls
    .filter((c) => c[0] === "check_project_drift")
    .map((c) => String((c[1] as InvokeArgs)?.name));

/** Lets the sweep's checks and pauses run under fake timers. */
async function settle(): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1_000);
  });
}

describe("useDriftSweep (VEL-505)", () => {
  const noReadOnly = new Set<string>();

  beforeEach(() => {
    vi.useFakeTimers();
    clearDriftSweepCache();
    resetInvokeMock();
    mockInvoke({ check_project_drift: JSON.stringify({ drifted: false, agents: [] }) });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("checks every project on first open", async () => {
    const { result } = renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    await settle();
    expect(checked()).toEqual(["a", "b"]);
    expect(result.current.driftByProject).toEqual({ a: driftChecked(false), b: driftChecked(false) });
    expect(result.current.sweeping).toBe(false);
    expect(result.current.lastSweepAt).not.toBeNull();
  });

  it("shows the last results and does not check again when reopened within five minutes", async () => {
    const first = renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    await settle();
    first.unmount();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(DRIFT_SWEEP_INTERVAL_MS - 10_000);
    });

    const second = renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    expect(second.result.current.driftByProject).toEqual({ a: driftChecked(false), b: driftChecked(false) });
    await settle();
    expect(checked()).toEqual(["a", "b"]);
  });

  it("checks every project again when reopened after five minutes", async () => {
    const first = renderHook(() => useDriftSweep(["a"], noReadOnly));
    await settle();
    first.unmount();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(DRIFT_SWEEP_INTERVAL_MS);
    });

    renderHook(() => useDriftSweep(["a"], noReadOnly));
    await settle();
    expect(checked()).toEqual(["a", "a"]);
  });

  it("sweeps again every five minutes while open, never sooner", async () => {
    renderHook(() => useDriftSweep(["a"], noReadOnly));
    await settle();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(DRIFT_SWEEP_INTERVAL_MS - 2_000);
    });
    expect(checked()).toEqual(["a"]);
    await settle();
    await settle();
    expect(checked()).toEqual(["a", "a"]);
  });

  it("checks only a newly added project between sweeps", async () => {
    const { rerender } = renderHook(({ projects }) => useDriftSweep(projects, noReadOnly), {
      initialProps: { projects: ["a"] },
    });
    await settle();
    rerender({ projects: ["a", "b"] });
    await settle();
    expect(checked()).toEqual(["a", "b"]);
  });

  it("refresh checks every project at once and reports that it is busy", async () => {
    const { result } = renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    await settle();
    act(() => result.current.refresh());
    expect(result.current.sweeping).toBe(true);
    await settle();
    expect(checked()).toEqual(["a", "b", "a", "b"]);
    expect(result.current.sweeping).toBe(false);
  });

  it("a sweep stopped by leaving the Workspace leaves the next one due", async () => {
    const first = renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    // Leave after the first check, during the pause before the second.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    first.unmount();
    await settle();
    expect(checked()).toEqual(["a"]);

    renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    await settle();
    expect(checked()).toEqual(["a", "a", "b"]);
  });

  it("never checks read-only projects and drops their old results", async () => {
    const first = renderHook(() => useDriftSweep(["a", "b"], noReadOnly));
    await settle();
    first.unmount();

    const { result } = renderHook(() => useDriftSweep(["a", "b"], new Set(["b"])));
    await settle();
    expect(result.current.driftByProject).toEqual({ a: driftChecked(false) });
    act(() => result.current.refresh());
    await settle();
    expect(checked()).toEqual(["a", "b", "a"]);
  });

  it("never lets an older reply overwrite a result a sync wrote while the check ran", async () => {
    let answer: (raw: string) => void = () => undefined;
    invokeMock.mockImplementation(
      (cmd: string) =>
        cmd === "check_project_drift"
          ? new Promise<string>((resolve) => {
              answer = resolve;
            })
          : Promise.resolve(undefined),
    );
    const { result } = renderHook(() => useDriftSweep(["a"], noReadOnly));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(checked()).toEqual(["a"]);
    // The sync finishes and writes its result before the check replies.
    act(() => result.current.setDriftByProject((prev) => ({ ...prev, a: driftChecked(false) })));
    await act(async () => answer(JSON.stringify({ drifted: true, agents: [] })));
    await settle();
    expect(result.current.driftByProject).toEqual({ a: driftChecked(false) });
  });

  it("checks a project removed and added again under the same key", async () => {
    const { rerender } = renderHook(({ projects }) => useDriftSweep(projects, noReadOnly), {
      initialProps: { projects: ["a", "b"] },
    });
    await settle();
    rerender({ projects: ["a"] });
    await settle();
    rerender({ projects: ["a", "b"] });
    await settle();
    expect(checked()).toEqual(["a", "b", "b"]);
  });

  it("counts the five minutes from when a long sweep finishes", async () => {
    let calls = 0;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd !== "check_project_drift") return Promise.resolve(undefined);
      calls += 1;
      // The first sweep's check takes two minutes.
      return calls === 1
        ? new Promise<string>((resolve) => setTimeout(() => resolve(JSON.stringify({ drifted: false })), 120_000))
        : Promise.resolve(JSON.stringify({ drifted: false }));
    });
    renderHook(() => useDriftSweep(["a"], noReadOnly));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(120_000 + DRIFT_SWEEP_INTERVAL_MS - 1_000);
    });
    expect(checked()).toEqual(["a"]);
    await settle();
    await settle();
    expect(checked()).toEqual(["a", "a"]);
  });

  it("keeps results written directly, such as after a sync", async () => {
    const first = renderHook(() => useDriftSweep(["a"], noReadOnly));
    await settle();
    act(() => first.result.current.setDriftByProject((prev) => ({ ...prev, a: driftChecked(true) })));
    first.unmount();

    const second = renderHook(() => useDriftSweep(["a"], noReadOnly));
    expect(second.result.current.driftByProject).toEqual({ a: driftChecked(true) });
  });
});
