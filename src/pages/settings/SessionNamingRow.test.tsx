import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { agentSetup } from "../../test/agentSetup";
import { agentInPicker, openModelPicker } from "../../test/footerPickers";
import type { AgentSetup, ModelOption } from "../../lib/agentSessions";
import SessionNamingRow from "./SessionNamingRow";

const WORK = "0123456789abcdef0123456789abcdef";

const claude = (over: Partial<AgentSetup> = {}) => agentSetup(over);
const codex = (over: Partial<AgentSetup> = {}) => agentSetup({ agent: "codex", label: "Codex", ...over });
const cursor = agentSetup({ agent: "cursor", label: "Cursor" });

const model = (id: string, label: string): ModelOption => ({
  id,
  label,
  group: null,
  efforts: [],
  effortKind: "effort",
  isDefault: false,
  defaultEffort: null,
});

/** Serves settings from memory. `fail` makes each write fail while it returns true. */
function store(settings: Record<string, unknown> = {}, fail: () => boolean = () => false) {
  const box = { stored: { sync_mode: "copy", ...settings } as Record<string, unknown> };
  mockInvoke({
    read_settings: () => box.stored,
    agent_session_set_naming: (args: InvokeArgs) => {
      if (fail()) throw new Error("disk full");
      box.stored = { ...box.stored, agent_session_naming: args?.naming };
      return null;
    },
    agent_session_naming_problem: null,
    agent_session_models: (args: InvokeArgs) =>
      args?.agent === "codex" ? [model("gpt-5.5", "GPT-5.5")] : [model("haiku", "Haiku 4.5"), model("opus", "Opus 5.5")],
  });
  return box;
}

const writes = () => invokeMock.mock.calls.filter(([name]) => name === "agent_session_set_naming").length;
const toggle = () => screen.getByRole("switch", { name: "Name new sessions" });
const row = () => screen.getByRole("region", { name: "Name new sessions" });

async function show(agents: AgentSetup[]) {
  const view = render(<SessionNamingRow agents={agents} />);
  await waitFor(() => expect(toggle()).not.toBeDisabled());
  return view;
}

