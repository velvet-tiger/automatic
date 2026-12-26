import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { agentSetup } from "../../test/agentSetup";
import { ask } from "@tauri-apps/plugin-dialog";
import { AGENT_CLIS_CHANGED_EVENT, type AgentId, type AgentSetup, type CliUpdate, type CliUpdates } from "../../lib/agentSessions";
import { AgentCommandsProvider } from "../../components/terminal/AgentCommands";
import type { TerminalTab } from "../../components/terminal/TerminalContext";
import { recall, remember } from "../../lib/planUsage";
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

/** One CLI's update state: no newer version, nothing running, with `over` applied. */
const cliUpdate = (agent: AgentId, over: Partial<CliUpdate> = {}): CliUpdate => ({
  agent,
  installed: null,
  latest: null,
  updateAvailable: false,
  checkError: null,
  status: { status: "idle" },
  ...over,
});

/** The update state with `agents` (the rest idle), auto-update on and checked at `checkedAt`. */
const cliUpdates = (agents: CliUpdate[] = [], over: Partial<CliUpdates> = {}): CliUpdates => ({
  autoUpdate: true,
  checkedAt: Date.now(),
  agents: (["claude", "codex", "cursor"] as const).map((id) => agents.find((a) => a.agent === id) ?? cliUpdate(id)),
  ...over,
});

const CLAUDE_UPDATE = cliUpdate("claude", { installed: "2.1.340", latest: "2.1.341", updateAvailable: true });
const CODEX_UPDATE = cliUpdate("codex", { installed: "0.172.0", latest: "0.173.0", updateAvailable: true });

function mockAgents(agents: AgentSetup[], extra: Record<string, unknown> = {}) {
  mockInvoke({ agent_session_list_agents: () => agents, get_cli_updates: () => cliUpdates(), read_settings: {}, agent_session_models: [], agent_session_naming_problem: null, ...extra });
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as InvokeArgs);
}

const detail = (label: string) => screen.getByRole("region", { name: label });

/**
 * Let every promise the last event started finish, and render the result.
 * The mocked commands answer at once, so one macrotask is enough; waiting
 * for it does not depend on how fast the machine is, as a timed wait does.
 */
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

/** The page, inside the provider that runs its commands. */
const renderPage = () => render(<SettingsCodingAgents />, { wrapper: AgentCommandsProvider });

