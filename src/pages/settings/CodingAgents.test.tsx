import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { agentSetup } from "../../test/agentSetup";
import type { AgentSetup } from "../../lib/agentSessions";
import type { TerminalTab } from "../../components/terminal/TerminalContext";
import SettingsCodingAgents from "./CodingAgents";

vi.mock("@tauri-apps/api/path", () => ({ homeDir: vi.fn().mockResolvedValue("/Users/you") }));

const terminal = vi.hoisted(() => ({
  runCommand: vi.fn(),
  tabs: [] as TerminalTab[],
}));
vi.mock("../../components/terminal/TerminalContext", () => ({
  useTerminal: () => terminal,
}));

const CLAUDE = "/Users/you/.local/bin/claude";
const CODEX = "/opt/homebrew/bin/codex";

const claude = (over: Partial<AgentSetup> = {}): AgentSetup =>
  agentSetup({
    program: CLAUDE,
    version: "2.1.340",
    account: { email: "you@example.com", organisation: "Example Org", plan: "Max (20x)", expires: "2027-01-05T00:00:00Z" },
    actions: [
      { id: "update", label: "Update", command: `'${CLAUDE}' update` },
      { id: "signIn", label: "Switch account", command: `'${CLAUDE}' auth login` },
      { id: "signOut", label: "Sign out", command: `'${CLAUDE}' auth logout` },
    ],
    ...over,
  });

const codex = (over: Partial<AgentSetup> = {}): AgentSetup =>
  agentSetup({
    agent: "codex",
    label: "Codex",
    program: CODEX,
    version: "0.172.0",
    actions: [
      { id: "update", label: "Update", command: `'${CODEX}' update` },
      { id: "signIn", label: "Switch account", command: `'${CODEX}' login` },
      { id: "signOut", label: "Sign out", command: `'${CODEX}' logout` },
    ],
    ...over,
  });

function mockAgents(agents: AgentSetup[], extra: Record<string, unknown> = {}) {
  mockInvoke({ agent_session_list_agents: () => agents, ...extra });
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as InvokeArgs);
}

const detail = (label: string) => screen.getByRole("region", { name: label });