describe("Name new sessions", () => {
  beforeEach(() => resetInvokeMock());

  it("starts on with Haiku and says where the message goes", async () => {
    store();
    await show([claude(), codex()]);
    expect(toggle()).toHaveAttribute("aria-checked", "true");
    expect(await within(row()).findByText(/Haiku/)).toBeTruthy();
    expect(row()).toHaveTextContent(
      "Your first message and the start of the agent's reply go to that model's provider, even when the session uses another agent",
    );
    expect(row()).not.toHaveTextContent("Sessions keep their first line");
    expect(writes()).toBe(0);
  });

  it("turns off and on again, keeping every other setting", async () => {
    const box = store({ agent_sessions_enabled: true });
    await show([claude()]);
    fireEvent.click(toggle());
    await waitFor(() => expect(writes()).toBe(1));
    expect(box.stored).toEqual({
      sync_mode: "copy",
      agent_sessions_enabled: true,
      agent_session_naming: { enabled: false, agent: "claude", plan: null, model: "haiku", effort: null },
    });
    fireEvent.click(toggle());
    await waitFor(() => expect((box.stored.agent_session_naming as { enabled: boolean }).enabled).toBe(true));
  });

  it("offers the plans that are on, but never Cursor", async () => {
    store();
    await show([claude(), claude({ plan: WORK, planLabel: "Work" }), codex({ enabled: false }), cursor]);
    expect(await agentInPicker("Claude Code · Work")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Codex/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Cursor/ })).toBeNull();
  });

  it("does not carry a model over to another agent", async () => {
    const box = store({ agent_session_naming: { enabled: true, agent: "claude", plan: null, model: "opus", effort: "high" } });
    await show([claude(), codex()]);
    fireEvent.click(await agentInPicker("Codex"));
    await waitFor(() => expect(box.stored.agent_session_naming).toEqual({ enabled: true, agent: "codex", plan: null, model: null, effort: null }));
    fireEvent.click(await agentInPicker("Claude Code"));
    await waitFor(() => expect(box.stored.agent_session_naming).toEqual({ enabled: true, agent: "claude", plan: null, model: "haiku", effort: null }));
  });

  it("saves a picked model", async () => {
    const box = store();
    await show([claude()]);
    await openModelPicker();
    fireEvent.click(await screen.findByRole("option", { name: /Opus 5.5/ }));
    await waitFor(() => expect(box.stored.agent_session_naming).toMatchObject({ agent: "claude", model: "opus" }));
  });

  it.each([
    ["is turned off", [claude({ enabled: false }), codex()], null],
    ["is not ready", [claude({ state: "signedOut" }), codex()], null],
    ["was removed", [claude(), codex()], WORK],
  ])("says sessions keep their first line when the choice %s", async (text, agents, plan) => {
    store({ agent_session_naming: { enabled: true, agent: "claude", plan, model: "haiku", effort: null } });
    await show(agents);
    expect(row()).toHaveTextContent(text);
    expect(row()).toHaveTextContent("Sessions keep their first line as the name.");
    fireEvent.click(toggle());
    await waitFor(() => expect(row()).not.toHaveTextContent("Sessions keep"));
  });

  it("names the plan that is not ready when the Default plan is", async () => {
    store({ agent_session_naming: { enabled: true, agent: "claude", plan: WORK, model: "haiku", effort: null } });
    await show([claude(), claude({ plan: WORK, planLabel: "Work", state: "signedOut" })]);
    expect(row()).toHaveTextContent("Claude Code · Work is not ready. Sessions keep");
  });

  it("shows a Codex config that sets another provider as not ready", async () => {
    store({ agent_session_naming: { enabled: true, agent: "codex", plan: null, model: null, effort: null } });
    const problem = "Codex's config.toml sets model_provider, which naming cannot use";
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) => (name === "agent_session_naming_problem" ? Promise.resolve(problem) : base(name, args)));
    await show([claude(), codex()]);
    await waitFor(() => expect(row()).toHaveTextContent(`Codex is not ready: ${problem}. Sessions keep`));
  });

  it("says Codex's Default is its built-in one, and that AGENTS.md is sent", async () => {
    store({ agent_session_naming: { enabled: true, agent: "codex", plan: null, model: null, effort: null } });
    await show([claude(), codex()]);
    expect(row()).toHaveTextContent("Codex also sends your global AGENTS.md and the names and folders of your skills.");
    await openModelPicker();
    expect(screen.getByRole("option", { name: /^Default/ })).toHaveTextContent("Codex's built-in default, not your Codex settings");
    expect(screen.queryByText("Set in Codex settings")).toBeNull();
    fireEvent.click(await agentInPicker("Claude Code"));
    await waitFor(() => expect(row()).not.toHaveTextContent("AGENTS.md"));
  });

  it("shows a failed save and goes back to the saved value", async () => {
    let failing = true;
    store({}, () => failing);
    await show([claude()]);
    fireEvent.click(toggle());
    expect(await screen.findByText(/Could not save the setting: Error: disk full/)).toBeTruthy();
    expect(toggle()).toHaveAttribute("aria-checked", "true");
    failing = false;
    fireEvent.click(toggle());
    await waitFor(() => expect(toggle()).toHaveAttribute("aria-checked", "false"));
    expect(screen.queryByText(/Could not save/)).toBeNull();
  });

  it("shows a failed read and saves nothing", async () => {
    mockInvoke({ read_settings: () => Promise.reject(new Error("damaged")), agent_session_models: [] });
    render(<SessionNamingRow agents={[claude()]} />);
    expect(await screen.findByText(/Could not read the setting: Error: damaged/)).toBeTruthy();
    expect(toggle()).toBeDisabled();
  });
});
