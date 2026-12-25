import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import type { IntegrationChange } from "../../../../lib/projectIntegrationChanges";
import { ProjectLockNotice } from "./ProjectLock";

const change = (next: Partial<IntegrationChange>): IntegrationChange => ({
  phase: "idle",
  name: "Linear",
  startedAt: Date.now(),
  error: null,
  readError: null,
  reads: 0,
  ...next,
});

describe("ProjectLockNotice", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("puts the message in a status that was there before", () => {
    const { rerender } = render(<ProjectLockNotice projectKey="k" change={change({})} />);
    const status = screen.getByRole("status");
    expect(status).toBeEmptyDOMElement();
    rerender(<ProjectLockNotice projectKey="k" change={change({ phase: "running" })} />);
    expect(screen.getByRole("status")).toBe(status);
    expect(status).toHaveTextContent("Updating Linear… You can edit this project again in a moment.");
  });

  it("says after 30 seconds that the change is slow, counted from its start", () => {
    // The project is opened 20 seconds into the change.
    render(<ProjectLockNotice projectKey="k" change={change({ phase: "running", startedAt: Date.now() - 20_000 })} />);
    act(() => void vi.advanceTimersByTime(9_000));
    expect(screen.queryByText(/longer than usual/)).toBeNull();
    act(() => void vi.advanceTimersByTime(1_000));
    expect(screen.getByRole("status")).toHaveTextContent("This is taking longer than usual.");
  });
});
