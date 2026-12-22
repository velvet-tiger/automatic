/**
 * The agent, model and effort picker: the panel it opens, search, ⌘
 * shortcuts, pins, the All models column, the effort column, the default
 * bar, and the agent rail.
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
// First, so the Tauri API is mocked before any module that uses it loads.
import { invokeMock, mockInvoke, type InvokeArgs } from "../../../test/tauriMock";
import { useState } from "react";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { AgentChoice, AgentId, ModelChoice, ModelOption } from "../../../lib/agentSessions";
import { resetSessionDefaultsForTests } from "../../../lib/sessionDefaultsSetting";
import ModelPicker, { filterRows, shortcutIndex } from "./ModelPicker";

const MODELS: ModelOption[] = [
  { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["low", "medium", "high"], isDefault: true, defaultEffort: "medium" },
  { id: "sonnet", label: "Sonnet", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null },
  { id: "haiku", label: "Haiku", group: null, effortKind: "effort", efforts: [], isDefault: false, defaultEffort: null },
];

const AGENTS: AgentChoice[] = [
  { agent: "claude", plan: null, label: "Claude" },
  { agent: "codex", plan: null, label: "Codex" },
];

/** Claude Code's models as its `initialize` lists them, grouped by family. */
const GROUPED: ModelOption[] = [
  { id: "opus", label: "Opus 5.5", group: "Opus", effortKind: "effort", efforts: ["low", "high"], isDefault: true, defaultEffort: null },
  { id: "claude-opus-4-8", label: "Opus 4.8", group: "Opus", effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null },
  { id: "sonnet", label: "Sonnet 5.5", group: "Sonnet", effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null },
  { id: "claude-sonnet-5", label: "Sonnet 5", group: "Sonnet", effortKind: "effort", efforts: ["low"], isDefault: false, defaultEffort: null },
];

/** Cursor models with a thinking setting and with none. */
const CURSOR: ModelOption[] = [
  { id: "default", label: "Auto", group: null, effortKind: "effort", efforts: [], isDefault: false, defaultEffort: null },
  { id: "claude-opus-4-8", label: "Claude Opus 4.8", group: "Claude", effortKind: "thinking", efforts: ["false", "true"], isDefault: false, defaultEffort: "true" },
  { id: "composer-2.5", label: "Composer 2.5", group: "Composer", effortKind: "effort", efforts: [], isDefault: false, defaultEffort: null },
  { id: "aws-ergo", label: "Amazon Ergo", group: "Other", effortKind: "effort", efforts: [], isDefault: false, defaultEffort: null },
  { id: "gpt-6.2-sol", label: "GPT-6.2 Sol", group: "GPT", effortKind: "effort", efforts: ["none", "extra-high"], isDefault: false, defaultEffort: null },
];

/** A picker that keeps its own choice, as a parent component does. */
function Picker({
  initial = { model: null, effort: null },
  onChange = () => {},
  onAgentChange = () => {},
  agentDisabled = false,
  agents = AGENTS,
  plan = null,
  agent = "claude",
  models = MODELS,
  reportedModel = "opus",
  defaultEffort = "medium",
  defaults = "cli",
}: {
  initial?: ModelChoice;
  onChange?: (choice: ModelChoice) => void;
  onAgentChange?: (agent: AgentId, plan: string | null) => void;
  agentDisabled?: boolean;
  agents?: AgentChoice[];
  plan?: string | null;
  agent?: AgentId;
  models?: ModelOption[];
  reportedModel?: string | null;
  defaultEffort?: string | null;
  defaults?: "resolved" | "edited" | "cli";
}) {
  const [value, setValue] = useState<ModelChoice>(initial);
  return (
    <ModelPicker
      agents={agents}
      agent={agent}
      plan={plan}
      onAgentChange={onAgentChange}
      agentDisabled={agentDisabled}
      models={models}
      value={value}
      onChange={(next) => {
        setValue(next);
        onChange(next);
      }}
      reportedModel={reportedModel}
      defaultEffort={defaultEffort}
      defaults={defaults}
    />
  );
}

/** Settings as `read_settings` returns them, holding `defaults` as the new session defaults. */
let settings: Record<string, unknown> = {};

beforeEach(() => {
  localStorage.clear();
  resetSessionDefaultsForTests();
  settings = {};
  mockInvoke({
    read_settings: () => settings,
    write_settings: (args: InvokeArgs) => {
      settings = args?.settings as Record<string, unknown>;
      return undefined;
    },
  });
});

/** The commands invoked since the mock was last cleared, in order. */
function commandsCalled(): unknown[] {
  return invokeMock.mock.calls.map(([cmd]) => cmd);
}

