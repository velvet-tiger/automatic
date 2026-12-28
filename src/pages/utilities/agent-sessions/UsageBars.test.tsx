import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import UsageBars from "./UsageBars";
import type { SessionUsage } from "../../../lib/agentSessions";

const usage = (context: SessionUsage["context"]): SessionUsage => ({ plan: null, limits: [], context });

function openPopover(value: SessionUsage) {
  render(<UsageBars usage={value} selectedModel={null} />);
  fireEvent.click(screen.getByRole("button", { name: "Plan limits and context use" }));
  return screen.getByRole("dialog");
}

describe("UsageBars context breakdown", () => {
  it("lists each part, free space, deferred parts and the compact threshold", () => {
    const dialog = openPopover(
      usage({
        usedTokens: 38_510,
        maxTokens: 1_000_000,
        autoCompactAt: 967_000,
        parts: [
          { label: "System tools", tokens: 22_544, kind: "used" },
          { label: "MCP tools (deferred)", tokens: 585, kind: "deferred" },
          { label: "Skills", tokens: 9_969, kind: "used" },
          { label: "Autocompact buffer", tokens: 33_000, kind: "reserved" },
        ],
      }),
    );
    expect(dialog).toHaveTextContent("System tools22.5K · 2.3%");
    expect(dialog).toHaveTextContent("Skills10K · 1.0%");
    expect(dialog).toHaveTextContent("Autocompact buffer33K · 3.3%");
    expect(dialog).toHaveTextContent("Free space928.5K · 92.8%");
    expect(dialog).toHaveTextContent("Not loadedMCP tools (deferred)585");
    expect(dialog).toHaveTextContent("Compacts automatically at 967K tokens");
  });

  it("shows only the total when the agent gives no breakdown", () => {
    const dialog = openPopover(usage({ usedTokens: 5, maxTokens: 10, parts: [], autoCompactAt: null }));
    expect(dialog).toHaveTextContent("Context5 of 10 tokens");
    expect(dialog).not.toHaveTextContent("Free space");
    expect(dialog).not.toHaveTextContent("Compacts");
  });
});

const weekly = { label: "Weekly", percent: 84, resetsAt: null, windowMinutes: 10080, severity: "warning" as const, model: null };
const fable = {
  label: "Weekly · Fable",
  percent: 0,
  resetsAt: null,
  windowMinutes: 10080,
  severity: "normal" as const,
  model: "Fable",
};
const plan = (limits: SessionUsage["limits"]): SessionUsage => ({ plan: "Max", limits, context: null });

describe("UsageBars plan limits", () => {
  it("hides the Fable limit while another model is selected", () => {
    render(<UsageBars usage={plan([weekly, fable])} selectedModel="haiku" />);
    expect(screen.getByText(/Weekly/)).toBeInTheDocument();
    expect(screen.queryByText(/Fable/)).not.toBeInTheDocument();
  });

  it("shows the Fable limit while a Fable model is selected", () => {
    render(<UsageBars usage={plan([weekly, fable])} selectedModel="claude-fable-5" />);
    expect(screen.getByText(/Weekly · Fable/)).toBeInTheDocument();
  });

  it("hides the Fable limit when no model is known", () => {
    render(<UsageBars usage={plan([weekly, fable])} selectedModel={null} />);
    expect(screen.queryByText(/Fable/)).not.toBeInTheDocument();
  });

  it("keeps the Fable limit out of the popover while another model is selected", () => {
    render(<UsageBars usage={plan([weekly, fable])} selectedModel="opus" />);
    fireEvent.click(screen.getByRole("button", { name: "Plan limits and context use" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("Weekly");
    expect(dialog).not.toHaveTextContent("Fable");
  });

  it("shows nothing when the only limit is hidden and there is no context", () => {
    const { container } = render(<UsageBars usage={plan([fable])} selectedModel="haiku" />);
    expect(container.firstChild).toBeNull();
  });
});

const WEEK_SECONDS = 7 * 24 * 60 * 60;
const NOW = new Date(2026, 11, 9, 8, 27);

/** A weekly limit at `percent` used, with `passed` of its window gone at NOW. */
const weeklyAt = (percent: number, passed: number, overrides: Partial<SessionUsage["limits"][number]> = {}) => ({
  label: "Weekly",
  percent,
  resetsAt: NOW.getTime() / 1000 + (1 - passed) * WEEK_SECONDS,
  windowMinutes: 10080,
  severity: "normal" as const,
  model: null,
  ...overrides,
});

function openLimits(limits: SessionUsage["limits"]) {
  const { container } = render(<UsageBars usage={plan(limits)} selectedModel={null} />);
  fireEvent.click(screen.getByRole("button", { name: "Plan limits and context use" }));
  return { container, dialog: screen.getByRole("dialog") };
}

/** The filled part of the first limit's bar in the button. */
function firstBar(container: HTMLElement): Element {
  const bar = container.querySelector("button .block.h-full");
  if (bar === null) throw new Error("no bar rendered");
  return bar;
}

describe("UsageBars even pace", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows the even pace and how far under it", () => {
    const { dialog } = openLimits([weeklyAt(6, 0.11)]);
    expect(dialog).toHaveTextContent("Even pace 11% · 5 under pace");
  });

  it("shows how far over the even pace the limit is", () => {
    const { dialog } = openLimits([weeklyAt(40, 0.11)]);
    expect(dialog).toHaveTextContent("Even pace 11% · 29 over pace");
  });

  it("colours the bar green while under pace", () => {
    const { container } = openLimits([weeklyAt(6, 0.11)]);
    expect(firstBar(container)).toHaveClass("bg-success");
  });

  it("colours the bar orange while over pace", () => {
    const { container } = openLimits([weeklyAt(40, 0.11)]);
    expect(firstBar(container)).toHaveClass("bg-warning");
  });

  it("shows a green bar with red text at danger while under pace", () => {
    const { container } = openLimits([weeklyAt(94, 0.97, { severity: "danger" })]);
    expect(firstBar(container)).toHaveClass("bg-success");
    expect(container.querySelector("button .text-danger")).toHaveTextContent("94%");
  });

  it("shows an orange bar with red text at danger while over pace", () => {
    const { container } = openLimits([weeklyAt(95, 0.5, { severity: "danger" })]);
    expect(firstBar(container)).toHaveClass("bg-warning");
    expect(container.querySelector("button .text-danger")).toHaveTextContent("95%");
  });

  it("hides the pace when the reset time is unknown", () => {
    const { dialog } = openLimits([weeklyAt(6, 0.11, { resetsAt: null })]);
    expect(dialog).not.toHaveTextContent("Even pace");
  });

  it("hides the pace when the window length is unknown", () => {
    const { dialog } = openLimits([weeklyAt(6, 0.11, { windowMinutes: null })]);
    expect(dialog).not.toHaveTextContent("Even pace");
  });
});
