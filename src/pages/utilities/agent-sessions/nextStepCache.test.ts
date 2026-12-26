/**
 * The kept Next Step: a read keeps its step unless a later read kept one
 * or the step was forgotten after it started, and a read ahead of time
 * uses the command that saves nothing.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import type { NextStep } from "./nextStep";
import { forgetNextStep, keepNextStep, keptNextStep, noteMerged, peekNextStep, startNextStepRead, subscribeNextSteps } from "./nextStepCache";

const step = (aheadOfMain: number): NextStep => ({
  state: "unmerged",
  folder: "/work/app",
  inWorktree: true,
  branch: "fix/scroll",
  mainBranch: "main",
  uncommittedFiles: 0,
  beforeSessionFiles: [],
  aheadOfMain,
  sessionCommits: null,
  head: "50a2b9ea",
});

afterEach(() => {
  forgetNextStep("s1");
  resetInvokeMock();
});

describe("kept next step", () => {
  it("keeps the step of the read that started last", () => {
    const older = startNextStepRead();
    const newer = startNextStepRead();
    keepNextStep("s1", step(2), newer);
    keepNextStep("s1", step(1), older);
    expect(keptNextStep("s1")?.aheadOfMain).toBe(2);
  });

  it("does not keep a step from a read that started before it was forgotten", () => {
    const read = startNextStepRead();
    forgetNextStep("s1");
    keepNextStep("s1", step(1), read);
    expect(keptNextStep("s1")).toBeNull();
    keepNextStep("s1", step(3), startNextStepRead());
    expect(keptNextStep("s1")?.aheadOfMain).toBe(3);
  });

  it("reads ahead with the command that saves nothing", async () => {
    mockInvoke({ agent_session_peek_next_step: step(9) });
    await peekNextStep("s1");
    expect(invokeMock).toHaveBeenCalledWith("agent_session_peek_next_step", { sessionId: "s1" });
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_next_step", expect.anything());
    expect(keptNextStep("s1")?.aheadOfMain).toBe(9);
  });

  it("keeps nothing when the read fails", async () => {
    mockInvoke({ agent_session_peek_next_step: () => { throw new Error("no git"); } });
    await peekNextStep("s1");
    expect(keptNextStep("s1")).toBeNull();
  });

  it("does not let a read that started before a merge bring the unmerged step back", () => {
    keepNextStep("s1", step(1), startNextStepRead());
    const slow = startNextStepRead();
    noteMerged("s1", "fix/scroll", "main");
    keepNextStep("s1", step(1), slow);
    expect(keptNextStep("s1")).toMatchObject({ state: "merged", aheadOfMain: 0 });
    // A read that starts after the merge still has the last word.
    keepNextStep("s1", step(2), startNextStepRead());
    expect(keptNextStep("s1")).toMatchObject({ state: "unmerged", aheadOfMain: 2 });
  });

  it("does not let a read that started before a merge keep its step when none was kept", () => {
    const slow = startNextStepRead();
    noteMerged("s1", "fix/scroll", "main");
    keepNextStep("s1", step(1), slow);
    expect(keptNextStep("s1")).toBeNull();
  });

  it("tells watchers of a change, and not of an equal step", () => {
    const onChange = vi.fn();
    const stop = subscribeNextSteps(onChange);
    keepNextStep("s1", step(1), startNextStepRead());
    const first = keptNextStep("s1");
    keepNextStep("s1", step(1), startNextStepRead());
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(keptNextStep("s1")).toBe(first);
    noteMerged("s1", "fix/scroll", "main");
    expect(onChange).toHaveBeenCalledTimes(2);
    stop();
    forgetNextStep("s1");
    expect(onChange).toHaveBeenCalledTimes(2);
  });
});
