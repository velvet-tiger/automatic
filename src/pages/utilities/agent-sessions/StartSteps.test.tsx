/**
 * The start-up steps under the new session's message box: each step's
 * state and time, the header, Details, and the actions a start offers.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import StartSteps from "./StartSteps";
import {
  beginStep,
  cancelRemaining,
  failStep,
  finishStep,
  formatStepTime,
  newStartProgress,
  requestCancel,
  skipStep,
  waitOnStep,
  type StartProgress,
} from "./startProgress";

const T0 = 1_000_000;

/** Frame A: the files skipped, the checkout done in 292ms, the config copying. */
function copyingConfig(): StartProgress {
  let p = newStartProgress(T0);
  p = skipStep(p, "files", "none");
  p = beginStep(p, "checkout", T0);
  p = finishStep(p, "checkout", T0 + 292);
  p = { ...p, worktree: { folder: "/work/app/.automatic/worktrees/session-1", branch: "session/1" } };
  return beginStep(p, "config", T0 + 300);
}

function rowOf(step: string): HTMLElement {
  const row = document.querySelector<HTMLElement>(`[data-step="${step}"]`);
  if (row === null) throw new Error(`no row for ${step}`);
  return row;
}

function show(
  progress: StartProgress,
  handlers: { onRetry?: () => void; onCancel?: () => void; retryBlocked?: string | null; folder?: string | null } = {},
) {
  return render(
    <StartSteps
      progress={progress}
      folder={handlers.folder === undefined ? "/work/app" : handlers.folder}
      onRetry={handlers.onRetry ?? (() => {})}
      retryBlocked={handlers.retryBlocked ?? null}
      onCancel={handlers.onCancel ?? (() => {})}
    />,
  );
}

