/**
 * The controls an open session shows depend on its agent. Cursor has its
 * own modes, reports no usage and cannot compact; Claude Code is the
 * control case.
 */
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import ModeSelect from "./ModeSelect";
import { UsageBody } from "./rail/UsagePanel";
import { FULL_USAGE_SUPPORT, usageSupportFor, type AgentId } from "../../../lib/agentSessions";

function modeOptions(agent: AgentId): string[] {
  const { unmount } = render(<ModeSelect value={agent === "cursor" ? "acceptEdits" : "ask"} onChange={() => {}} agent={agent} />);
  fireEvent.click(screen.getByRole("button", { name: "Permission mode" }));
  const labels = screen.getAllByRole("option").map((o) => o.textContent?.trim() ?? "");
  unmount();
  return labels;
}

describe("agent-specific session controls", () => {
  it("offers Cursor's own modes and Claude Code's without Read only", () => {
    expect(modeOptions("cursor")).toEqual(["Accept edits", "Plan", "Read only", "Allow all"]);
    expect(modeOptions("claude")).toEqual(["Ask", "Accept edits", "Auto", "Plan", "Allow all"]);
  });

  it("says Cursor reports no usage and shows no Compact button", () => {
    const { unmount } = render(
      <UsageBody usage={null} selectedModel={null} running onCompact={() => {}} support={usageSupportFor("cursor")} />,
    );
    expect(screen.getByText("Cursor does not report plan limits or context use.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Compact now" })).toBeNull();
    unmount();

    render(<UsageBody usage={null} selectedModel={null} running onCompact={() => {}} support={FULL_USAGE_SUPPORT} />);
    expect(screen.getByText("The agent has not reported usage yet.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Compact now" })).toBeTruthy();
  });
});
