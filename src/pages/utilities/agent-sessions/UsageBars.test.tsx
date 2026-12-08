import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import UsageBars from "./UsageBars";
import type { SessionUsage } from "../../../lib/agentSessions";

const usage = (context: SessionUsage["context"]): SessionUsage => ({ plan: null, limits: [], context });

function openPopover(value: SessionUsage) {
  render(<UsageBars usage={value} />);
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
