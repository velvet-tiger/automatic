import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { AgentSelector, defaultAgentOptions } from "./AgentSelector";

const agents = [
  { id: "claude", label: "Claude Code", description: "Anthropic's CLI" },
  { id: "codex", label: "Codex", description: "OpenAI's CLI" },
];

function importCheckbox(): HTMLInputElement {
  const label = screen.getByText("Point CLAUDE.md at AGENTS.md").closest("label");
  if (!label) throw new Error("no label for the import option");
  const box = label.querySelector("input[type=checkbox]");
  if (!box) throw new Error("no checkbox for the import option");
  return box as HTMLInputElement;
}

describe("AgentSelector", () => {
  it("defaults the CLAUDE.md import option to off, as in Rust", () => {
    expect(defaultAgentOptions()).toEqual({
      claude_rules_in_dot_claude: true,
      cursor_rules_in_dot_cursor: false,
      claude_md_imports_agents_md: false,
    });
  });

  it("shows the import option for Claude Code and reports a change", () => {
    const onOptionChange = vi.fn();
    render(
      <AgentSelector
        agentIds={["claude", "codex"]}
        availableAgents={agents}
        onAdd={vi.fn()}
        onRemove={vi.fn()}
        onOptionChange={onOptionChange}
      />,
    );
    fireEvent.click(screen.getByText("Claude Code"));

    expect(screen.getByText(/only applies when another selected agent uses AGENTS\.md/)).toBeInTheDocument();
    const box = importCheckbox();
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    expect(onOptionChange).toHaveBeenCalledWith("claude", { claude_md_imports_agents_md: true });
  });
});