describe("StartSteps", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("names the running step, times it, and lists the others in order", () => {
    vi.useFakeTimers();
    vi.setSystemTime(T0 + 600);
    show(copyingConfig());

    expect(screen.getByRole("status")).toHaveTextContent("Starting session…Copying agent config");
    expect(Array.from(document.querySelectorAll("[data-step]")).map((r) => r.getAttribute("data-step"))).toEqual([
      "files",
      "checkout",
      "config",
      "trust",
      "start",
      "send",
    ]);
    expect(rowOf("files")).toHaveAttribute("data-state", "skipped");
    expect(rowOf("files")).toHaveTextContent("Check attached filesnone");
    expect(rowOf("checkout")).toHaveTextContent("Check out files292ms");
    expect(rowOf("config")).toHaveAttribute("data-state", "running");
    expect(rowOf("config")).toHaveTextContent("Copy agent config0.3s");
    expect(rowOf("trust")).toHaveAttribute("data-state", "pending");
    expect(screen.getByText("0.6s")).toBeTruthy();

    // The running time and the total move on.
    act(() => vi.advanceTimersByTime(500));
    expect(rowOf("config")).toHaveTextContent("Copy agent config0.8s");
    expect(screen.getByText("1.1s")).toBeTruthy();
  });

  it("offers Cancel only before Start agent begins", () => {
    const onCancel = vi.fn();
    const view = show(copyingConfig(), { onCancel });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("button", { name: /Try again|Start again/ })).toBeNull();

    // Once asked, the running step finishes first, and Cancel goes.
    view.rerender(
      <StartSteps progress={requestCancel(copyingConfig())} folder="/work/app" onRetry={() => {}} retryBlocked={null} onCancel={onCancel} />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Cancelling…Copying agent config");
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();

    let started = finishStep(copyingConfig(), "config", T0 + 900);
    started = finishStep(beginStep(started, "trust", T0 + 900), "trust", T0 + 950, "trusted");
    started = beginStep(started, "start", T0 + 950);
    view.rerender(<StartSteps progress={started} folder="/work/app" onRetry={() => {}} retryBlocked={null} onCancel={onCancel} />);
    expect(rowOf("trust")).toHaveTextContent("Check folder trusttrusted");
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  });

  it("marks the trust step as waiting while the folder is reviewed", () => {
    let p = finishStep(copyingConfig(), "config", T0 + 900);
    p = waitOnStep(beginStep(p, "trust", T0 + 900), "trust", T0 + 1100);
    show(p);
    expect(screen.getByRole("status")).toHaveTextContent("Starting session…Waiting for you");
    expect(rowOf("trust")).toHaveAttribute("data-state", "waiting");
    expect(rowOf("trust")).toHaveTextContent("needs your review");
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    expect(screen.getByText("1.1s")).toBeTruthy();
  });

  it("shows a failed step's error, and Try again", () => {
    const onRetry = vi.fn();
    let p = finishStep(copyingConfig(), "config", T0 + 900);
    p = finishStep(beginStep(p, "trust", T0 + 900), "trust", T0 + 950, "trusted");
    p = failStep(beginStep(p, "start", T0 + 950), "start", T0 + 2400, "Claude Code is not signed in.");
    show(p, { onRetry });

    expect(screen.getByRole("status")).toHaveTextContent("Session did not start");
    expect(rowOf("start")).toHaveAttribute("data-state", "failed");
    expect(rowOf("start")).toHaveTextContent("Start agentfailed");
    expect(rowOf("start")).toHaveTextContent("Claude Code is not signed in.");
    expect(rowOf("send")).toHaveAttribute("data-state", "pending");
    expect(screen.getByText("2.4s")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("shows the steps a cancel left out, and Start again", () => {
    const onRetry = vi.fn();
    const p = cancelRemaining(finishStep(copyingConfig(), "config", T0 + 820), T0 + 820);
    show(p, { onRetry });

    expect(screen.getByRole("status")).toHaveTextContent("Start cancelled");
    expect(rowOf("config")).toHaveTextContent("Copy agent config520ms");
    for (const step of ["trust", "start", "send"]) {
      expect(rowOf(step)).toHaveAttribute("data-state", "skipped");
      expect(rowOf(step)).toHaveTextContent("cancelled");
    }
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Start again" }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("lists the worktree, branch and each step's warnings in Details", () => {
    const warning = "git may list the worktree as an untracked folder in the main checkout.";
    show(finishStep(copyingConfig(), "config", T0 + 900, null, [warning]));
    expect(rowOf("config")).toHaveTextContent("Copy agent config1 warning");

    const details = screen.getByRole("button", { name: "Details" });
    expect(details).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText(/Worktree:/)).toBeNull();
    fireEvent.click(details);
    expect(details).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("/work/app/.automatic/worktrees/session-1")).toBeTruthy();
    expect(screen.getByText("session/1")).toBeTruthy();
    expect(screen.getByText(`Copy agent config: ${warning}`)).toBeTruthy();

    fireEvent.click(details);
    expect(screen.queryByText(/Worktree:/)).toBeNull();
  });

  it("shows the skipped worktree steps and the project folder without a worktree", () => {
    let p = skipStep(newStartProgress(T0), "files", "none");
    p = skipStep(skipStep(p, "checkout", "no worktree"), "config", "no worktree");
    show(beginStep(p, "trust", T0));
    expect(rowOf("checkout")).toHaveTextContent("Check out filesno worktree");
    expect(rowOf("config")).toHaveTextContent("Copy agent configno worktree");
    fireEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(screen.getByText("/work/app")).toBeTruthy();
  });
});

describe("StartSteps without a message or a worktree yet", () => {
  it("turns Start again off while it cannot start", () => {
    const onRetry = vi.fn();
    show(cancelRemaining(newStartProgress(T0), T0 + 10), { onRetry, retryBlocked: "Write a message to start the session." });
    const again = screen.getByRole("button", { name: "Start again" });
    expect(again).toBeDisabled();
    expect(again).toHaveAttribute("title", "Write a message to start the session.");
    fireEvent.click(again);
    expect(onRetry).not.toHaveBeenCalled();
  });

  it("does not name the project folder for a worktree not checked out yet", () => {
    const p = failStep(beginStep(skipStep(newStartProgress(T0), "files", "none"), "checkout", T0), "checkout", T0 + 5, "git said no");
    show(p, { folder: null });
    fireEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(screen.getByText("No worktree yet.")).toBeTruthy();
    expect(screen.queryByText(/Folder:/)).toBeNull();
  });
});

describe("formatStepTime", () => {
  it("gives milliseconds under a second, then seconds", () => {
    expect(formatStepTime(292.4)).toBe("292ms");
    expect(formatStepTime(999)).toBe("999ms");
    expect(formatStepTime(1000)).toBe("1.0s");
    expect(formatStepTime(2440)).toBe("2.4s");
  });
});