/** The settings `write_settings` last got, as new session defaults. */
function savedDefaults(): Record<string, unknown> {
  const calls = invokeMock.mock.calls.filter(([cmd]) => cmd === "write_settings");
  const call = calls[calls.length - 1];
  return (call?.[1] as { settings: Record<string, unknown> }).settings.agent_session_defaults as Record<string, unknown>;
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

  it("shows the version of a model chosen by its alias, and the alias until the list loads", () => {
    const { unmount } = render(<Picker models={GROUPED} initial={{ model: "opus", effort: null }} />);
    expect(screen.getByRole("button", { name: "Model" })).toHaveAccessibleDescription(/^Claude Opus 5\.5/);
    unmount();

    render(<Picker models={[]} initial={{ model: "opus", effort: null }} />);
    expect(screen.getByRole("button", { name: "Model" })).toHaveAccessibleDescription(/^Claude Opus(?! 5)/);
  });

  it("opens a panel with the search box focused and every model listed", async () => {
    render(<Picker />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.getByRole("textbox", { name: "Search models" })).toHaveFocus();
    expect(optionNames(modelList())).toEqual([
      "Default (Opus · Medium)Set in Claude settings",
      "Opus#1",
      "Sonnet#2",
      "Haiku#3",
      "All models3",
    ]);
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
    expect(within(modelList()).getByRole("option", { name: /^Default \(Opus/ })).toHaveFocus();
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

describe("ModelPicker pins and All models", () => {
  it("pins Claude's aliases at the start and lists every model by family in All models", async () => {
    render(<Picker models={GROUPED} defaultEffort={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(optionNames(modelList())).toEqual(["Default (Opus 5.5)Set in Claude settings", "Opus 5.5#1", "Sonnet 5.5#2", "All models4"]);
    await userEvent.click(within(modelList()).getByRole("option", { name: /All models/ }));
    const all = screen.getByRole("listbox", { name: "All models" });
    expect(within(all).getByRole("group", { name: "Opus" })).toHaveTextContent("OpusOpus 5.5Opus 4.8");
    expect(optionNames(all)).toEqual(["Opus 5.5", "Opus 4.8", "Sonnet 5.5", "Sonnet 5"]);
  });

  it("pins a model from All models and unpins it from the main list, and keeps the pins", async () => {
    const { unmount } = render(<Picker models={GROUPED} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.click(within(modelList()).getByRole("option", { name: /All models/ }));
    await userEvent.click(screen.getByRole("button", { name: "Pin Opus 4.8" }));
    expect(optionNames(modelList())).toContain("Opus 4.8#3");
    expect(JSON.parse(localStorage.getItem("automatic.agentSessions.pins:claude") ?? "null")).toEqual([
      "opus",
      "sonnet",
      "claude-opus-4-8",
    ]);
    await userEvent.click(within(screen.getByRole("listbox", { name: "Model" }).parentElement!).getAllByRole("button", { name: "Unpin Sonnet 5.5" })[0]);
    unmount();

    render(<Picker models={GROUPED} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(optionNames(modelList()).slice(1, 3)).toEqual(["Opus 5.5#1", "Opus 4.8#2"]);
  });

  it("names a chosen model the main list does not show on the All models row", async () => {
    render(<Picker models={GROUPED} initial={{ model: "claude-sonnet-5", effort: null }} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    const row = within(modelList()).getByRole("option", { name: /All models/ });
    expect(row).toHaveTextContent("All modelsSonnet 5");
    expect(row).toHaveAttribute("aria-selected", "true");
  });

  it("searches every model and shows each one's group", async () => {
    render(<Picker models={GROUPED} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.keyboard("sonnet");
    expect(optionNames(modelList())).toEqual(["Sonnet 5.5Sonnet#1", "Sonnet 5Sonnet#2"]);
  });

  it("opens All models with the right arrow on its row and goes back with the left arrow", async () => {
    render(<Picker models={GROUPED} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    within(modelList()).getByRole("option", { name: /All models/ }).focus();
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() =>
      expect(within(screen.getByRole("listbox", { name: "All models" })).getByRole("option", { name: "Opus 5.5" })).toHaveFocus(),
    );
    await userEvent.keyboard("{ArrowLeft}");
    expect(screen.queryByRole("listbox", { name: "All models" })).not.toBeInTheDocument();
    expect(within(modelList()).getByRole("option", { name: /All models/ })).toHaveFocus();
  });

  it("starts Cursor with Auto, its CLI default and the first model of each big provider, and puts Other last", async () => {
    render(<Picker agent="cursor" models={CURSOR} reportedModel="composer-2.5" defaultEffort={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(optionNames(modelList()).slice(1, -1)).toEqual(["Auto#1", "Composer 2.5#2", "Claude Opus 4.8#3", "GPT-6.2 Sol#4"]);
    await userEvent.click(within(modelList()).getByRole("option", { name: /All models/ }));
    const groups = within(screen.getByRole("listbox", { name: "All models" })).getAllByRole("group");
    expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual([null, "Claude", "Composer", "GPT", "Other"]);
  });
});

describe("ModelPicker efforts", () => {
  it("titles the column Thinking for a model that turns thinking on or off", async () => {
    render(<Picker agent="cursor" models={CURSOR} initial={{ model: "claude-opus-4-8", effort: "false" }} reportedModel={null} defaultEffort={null} />);
    expect(screen.getByRole("button", { name: "Model" })).toHaveAccessibleDescription("cursor Claude Opus 4.8 Thinking Off");
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(optionNames(screen.getByRole("listbox", { name: "Thinking" }))).toEqual(["Default (On)", "Off", "On"]);
  });

  it("keeps an effort picked on Cursor's Default row, using the reported model's efforts", async () => {
    const onChange = vi.fn();
    render(<Picker agent="cursor" models={CURSOR} reportedModel="gpt-6.2-sol" defaultEffort={null} onChange={onChange} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.click(within(screen.getByRole("listbox", { name: "Effort" })).getByRole("option", { name: "None" }));
    expect(onChange).toHaveBeenLastCalledWith({ model: null, effort: "none" });
  });

  it("labels None and Extra high, and hides the column for a model with no effort", async () => {
    const { unmount } = render(<Picker agent="cursor" models={CURSOR} initial={{ model: "gpt-6.2-sol", effort: null }} reportedModel={null} defaultEffort={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(optionNames(screen.getByRole("listbox", { name: "Effort" }))).toEqual(["Default", "None", "Extra high"]);
    unmount();
    render(<Picker agent="cursor" models={CURSOR} initial={{ model: "composer-2.5", effort: null }} reportedModel={null} defaultEffort={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.queryByRole("listbox", { name: "Effort" })).not.toBeInTheDocument();
  });
});

describe("ModelPicker default bar", () => {
  it("makes the chosen model Automatic's default without widening the panel", async () => {
    render(<Picker models={GROUPED} defaultEffort={null} defaults="resolved" />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    expect(screen.queryByRole("group", { name: "Default for new sessions" })).not.toBeInTheDocument();
    await userEvent.click(within(modelList()).getByRole("option", { name: "Sonnet 5.5" }));
    const bar = screen.getByRole("group", { name: "Default for new sessions" });
    expect(bar).toHaveClass("w-0", "min-w-full", "flex-wrap");
    expect(bar).toHaveTextContent("New Claude sessions use Opus 5.5.");
    invokeMock.mockClear();
    await userEvent.click(within(bar).getByRole("button", { name: "Make Sonnet 5.5 the default" }));
    await waitFor(() => expect(savedDefaults().claude).toEqual({ model: "sonnet", effort: null }));
    expect(commandsCalled()).toEqual(["read_settings", "write_settings"]);
    // The choice is the default now: Default is checked and the bar offers a reset.
    expect(within(modelList()).getByRole("option", { name: /^Default \(Sonnet 5.5\) Set in Automatic/ })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("group", { name: "Default for new sessions" })).toHaveTextContent("Sonnet 5.5 is your default for new Claude sessions.");
  });

  it("picks Automatic's default from the Default row and resets it to the CLI's", async () => {
    settings = { agent_session_defaults: { agent: "claude", claude: { model: "sonnet", effort: "high" }, codex: {}, cursor: {} } };
    const onChange = vi.fn();
    render(
      <Picker models={GROUPED} initial={{ model: "opus", effort: null }} onChange={onChange} defaultEffort={null} defaults="resolved" />,
    );
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    const row = await within(modelList()).findByRole("option", { name: /^Default \(Sonnet 5.5 · High\) Set in Automatic/ });
    await userEvent.click(row);
    expect(onChange).toHaveBeenLastCalledWith({ model: "sonnet", effort: "high" });
    invokeMock.mockClear();
    await userEvent.click(screen.getByRole("button", { name: "Reset to Claude settings" }));
    await waitFor(() => expect(savedDefaults().claude).toEqual({ model: null, effort: null }));
    expect(commandsCalled()).toEqual(["read_settings", "write_settings"]);
  });

  it("shows the CLI's default on the Default row where the caller does not start from Automatic's", async () => {
    settings = { agent_session_defaults: { agent: "claude", claude: { model: "sonnet", effort: "high" }, codex: {}, cursor: {} } };
    const onChange = vi.fn();
    render(<Picker models={GROUPED} initial={{ model: "claude-opus-4-8", effort: null }} onChange={onChange} defaultEffort={null} />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    // The bar still compares with what new sessions use.
    expect(await screen.findByRole("group", { name: "Default for new sessions" })).toHaveTextContent(
      "New Claude sessions use Sonnet 5.5 · High.",
    );
    const row = within(modelList()).getByRole("option", { name: /^Default \(Opus 5.5\) Set in Claude settings/ });
    await userEvent.click(row);
    expect(onChange).toHaveBeenLastCalledWith({ model: null, effort: null });
    expect(row).toHaveAttribute("aria-selected", "true");
  });

  it("is hidden where the picker sets the default itself", async () => {
    render(<Picker models={GROUPED} defaults="edited" />);
    await userEvent.click(screen.getByRole("button", { name: "Model" }));
    await userEvent.click(within(modelList()).getByRole("option", { name: "Sonnet 5.5" }));
    expect(screen.queryByRole("group", { name: "Default for new sessions" })).not.toBeInTheDocument();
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
