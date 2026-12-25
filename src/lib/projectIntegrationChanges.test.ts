import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, renderHook } from "@testing-library/react";
import {
  changeProjectIntegrations,
  integrationRead,
  integrationsChanging,
  isBusy,
  isLocked,
  resetIntegrationChanges,
  retryIntegrationRead,
  useIntegrationChange,
  useReportUnsaved,
} from "./projectIntegrationChanges";
import { projectSaveKey, takeSaveTurn } from "./projectSaves";
import { deferred } from "../test/integrationFixtures";

const KEY = "key-alpha";
const change = (action: () => Promise<unknown>) => changeProjectIntegrations(KEY, "Linear", "Linear could not be added", action);
const watch = () => renderHook(() => useIntegrationChange(KEY)).result;
const later = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

describe("changeProjectIntegrations", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    cleanup();
    resetIntegrationChanges();
    vi.useRealTimers();
  });

  it("locks the project until it has been read again, and never before", async () => {
    const command = deferred<void>();
    const state = watch();
    const done = change(() => command.promise);
    await later(0);
    expect(isLocked(state.current)).toBe(true);
    expect(integrationRead(KEY)).toBeNull();
    // No time unlocks it while the command can still write.
    await later(3_600_000);
    expect(integrationsChanging(KEY)).toBe(true);
    command.resolve();
    await later(0);
    expect(await done).toBe(true);
    expect([isBusy(state.current), isLocked(state.current)]).toEqual([false, true]);
    act(() => integrationRead(KEY)!());
    expect(state.current).toMatchObject({ phase: "idle", error: null });
  });

  it("waits for edits to be saved, and gives up when they stay unsaved", async () => {
    const action = vi.fn(async () => {});
    const editor = renderHook(({ edits }) => useReportUnsaved(KEY, edits), { initialProps: { edits: true } });
    const state = watch();
    const saved = change(action);
    await later(1000);
    expect(action).not.toHaveBeenCalled();
    expect([isBusy(state.current), isLocked(state.current)]).toEqual([true, false]);
    editor.rerender({ edits: false });
    await later(100);
    expect(await saved).toBe(true);
    expect(action).toHaveBeenCalledTimes(1);
    act(() => integrationRead(KEY)!());

    editor.rerender({ edits: true });
    const refused = change(action);
    await later(11_000);
    expect(await refused).toBe(false);
    expect(action).toHaveBeenCalledTimes(1);
    expect(state.current).toMatchObject({
      phase: "idle",
      error: "Linear could not be added: the project has changes that are not saved. Save them, then try again.",
    });
  });

  it("reads the project only after a save that queued up during the command", async () => {
    const command = deferred<void>();
    const state = watch();
    void change(() => command.promise);
    await later(0);
    const turn = takeSaveTurn(projectSaveKey(KEY));
    command.resolve();
    await later(0);
    expect(state.current.phase).toBe("running");
    (await turn)();
    await later(0);
    expect(state.current.phase).toBe("reading");
  });

  it("ignores the end of a read that another one replaced", async () => {
    const state = watch();
    void change(async () => {});
    await later(0);
    const first = integrationRead(KEY)!;
    act(() => first("disk error"));
    expect(state.current.readError).toBe("disk error");
    act(() => retryIntegrationRead(KEY));
    act(() => first());
    expect(isLocked(state.current)).toBe(true);
    act(() => integrationRead(KEY)!());
    expect(isLocked(state.current)).toBe(false);
  });

  it("runs one change to a project at a time", async () => {
    const command = deferred<void>();
    const second = vi.fn(async () => {});
    void change(() => command.promise);
    await later(0);
    expect(await change(second)).toBe(false);
    expect(second).not.toHaveBeenCalled();
    command.resolve();
    await later(0);
  });
});
