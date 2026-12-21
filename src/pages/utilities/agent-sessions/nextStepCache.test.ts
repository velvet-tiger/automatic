/**
 * The kept Next Step: a read keeps its step unless a later read kept one
 * or the step was forgotten after it started, and a read ahead of time
 * uses the command that saves nothing.
 */
import { afterEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import type { NextStep } from "./nextStep";
import { forgetNextStep, keepNextStep, keptNextStep, peekNextStep, startNextStepRead } from "./nextStepCache";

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
});
