/**
 * The agent, model and effort picker: the panel it opens, search, ⌘
 * shortcuts, the effort column, and the agent rail.
 */
import { describe, it, expect, vi } from "vitest";
import { useState } from "react";
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { AgentChoice, AgentId, ModelChoice, ModelOption } from "../../../lib/agentSessions";
import ModelPicker, { filterRows, shortcutIndex } from "./ModelPicker";

const MODELS: ModelOption[] = [
  { id: "opus", label: "Opus", efforts: ["low", "medium", "high"], isDefault: true, defaultEffort: "medium" },
  { id: "sonnet", label: "Sonnet", efforts: ["low", "high"], isDefault: false, defaultEffort: null },
  { id: "haiku", label: "Haiku", efforts: [], isDefault: false, defaultEffort: null },
];

const AGENTS: AgentChoice[] = [
  { agent: "claude", plan: null, label: "Claude" },
  { agent: "codex", plan: null, label: "Codex" },
];

/** A picker that keeps its own choice, as a parent component does. */
function Picker({
  initial = { model: null, effort: null },
  onChange = () => {},
  onAgentChange = () => {},
  agentDisabled = false,
  agents = AGENTS,
  plan = null,
}: {
  initial?: ModelChoice;
  onChange?: (choice: ModelChoice) => void;
  onAgentChange?: (agent: AgentId, plan: string | null) => void;
  agentDisabled?: boolean;
  agents?: AgentChoice[];
  plan?: string | null;
}) {
  const [value, setValue] = useState<ModelChoice>(initial);
  return (
    <ModelPicker
      agents={agents}
      agent="claude"
      plan={plan}
      onAgentChange={onAgentChange}
      agentDisabled={agentDisabled}
      models={MODELS}
      value={value}
      onChange={(next) => {
        setValue(next);
        onChange(next);
      }}
      reportedModel="opus"
      defaultEffort="medium"
    />
  );
}

const modelList = () => screen.getByRole("listbox", { name: "Model" });
/** The option texts, with the platform's shortcut modifier written as "#". */
const optionNames = (list: HTMLElement) =>
  within(list)
    .getAllByRole("option")
    .map((o) => (o.textContent ?? "").replace(/(⌘|Ctrl\+)(\d)$/, "#$2"));

