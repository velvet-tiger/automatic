import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SubagentGroup, { revealSubagent } from "./SubagentGroup";
import type { SubagentEntry } from "../../../lib/agentSessions";

const NOW = 1_000_000;

function subagent(fields: Partial<SubagentEntry>): SubagentEntry {
  const startedAtMs = fields.startedAtMs ?? NOW - 46_000;
  return {
    kind: "subagent",
    entries: [],
    subagentId: "a",
    toolCallId: null,
    title: "Province table",
    agentType: null,
    activity: null,
    report: "",
    usage: null,
    model: null,
    status: "running",
    startedAtMs,
    runStartedAtMs: startedAtMs,
    finishedRunsMs: 0,
    endedAtMs: null,
    ...fields,
  };
}

describe("SubagentGroup", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
  });
  afterEach(() => vi.useRealTimers());

  it("shows how many subagents work, what each does, and for how long", () => {
    render(
      <SubagentGroup
        subagents={[
          subagent({ subagentId: "a", activity: "cat src/content/catalog.ts" }),
          subagent({ subagentId: "b", title: "Province navigation", startedAtMs: NOW - 39_000 }),
          subagent({ subagentId: "c", title: "Browser", status: "completed", endedAtMs: NOW - 10_000, finishedRunsMs: 36_000 }),
        ]}
      />,
    );
    expect(screen.getByText("3 subagents")).toBeTruthy();
    expect(screen.getByText("2 working")).toBeTruthy();
    expect(screen.getByText("cat src/content/catalog.ts")).toBeTruthy();
    expect(screen.getAllByText("Running")).toHaveLength(2);
    expect(screen.getByText("Done")).toBeTruthy();
    expect(screen.getAllByText("46s")).toHaveLength(2); // header and first row
    expect(screen.getByText("39s")).toBeTruthy();
    expect(screen.getByText("36s")).toBeTruthy();
  });

  it("ticks while a subagent runs", () => {
    render(<SubagentGroup subagents={[subagent({})]} />);
    expect(screen.getAllByText("46s")).toHaveLength(2);
    act(() => vi.advanceTimersByTime(2_000));
    expect(screen.getAllByText("48s")).toHaveLength(2);
  });

  it("collapses to the header", () => {
    render(<SubagentGroup subagents={[subagent({ status: "completed", endedAtMs: NOW })]} />);
    expect(screen.getByText("All finished")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { expanded: true }));
    expect(screen.queryByText("Province table")).toBeNull();
  });

  it("shows the work a resumed subagent did, not the time since it first started", () => {
    render(
      <SubagentGroup
        subagents={[
          subagent({
            status: "completed",
            startedAtMs: NOW - 600_000,
            runStartedAtMs: NOW - 600_000,
            finishedRunsMs: 70_000,
            endedAtMs: NOW - 100_000,
          }),
        ]}
      />,
    );
    expect(screen.getByText("1m 10s")).toBeTruthy();
  });

  it("shows no time for a subagent whose end is not known", () => {
    render(<SubagentGroup subagents={[subagent({ status: "stopped" })]} />);
    expect(screen.getByText("Stopped")).toBeTruthy();
    expect(screen.queryAllByText(/^\d+s$/)).toHaveLength(0);
  });

  it("shows a subagent's usage on its row, and the model above its reply", () => {
    render(
      <SubagentGroup
        subagents={[
          subagent({
            subagentId: "a",
            status: "completed",
            endedAtMs: NOW,
            usage: { totalTokens: 34_312, toolUses: 2 },
            model: "claude-haiku-5-5",
            report: "Three files.",
          }),
        ]}
      />,
    );
    expect(screen.getByText("34k tok · 2 tools")).toBeTruthy();
    expect(screen.getByText("Model: Haiku 5.5")).toBeTruthy();
    expect(screen.queryByText("claude-haiku-5-5")).toBeNull();
  });

  it("shows no usage while Claude has not reported it", () => {
    render(<SubagentGroup subagents={[subagent({ subagentId: "a", usage: null, model: null })]} />);
    expect(screen.queryByText(/ tok · /)).toBeNull();
  });
});

describe("revealSubagent", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
    Element.prototype.scrollIntoView = vi.fn();
  });
  afterEach(() => vi.useRealTimers());

  it("opens the subagent's row and scrolls to it", () => {
    const { container } = render(
      <SubagentGroup subagents={[subagent({ subagentId: "a" }), subagent({ subagentId: "b", title: "Other" })]} />,
    );
    expect(revealSubagent(container, "b")).toBe(true);
    const row = container.querySelector<HTMLDetailsElement>("details[data-subagent-id='b']");
    expect(row?.open).toBe(true);
    expect(row?.scrollIntoView).toHaveBeenCalled();
  });

  it("expands a collapsed group first, when called from a click as the sidebar does", () => {
    const { container } = render(
      <>
        <button type="button" onClick={() => revealSubagent(document.body, "a")}>
          Show
        </button>
        <SubagentGroup subagents={[subagent({ subagentId: "a" })]} />
      </>,
    );
    fireEvent.click(screen.getByRole("button", { name: /1 subagent/ }));
    expect(container.querySelector("details[data-subagent-id='a']")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    act(() => {
      vi.advanceTimersToNextFrame();
    });
    expect(container.querySelector<HTMLDetailsElement>("details[data-subagent-id='a']")?.open).toBe(true);
  });

  it("reports a subagent the transcript does not show", () => {
    const { container } = render(<SubagentGroup subagents={[subagent({ subagentId: "a" })]} />);
    expect(revealSubagent(container, "missing")).toBe(false);
  });
});