describe("Settings > Coding agents", () => {
  beforeEach(() => {
    resetInvokeMock();
    terminal.runCommand.mockReset().mockResolvedValue(null);
    terminal.tabs = [];
  });

  it("shows the switch that names new sessions, and what turning its agent off does", async () => {
    mockAgents([claude(), codex()]);
    renderPage();
    const naming = await screen.findByRole("region", { name: "Name new sessions" });
    await waitFor(() => expect(within(naming).getByRole("switch")).not.toBeDisabled());
    expect(naming).not.toHaveTextContent("is turned off");
    fireEvent.click(screen.getByRole("switch", { name: "Offer Claude Code for new sessions" }));
    await waitFor(() => expect(naming).toHaveTextContent("Claude Code is turned off. Sessions keep their first line as the name."));
  });

  it("shows a ready agent with its account and actions", async () => {
    mockAgents([claude(), codex()]);
    renderPage();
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
    renderPage();
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    expect(within(pane).getByText(new RegExp(text))).toBeTruthy();
    expect(within(pane).getByRole("button", { name: button })).toBeTruthy();
  });

  it("shows why a set location cannot be used, with no fix buttons", async () => {
    const message = "The Claude Code location you set cannot be used: '/nowhere/claude' does not exist. Change it in Settings > Coding agents.";
    mockAgents([claude({ state: "locationInvalid", program: null, location: "/nowhere/claude", fromOverride: false, message, actions: [], account: null })]);
    renderPage();
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    expect(within(pane).getByText(message)).toBeTruthy();
    expect(within(pane).queryByRole("button", { name: /Sign|Update|Install/ })).toBeNull();
    expect((within(pane).getByLabelText("Location") as HTMLInputElement).value).toBe("/nowhere/claude");
  });

  it("runs an action's command in the home folder and checks again when it ends", async () => {
    mockAgents([claude()]);
    const { rerender } = renderPage();
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    fireEvent.click(within(pane).getByRole("button", { name: "Switch account" }));
    await waitFor(() =>
      expect(terminal.runCommand).toHaveBeenCalledWith({ command: `'${CLAUDE}' auth login`, folder: "/Users/you" }),
    );
    expect(calls("agent_session_list_agents")).toHaveLength(1);

    terminal.tabs = [
      { key: "t1", place: "bottom", title: "x", cwd: "/Users/you", command: `'${CLAUDE}' auth login`, terminalId: "1", exit: { exitCode: 0, signal: null }, error: null },
    ];
    // The command may have signed in another account, so no usage read before it may show.
    const plan = { agent: "claude", plan: null } as const;
    remember(plan, { reading: { usage: { plan: null, account: null, limits: [] }, account: null, at: Date.now() } });
    rerender(<SettingsCodingAgents />);
    await waitFor(() => expect(calls("agent_session_list_agents")).toHaveLength(2));
    expect(recall(plan).reading).toBeNull();
  });

  it("checks again when a command's tab is closed before it ends", async () => {
    mockAgents([claude()]);
    const { rerender } = renderPage();
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    const signIn = within(pane).getByRole("button", { name: "Switch account" });
    fireEvent.click(signIn);
    await waitFor(() => expect(terminal.runCommand).toHaveBeenCalled());
    await waitFor(() => expect(signIn).toBeDisabled());

    // The tab starts, and the user closes it with the command still running.
    terminal.tabs = [
      { key: "t1", place: "bottom", title: "x", cwd: "/Users/you", command: `'${CLAUDE}' auth login`, terminalId: "1", exit: null, error: null },
    ];
    rerender(<SettingsCodingAgents />);
    expect(calls("agent_session_list_agents")).toHaveLength(1);
    terminal.tabs = [];
    rerender(<SettingsCodingAgents />);
    await waitFor(() => expect(calls("agent_session_list_agents")).toHaveLength(2));
    await waitFor(() => expect(within(detail("Claude Code")).getByRole("button", { name: "Switch account" })).not.toBeDisabled());
  });

  it("sends the agents to the rest of the app after each check and switch", async () => {
    mockAgents([claude(), codex()]);
    const announced: AgentSetup[][] = [];
    const listener = (e: Event) => announced.push((e as CustomEvent<AgentSetup[]>).detail);
    window.addEventListener(AGENT_CLIS_CHANGED_EVENT, listener);
    try {
      renderPage();
      await waitFor(() => expect(announced).toHaveLength(1));
      expect(announced[0].map((a) => a.enabled)).toEqual([true, true]);
      fireEvent.click(screen.getByRole("switch", { name: "Offer Codex for new sessions" }));
      await waitFor(() => expect(announced).toHaveLength(2));
      expect(announced[1].map((a) => [a.agent, a.enabled])).toEqual([["claude", true], ["codex", false]]);
    } finally {
      window.removeEventListener(AGENT_CLIS_CHANGED_EVENT, listener);
    }
  });

  it("saves a typed location and then the switch, each sending only its own field", async () => {
    mockAgents([claude()]);
    renderPage();
    const input = await screen.findByLabelText("Location");
    fireEvent.change(input, { target: { value: "/opt/tools/claude" } });
    fireEvent.blur(input);
    fireEvent.click(screen.getByRole("switch", { name: "Offer Claude Code for new sessions" }));
    await settle();
    expect(calls("agent_session_set_cli_enabled")).toEqual([{ agent: "claude", enabled: false }]);
    expect(calls("agent_session_set_cli_location")).toEqual([{ agent: "claude", path: "/opt/tools/claude" }]);
  });

  it("shows why a command could not start", async () => {
    mockAgents([claude()]);
    terminal.runCommand.mockResolvedValue("The terminal is busy.");
    renderPage();
    const pane = await screen.findByRole("region", { name: "Claude Code" });
    fireEvent.click(within(pane).getByRole("button", { name: "Sign out" }));
    await settle();
    expect(within(pane).getByText(/Could not run "Sign out": The terminal is busy./)).toBeTruthy();
  });

  it("saves a location on Enter and checks again", async () => {
    mockAgents([claude()]);
    renderPage();
    const input = (await screen.findByLabelText("Location")) as HTMLInputElement;
    expect(input.placeholder).toBe(CLAUDE);
    fireEvent.change(input, { target: { value: "  /opt/tools/claude  " } });
    fireEvent.keyDown(input, { key: "Enter" });
    await settle();
    expect(calls("agent_session_set_cli_location")).toEqual([{ agent: "claude", path: "/opt/tools/claude" }]);
    expect(calls("agent_session_list_agents")).toHaveLength(2);
  });

  it("shows the backend's reason when a location is refused", async () => {
    mockAgents([claude()], {
      agent_session_set_cli_location: () => Promise.reject("'/opt/tools/claude' is not executable."),
    });
    renderPage();
    const input = await screen.findByLabelText("Location");
    fireEvent.change(input, { target: { value: "/opt/tools/claude" } });
    fireEvent.blur(input);
    await settle();
    expect(screen.getByText("'/opt/tools/claude' is not executable.")).toBeTruthy();
    expect(input).toHaveAttribute("aria-invalid", "true");
  });

  it("clears the location when the field is emptied", async () => {
    mockAgents([claude({ location: "/opt/tools/claude", fromOverride: true, program: "/opt/tools/claude" })]);
    renderPage();
    const input = await screen.findByLabelText("Location");
    fireEvent.change(input, { target: { value: "" } });
    fireEvent.blur(input);
    await settle();
    expect(calls("agent_session_set_cli_location")).toEqual([{ agent: "claude", path: null }]);
  });

  it("turns an agent off for new sessions, sending only the switch", async () => {
    mockAgents([claude(), codex({ location: CODEX, fromOverride: true })]);
    renderPage();
    const toggle = await screen.findByRole("switch", { name: "Offer Codex for new sessions" });
    expect(toggle).toHaveAttribute("aria-checked", "true");
    fireEvent.click(toggle);
    await settle();
    expect(calls("agent_session_set_cli_enabled")).toEqual([{ agent: "codex", enabled: false }]);
    expect(calls("agent_session_set_cli_location")).toEqual([]);
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText("Off. Hidden from new sessions.")).toBeTruthy();
  });

  it("reads Codex's account when Codex opens", async () => {
    let answer: (value: unknown) => void = () => {};
    mockAgents([claude(), codex()], {
      agent_session_agent_account: () => new Promise((resolve) => (answer = resolve)),
    });
    renderPage();
    await screen.findByRole("region", { name: "Claude Code" });
    expect(calls("agent_session_agent_account")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: /Codex v0/ }));
    expect(await within(detail("Codex")).findByText("Reading the account…")).toBeTruthy();
    expect(calls("agent_session_agent_account")).toEqual([{ agent: "codex", plan: null }]);
    await act(async () => answer({ email: "you@example.com", organisation: "Example Uni", plan: "ChatGPT Edu", expires: null }));
    expect(await within(detail("Codex")).findByText("ChatGPT Edu")).toBeTruthy();
    expect(within(detail("Codex")).getByText("Example Uni")).toBeTruthy();
  });

  it("says when Codex's account cannot be read", async () => {
    mockAgents([codex()], { agent_session_agent_account: () => Promise.reject("Codex did not read its account in time") });
    renderPage();
    expect(await screen.findByText("Could not read the account: Codex did not read its account in time")).toBeTruthy();
  });

  describe("plans", () => {
    const WORK = "0123456789abcdef0123456789abcdef";
    const HOME = `/Users/you/.automatic/agent-homes/claude/${WORK}`;
    const work = (over: Partial<AgentSetup> = {}): AgentSetup =>
      claude({
        plan: WORK,
        planLabel: "Work",
        state: "signedOut",
        account: null,
        actions: [{ id: "signIn", label: "Sign in", command: `CLAUDE_CONFIG_DIR='${HOME}' '${CLAUDE}' auth login` }],
        ...over,
      });

    it("lists each plan under its agent, with the Default plan named", async () => {
      mockAgents([claude(), work({ state: "ready", account: { email: "work@example.com", organisation: null, plan: "Team", expires: null } }), codex()]);
      renderPage();
      const list = await screen.findByRole("list", { name: "Coding agents" });
      expect(within(list).getByText("Claude Code · Default")).toBeTruthy();
      expect(within(list).getByText("Work")).toBeTruthy();
      expect(within(list).getByText("work@example.com · Team")).toBeTruthy();
      // Codex has no other plan, so it keeps its own name.
      expect(within(list).getByText("Codex")).toBeTruthy();
      expect(screen.getByRole("region", { name: "Claude Code · Default" })).toBeTruthy();
    });

    it("shows a plan's status with its own sign-in command", async () => {
      mockAgents([claude(), work()]);
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Claude Code · Work" }));
      const pane = detail("Claude Code · Work");
      expect(within(pane).getByText("Claude Code is not signed in. Sessions cannot start.")).toBeTruthy();
      fireEvent.click(within(pane).getByRole("button", { name: "Sign in" }));
      await settle();
      expect(terminal.runCommand).toHaveBeenCalledWith({
        command: `CLAUDE_CONFIG_DIR='${HOME}' '${CLAUDE}' auth login`,
        folder: "/Users/you",
      });
      // The location belongs to the agent, so a plan shows its name instead.
      expect(within(pane).queryByLabelText("Location")).toBeNull();
      expect(within(pane).getByLabelText("Name")).toHaveValue("Work");
      expect(within(pane).getByText("The Default plan's rules and hooks also apply to this plan.")).toBeTruthy();
    });

    it("adds a plan from its name and opens it", async () => {
      let agents = [claude(), codex()];
      mockAgents([], {
        agent_session_list_agents: () => agents,
        agent_session_add_plan: (args: InvokeArgs) => {
          agents = [claude(), work({ planLabel: String(args?.label) }), codex()];
          return { id: WORK, label: args?.label, home: HOME };
        },
      });
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Add Claude Code plan" }));
      const field = screen.getByRole("textbox", { name: "Name of the new Claude Code plan" });
      fireEvent.change(field, { target: { value: "  Work  " } });
      fireEvent.keyDown(field, { key: "Enter" });
      await settle();
      await settle();
      expect(calls("agent_session_add_plan")).toEqual([{ agent: "claude", label: "Work" }]);
      expect(screen.getByRole("region", { name: "Claude Code · Work" })).toBeTruthy();
    });

    it("shows why a plan name was refused and keeps the field open", async () => {
      mockAgents([claude()], { agent_session_add_plan: () => Promise.reject("Claude Code already has a plan called \"Work\".") });
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Add Claude Code plan" }));
      const field = screen.getByRole("textbox", { name: "Name of the new Claude Code plan" });
      fireEvent.change(field, { target: { value: "Work" } });
      fireEvent.keyDown(field, { key: "Enter" });
      expect(await screen.findByText("Claude Code already has a plan called \"Work\".")).toBeTruthy();
      expect(field).toBeTruthy();
    });

    it("renames a plan when its name field loses focus", async () => {
      mockAgents([claude(), work()], { agent_session_rename_plan: null });
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Claude Code · Work" }));
      const name = within(detail("Claude Code · Work")).getByLabelText("Name");
      fireEvent.change(name, { target: { value: "Team" } });
      fireEvent.blur(name);
      await settle();
      expect(calls("agent_session_rename_plan")).toEqual([{ agent: "claude", plan: WORK, label: "Team" }]);
    });

    it("asks before removing a plan, and again before deleting its folder", async () => {
      mockAgents([claude(), work()], { agent_session_remove_plan: null });
      vi.mocked(ask).mockReset().mockResolvedValueOnce(true).mockResolvedValueOnce(false);
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Claude Code · Work" }));
      fireEvent.click(within(detail("Claude Code · Work")).getByRole("button", { name: "Remove" }));
      await settle();
      expect(vi.mocked(ask)).toHaveBeenCalledTimes(2);
      expect(calls("agent_session_remove_plan")).toEqual([{ agent: "claude", plan: WORK, deleteFolder: false }]);
    });

    it("removes nothing when the user cancels", async () => {
      mockAgents([claude(), work()], { agent_session_remove_plan: null });
      vi.mocked(ask).mockReset().mockResolvedValueOnce(false);
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Claude Code · Work" }));
      fireEvent.click(within(detail("Claude Code · Work")).getByRole("button", { name: "Remove" }));
      await settle();
      expect(calls("agent_session_remove_plan")).toEqual([]);
    });

    it("reads each Codex plan's own account", async () => {
      const codexWork = codex({ plan: WORK, planLabel: "Work" });
      mockAgents([codex(), codexWork], { agent_session_agent_account: () => null });
      renderPage();
      await screen.findByRole("region", { name: "Codex · Default" });
      fireEvent.click(screen.getByRole("button", { name: "Codex · Work" }));
      await settle();
      expect(calls("agent_session_agent_account")).toEqual([
        { agent: "codex", plan: null },
        { agent: "codex", plan: WORK },
      ]);
    });
  });
  describe("updates", () => {
    it("shows a newer version on the row and in the detail, with the manual command", async () => {
      mockAgents([claude(), codex()], { get_cli_updates: () => cliUpdates([CLAUDE_UPDATE]) });
      renderPage();
      const pane = await screen.findByRole("region", { name: "Claude Code" });
      expect(await within(pane).findByText("2.1.341 available")).toBeTruthy();
      expect(screen.getByRole("button", { name: /Claude Code v2.1.340/ }).textContent).toContain("Update available");
      expect(screen.getByRole("button", { name: /Codex v0/ }).textContent).not.toContain("Update available");
      expect(within(pane).getByText(`'${CLAUDE}' update`)).toBeTruthy();
      // The Version panel's button replaces the terminal one, so there is one Update.
      expect(within(pane).getAllByRole("button", { name: "Update" })).toHaveLength(1);
    });

    it("updates the CLI and checks it again when the update ends", async () => {
      mockAgents([claude()], {
        get_cli_updates: () => cliUpdates([CLAUDE_UPDATE]),
        update_agent_cli: () =>
          cliUpdates([{ ...CLAUDE_UPDATE, installed: "2.1.341", updateAvailable: false, status: { status: "updated", version: "2.1.341" } }]),
      });
      renderPage();
      const pane = await screen.findByRole("region", { name: "Claude Code" });
      fireEvent.click(await within(pane).findByRole("button", { name: "Update" }));
      await settle();
      expect(calls("update_agent_cli")).toEqual([{ agent: "claude" }]);
      expect(within(pane).getByText("Updated to 2.1.341.")).toBeTruthy();
      expect(screen.getByRole("button", { name: /Claude Code v2.1.340/ }).textContent).toContain("Updated to 2.1.341");
      expect(calls("agent_session_list_agents")).toHaveLength(2);
    });

    it.each([
      [{ status: "updating" } as const, "Updating…"],
      [{ status: "failed", message: "npm ERR! EACCES" } as const, "Update failed"],
    ])("shows the %o status on the row", async (status, text) => {
      mockAgents([claude()], { get_cli_updates: () => cliUpdates([{ ...CLAUDE_UPDATE, status }]) });
      renderPage();
      await screen.findByRole("region", { name: "Claude Code" });
      await settle();
      expect(screen.getByRole("button", { name: /Claude Code v2.1.340/ }).textContent).toContain(text);
    });

    it("shows why an update failed in the detail", async () => {
      mockAgents([claude()], {
        get_cli_updates: () => cliUpdates([{ ...CLAUDE_UPDATE, status: { status: "failed", message: "npm ERR! EACCES" } }]),
      });
      renderPage();
      const pane = await screen.findByRole("region", { name: "Claude Code" });
      expect(await within(pane).findByText("Update failed: npm ERR! EACCES")).toBeTruthy();
    });

    it("turns auto-update off", async () => {
      mockAgents([claude()]);
      renderPage();
      const toggle = await screen.findByRole("switch", { name: "Keep agent CLIs up to date" });
      expect(toggle).toHaveAttribute("aria-checked", "true");
      expect(toggle).not.toHaveAttribute("title");
      fireEvent.click(toggle);
      await settle();
      expect(calls("set_auto_update_agent_clis")).toEqual([{ enabled: false }]);
      expect(toggle).toHaveAttribute("aria-checked", "false");
    });

    it("offers Update all only with auto-update off and two or more updates", async () => {
      let state = cliUpdates([CLAUDE_UPDATE, CODEX_UPDATE]);
      mockAgents([claude(), codex()], { get_cli_updates: () => state, update_all_agent_clis: () => cliUpdates([], { autoUpdate: false }) });
      const { unmount } = renderPage();
      await screen.findByRole("region", { name: "Claude Code" });
      await settle();
      expect(screen.queryByRole("button", { name: "Update all" })).toBeNull();
      unmount();

      state = cliUpdates([CLAUDE_UPDATE], { autoUpdate: false });
      const second = renderPage();
      await screen.findByRole("region", { name: "Claude Code" });
      await settle();
      expect(screen.queryByRole("button", { name: "Update all" })).toBeNull();
      second.unmount();

      state = cliUpdates([CLAUDE_UPDATE, CODEX_UPDATE], { autoUpdate: false });
      renderPage();
      fireEvent.click(await screen.findByRole("button", { name: "Update all" }));
      await settle();
      expect(calls("update_all_agent_clis")).toHaveLength(1);
      expect(screen.queryByRole("button", { name: "Update all" })).toBeNull();
    });

    it("checks for new versions from the header", async () => {
      mockAgents([claude()], { check_cli_updates: () => cliUpdates([CLAUDE_UPDATE]) });
      renderPage();
      await screen.findByRole("region", { name: "Claude Code" });
      await settle();
      fireEvent.click(screen.getByRole("button", { name: /Checked/ }));
      await settle();
      expect(calls("check_cli_updates")).toHaveLength(1);
      expect(calls("agent_session_list_agents")).toHaveLength(2);
      expect(screen.getByRole("button", { name: /Claude Code v2.1.340/ }).textContent).toContain("Update available");
    });
  });
});