describe("ModelPicker", () => {
  it("shows the CLI's default model and effort on the trigger", () => {
    render(<Picker />);
    expect(screen.getByRole("button", { name: "Model" })).toHaveAccessibleDescription("Claude Opus Medium");
  });

  it("opens a panel with the search box focused and every model listed", async () => {
    render(<Picker />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.getByRole("textbox", { name: "Search models" })).toHaveFocus();
    expect(optionNames(modelList())).toEqual(["Default (Opus)", "Opus#1", "Sonnet#2", "Haiku#3"]);
  });

  it("filters the models by the search text", async () => {
    render(<Picker />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.keyboard("son");
    expect(optionNames(modelList())).toEqual(["Sonnet#1"]);
    await userEvent.keyboard("zzz");
    expect(within(modelList()).queryAllByRole("option")).toHaveLength(0);
    expect(screen.getByText("No models match.")).toBeInTheDocument();
  });

  it("picks a model and keeps the panel open for the effort", async () => {
    const onChange = vi.fn();
    render(<Picker onChange={onChange} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.click(within(modelList()).getByRole("option", { name: /Sonnet/ }));
    expect(onChange).toHaveBeenLastCalledWith({ model: "sonnet", effort: null });
    const efforts = screen.getByRole("listbox", { name: "Effort" });
    expect(optionNames(efforts)).toEqual(["Default (Medium)", "Low", "High"]);
  });

  it("picks an effort and closes the panel", async () => {
    const onChange = vi.fn();
    render(<Picker initial={{ model: "opus", effort: null }} onChange={onChange} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.click(within(screen.getByRole("listbox", { name: "Effort" })).getByRole("option", { name: "High" }));
    expect(onChange).toHaveBeenLastCalledWith({ model: "opus", effort: "high" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Model" })).toHaveFocus();
  });

  it("hides the effort column for a model with no effort", async () => {
    render(<Picker initial={{ model: "haiku", effort: null }} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.queryByRole("listbox", { name: "Effort" })).not.toBeInTheDocument();
  });

  it("picks a model with its number shortcut", async () => {
    const onChange = vi.fn();
    render(<Picker onChange={onChange} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Search models" }), { key: "3", metaKey: true, ctrlKey: true });
    expect(onChange).not.toHaveBeenCalled();
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Search models" }), { key: "2", metaKey: true });
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Search models" }), { key: "2", ctrlKey: true });
    // Only one of ⌘2 and Ctrl+2 matches the platform, and both pick Sonnet.
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenLastCalledWith({ model: "sonnet", effort: null });
  });

  it("moves between the search box and the columns with the arrow keys", async () => {
    render(<Picker initial={{ model: "opus", effort: "high" }} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.keyboard("{ArrowDown}");
    expect(within(modelList()).getByRole("option", { name: "Default (Opus)" })).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    expect(within(screen.getByRole("listbox", { name: "Effort" })).getByRole("option", { name: "High" })).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(within(modelList()).getByRole("option", { name: /^Opus/ })).toHaveFocus();
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(screen.getByRole("textbox", { name: "Search models" })).toHaveFocus();
  });

  it("closes on Escape without letting the key reach an enclosing dialog", async () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={(e) => e.key === "Escape" && outer()}>
        <Picker />
      </div>,
    );
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(outer).not.toHaveBeenCalled();
  });

  it("switches agents from the rail, unless switching is off", async () => {
    const onAgentChange = vi.fn();
    const { unmount } = render(<Picker onAgentChange={onAgentChange} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.getByRole("button", { name: "Claude" })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByRole("button", { name: "Codex" }));
    expect(onAgentChange).toHaveBeenCalledWith("codex", null);
    unmount();

    render(<Picker onAgentChange={onAgentChange} agentDisabled />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.getByRole("button", { name: "Codex" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Claude" })).toBeEnabled();
  });

  it("lists each plan of an agent and switches between them", async () => {
    const onAgentChange = vi.fn();
    const agents: AgentChoice[] = [
      { agent: "claude", plan: null, label: "Claude Code · Default" },
      { agent: "claude", plan: "work", label: "Claude Code · Work" },
    ];
    render(<Picker agents={agents} plan="work" onAgentChange={onAgentChange} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.getByRole("button", { name: "Claude Code · Work" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Claude Code · Default" })).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(screen.getByRole("button", { name: "Claude Code · Default" }));
    expect(onAgentChange).toHaveBeenCalledWith("claude", null);
  });
});

describe("shortcutIndex", () => {
  const key = (k: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>>) => ({
    key: k,
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  });

  it("reads ⌘1 to ⌘9 on macOS and Ctrl+1 to Ctrl+9 elsewhere", () => {
    expect(shortcutIndex(key("1", { metaKey: true }), true)).toBe(0);
    expect(shortcutIndex(key("9", { metaKey: true }), true)).toBe(8);
    expect(shortcutIndex(key("1", { ctrlKey: true }), true)).toBeNull();
    expect(shortcutIndex(key("4", { ctrlKey: true }), false)).toBe(3);
    expect(shortcutIndex(key("4", { metaKey: true }), false)).toBeNull();
  });

  it("ignores other keys and extra modifiers", () => {
    expect(shortcutIndex(key("0", { metaKey: true }), true)).toBeNull();
    expect(shortcutIndex(key("a", { metaKey: true }), true)).toBeNull();
    expect(shortcutIndex(key("1", { metaKey: true, shiftKey: true }), true)).toBeNull();
    expect(shortcutIndex(key("1", {}), true)).toBeNull();
  });
});

describe("filterRows", () => {
  const rows = [
    { id: null, label: "Default (Opus)" },
    { id: "claude-sonnet-5-5", label: "Sonnet 5.5" },
  ];

  it("matches the label or the id, ignoring case", () => {
    expect(filterRows(rows, "SONNET")).toEqual([rows[1]]);
    expect(filterRows(rows, "claude-")).toEqual([rows[1]]);
    expect(filterRows(rows, "default")).toEqual([rows[0]]);
  });

  it("keeps every row for a blank query", () => {
    expect(filterRows(rows, "  ")).toEqual(rows);
  });
});