describe("Settings > Coding agents", () => {
  beforeEach(() => {
    resetInvokeMock();
    terminal.runCommand.mockReset().mockResolvedValue(null);
    terminal.tabs = [];
  });

  it("shows a ready agent with its account and actions", async () => {
    mockAgents([claude(), codex()]);
    render(<SettingsCodingAgents />);
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    expect(within(pane).getByText("Signed in with your plan. Sessions can start.")).toBeTruthy();
    expect(within(pane).getByText("you@example.com")).toBeTruthy();
    expect(within(pane).getByText("Example Org")).toBeTruthy();
    expect(within(pane).getByText("Max (20x)")).toBeTruthy();
    for (const label of ["Update", "Switch account", "Sign out", "Recheck"]) {
      expect(within(pane).getByRole("button", { name: label })).toBeTruthy();
    }
    expect(screen.queryByText(/Update available/)).toBeNull();
    expect(screen.queryByText(/Add account/)).toBeNull();
  });

  it.each([
    ["apiKey", "is signed in with an API key", "Sign in with your plan"],
    ["signedOut", "is not signed in. Sessions cannot start.", "Sign in"],
    ["tooOld", "Sessions cannot start.", "Update"],
    ["notInstalled", "was not found on your PATH", "Install"],
  ] as const)("shows the %s state with its fix", async (state, text, button) => {
    const command = state === "notInstalled" ? "curl -fsSL https://claude.ai/install.sh | bash" : `'${CLAUDE}' auth login`;
    mockAgents([
      claude({
        state,
        account: null,
        message: "Claude Code is older than 2.1.332.",
        actions: [{ id: state === "notInstalled" ? "install" : "signIn", label: button, command }],
      }),
    ]);
    render(<SettingsCodingAgents />);
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    expect(within(pane).getByText(new RegExp(text))).toBeTruthy();
    expect(within(pane).getByRole("button", { name: button })).toBeTruthy();
  });

  it("shows why a set location cannot be used, with no fix buttons", async () => {
    const message = "The Claude Code location you set cannot be used: '/nowhere/claude' does not exist. Change it in Settings > Coding agents.";
    mockAgents([claude({ state: "locationInvalid", program: null, location: "/nowhere/claude", fromOverride: false, message, actions: [], account: null })]);
    render(<SettingsCodingAgents />);
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    expect(within(pane).getByText(message)).toBeTruthy();
    expect(within(pane).queryByRole("button", { name: /Sign|Update|Install/ })).toBeNull();
    expect((within(pane).getByLabelText("Location") as HTMLInputElement).value).toBe("/nowhere/claude");
  });

  it("runs an action's command in the home folder and checks again when it ends", async () => {
    mockAgents([claude()]);
    const { rerender } = render(<SettingsCodingAgents />);
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    fireEvent.click(within(pane).getByRole("button", { name: "Switch account" }));
    await waitFor(() =>
      expect(terminal.runCommand).toHaveBeenCalledWith({ command: `'${CLAUDE}' auth login`, folder: "/Users/you" }),
    );
    expect(calls("agent_session_list_agents")).toHaveLength(1);

    terminal.tabs = [
      { key: "t1", title: "x", cwd: "/Users/you", command: `'${CLAUDE}' auth login`, terminalId: "1", exit: { exitCode: 0, signal: null }, error: null },
    ];
    rerender(<SettingsCodingAgents />);
    await waitFor(() => expect(calls("agent_session_list_agents")).toHaveLength(2));
  });

  it("shows why a command could not start", async () => {
    mockAgents([claude()]);
    terminal.runCommand.mockResolvedValue("The terminal is busy.");
    render(<SettingsCodingAgents />);
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    fireEvent.click(within(pane).getByRole("button", { name: "Sign out" }));
    expect(await within(pane).findByText(/Could not run "Sign out": The terminal is busy./)).toBeTruthy();
  });

  it("saves a location on Enter and checks again", async () => {
    mockAgents([claude()]);
    render(<SettingsCodingAgents />);
    const input = (await screen.findByLabelText("Location")) as HTMLInputElement;
    expect(input.placeholder).toBe(CLAUDE);
    fireEvent.change(input, { target: { value: "  /opt/tools/claude  " } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() =>
      expect(calls("agent_session_set_cli")).toEqual([{ agent: "claude", path: "/opt/tools/claude", enabled: true }]),
    );
    await waitFor(() => expect(calls("agent_session_list_agents")).toHaveLength(2));
  });

  it("shows the backend's reason when a location is refused", async () => {
    mockInvoke({
      agent_session_list_agents: () => [claude()],
      agent_session_set_cli: () => Promise.reject("'/opt/tools/claude' is not executable."),
    });
    render(<SettingsCodingAgents />);
    const input = await screen.findByLabelText("Location");
    fireEvent.change(input, { target: { value: "/opt/tools/claude" } });
    fireEvent.blur(input);
    expect(await screen.findByText("'/opt/tools/claude' is not executable.")).toBeTruthy();
    expect(input).toHaveAttribute("aria-invalid", "true");
  });

  it("clears the location when the field is emptied", async () => {
    mockAgents([claude({ location: "/opt/tools/claude", fromOverride: true, program: "/opt/tools/claude" })]);
    render(<SettingsCodingAgents />);
    const input = await screen.findByLabelText("Location");
    fireEvent.change(input, { target: { value: "" } });
    fireEvent.blur(input);
    await waitFor(() => expect(calls("agent_session_set_cli")).toEqual([{ agent: "claude", path: null, enabled: true }]));
  });

  it("turns an agent off for new sessions, keeping its location", async () => {
    mockAgents([claude(), codex({ location: CODEX, fromOverride: true })]);
    render(<SettingsCodingAgents />);
    const toggle = await screen.findByRole("switch", { name: "Offer Codex for new sessions" });
    expect(toggle).toHaveAttribute("aria-checked", "true");
    fireEvent.click(toggle);
    await waitFor(() => expect(calls("agent_session_set_cli")).toEqual([{ agent: "codex", path: CODEX, enabled: false }]));
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "false"));
    expect(screen.getByText("Off. Hidden from new sessions.")).toBeTruthy();
  });

  it("reads Codex's account when Codex opens", async () => {
    let answer: (value: unknown) => void = () => {};
    mockAgents([claude(), codex()], {
      agent_session_agent_account: () => new Promise((resolve) => (answer = resolve)),
    });
    render(<SettingsCodingAgents />);
    await screen.findByRole("region", { name: "Claude Code" });
    expect(calls("agent_session_agent_account")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: /Codex v0/ }));
    expect(await within(detail("Codex")).findByText("Reading the account…")).toBeTruthy();
    expect(calls("agent_session_agent_account")).toEqual([{ agent: "codex" }]);
    await act(async () => answer({ email: "you@example.com", organisation: "Example Uni", plan: "ChatGPT Edu", expires: null }));
    expect(await within(detail("Codex")).findByText("ChatGPT Edu")).toBeTruthy();
    expect(within(detail("Codex")).getByText("Example Uni")).toBeTruthy();
  });

  it("says when Codex's account cannot be read", async () => {
    mockAgents([codex()], { agent_session_agent_account: () => Promise.reject("Codex did not read its account in time") });
    render(<SettingsCodingAgents />);
    expect(await screen.findByText("Could not read the account: Codex did not read its account in time")).toBeTruthy();
  });
});
