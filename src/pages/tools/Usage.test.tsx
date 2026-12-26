import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { agentSetup } from "../../test/agentSetup";
import { AGENT_CLIS_CHANGED_EVENT, type AgentSetup, type PlanUsage, type UsageLimit } from "../../lib/agentSessions";
import { AgentCommandsProvider } from "../../components/terminal/AgentCommands";
import type { TerminalTab } from "../../components/terminal/TerminalContext";
import { forgetPlanUsage, forgetReading, READING_MAX_AGE_MS } from "../../lib/planUsage";
import { setUi2 } from "../../lib/ui2";
import Usage from "./Usage";

vi.mock("@tauri-apps/api/path", () => ({ homeDir: vi.fn().mockResolvedValue("/Users/you") }));

const terminal = vi.hoisted(() => ({ runCommand: vi.fn(), tabs: [] as TerminalTab[] }));
vi.mock("../../components/terminal/TerminalContext", () => ({ useTerminal: () => terminal }));

/** Saturday, 14:20 local time. */
const NOW = new Date(2026, 11, 26, 14, 20);
const WORK = "0123456789abcdef0123456789abcdef";
const SIGN_IN = "'/bin/claude' auth login";

const seconds = (date: Date) => date.getTime() / 1000;
const limit = (label: string, percent: number, over: Partial<UsageLimit> = {}): UsageLimit => ({
  label,
  percent,
  resetsAt: seconds(new Date(2026, 11, 29, 12)),
  windowMinutes: 10080,
  severity: percent >= 90 ? "danger" : percent >= 75 ? "warning" : "normal",
  model: null,
  ...over,
});
const usage = (limits: UsageLimit[], over: Partial<PlanUsage> = {}): PlanUsage => ({ plan: null, account: null, limits, ...over });
const account = (email: string, plan: string) => ({ email, plan, organisation: null, expires: null });

const claude = (over: Partial<AgentSetup> = {}) => agentSetup({ account: account("you@example.com", "Max (20x)"), ...over });
const claudeWork = (over: Partial<AgentSetup> = {}) =>
  agentSetup({ plan: WORK, planLabel: "Work", account: account("you@work.example", "Team"), ...over });
const codex = (over: Partial<AgentSetup> = {}) => agentSetup({ agent: "codex", label: "Codex", ...over });
const cursor = (over: Partial<AgentSetup> = {}) => agentSetup({ agent: "cursor", label: "Cursor", ...over });

type Answer = PlanUsage | (() => Promise<PlanUsage>);
type Check = AgentSetup | (() => Promise<AgentSetup>);
const keyOf = (args: InvokeArgs) => `${args?.agent}:${args?.plan ?? ""}`;

/** settings.json with the plans in `agents`, and with `off` turned off. */
function settingsFor(agents: AgentSetup[], off: string[]) {
  const cli = (agent: string) => ({
    enabled: !off.includes(agent),
    plans: agents.flatMap((a) => (a.agent === agent && a.plan !== null ? [{ id: a.plan, label: a.planLabel, home: "/h" }] : [])),
  });
  return { agent_clis: { claude: cli("claude"), codex: cli("codex"), cursor: cli("cursor") } };
}

/**
 * Answer the page's calls: the setup of each plan in `agents` (an agent not
 * in it is not installed), and each plan's usage by `agent:plan`. `checks`
 * replaces a setup's answer, and the agents in `off` are turned off.
 */
function answer(agents: AgentSetup[], plans: Record<string, Answer> = {}, { checks = {}, off = [] }: { checks?: Record<string, Check>; off?: string[] } = {}) {
  mockInvoke({
    read_settings: () => settingsFor(agents, off),
    agent_session_list_agents: () => agents,
    agent_session_check_agent: (args: InvokeArgs) => {
      const key = keyOf(args);
      const reply = checks[key] ?? agents.find((a) => `${a.agent}:${a.plan ?? ""}` === key);
      if (typeof reply === "function") return reply();
      return reply ?? agentSetup({ agent: args?.agent as AgentSetup["agent"], state: "notInstalled" });
    },
    agent_session_plan_usage: (args: InvokeArgs) => {
      const reply = plans[keyOf(args)];
      if (reply === undefined) throw new Error(`no answer for ${JSON.stringify(args)}`);
      return typeof reply === "function" ? reply() : reply;
    },
  });
}
const reads = () => invokeMock.mock.calls.filter(([name]) => name === "agent_session_plan_usage").map(([, args]) => args as InvokeArgs);

/** Let every promise already started finish, and render the result. */
const settle = () => act(() => vi.advanceTimersByTimeAsync(0));
async function open(props: Parameters<typeof Usage>[0] = {}) {
  const page = render(<Usage {...props} />, { wrapper: AgentCommandsProvider });
  await settle();
  return page;
}
const row = (name: string) => screen.getByRole("listitem", { name });
const refresh = () => screen.getByRole("button", { name: "Refresh" });

describe.each([
  ["old look", false],
  ["UI 2.0", true],
])("Tools > Usage in the %s", (_name, ui2) => {
  beforeEach(() => {
    vi.useFakeTimers({ now: NOW });
    resetInvokeMock();
    forgetPlanUsage();
    terminal.runCommand.mockReset().mockResolvedValue(null);
    terminal.tabs = [];
    setUi2(ui2);
  });
  afterEach(() => {
    act(() => setUi2(false));
    vi.useRealTimers();
  });

  it("lists each plan of the installed agents that are on, in Settings order", async () => {
    answer(
      [claude(), claudeWork(), codex(), cursor({ state: "notInstalled" })],
      { "claude:": usage([limit("Weekly", 58)]), [`claude:${WORK}`]: usage([limit("Weekly", 92)]) },
      { off: ["codex"] },
    );
    await open();
    const rows = within(screen.getByRole("list", { name: "Plans" })).getAllByRole("listitem");
    const names = rows.map((r) => r.getAttribute("aria-label")).filter((n) => n !== null);
    expect(names).toEqual(["Claude Code · Default", "Claude Code · Work"]);
    expect(row("Claude Code · Default")).toHaveTextContent("Max (20x) · you@example.com");
    expect(row("Claude Code · Work")).toHaveTextContent("92% used");
    expect(reads()).toEqual([{ agent: "claude", plan: null }, { agent: "claude", plan: WORK }]);
  });

  it("shows percent, pace and reset for every limit, a model's own included", async () => {
    answer([claude()], { "claude:": usage([limit("Weekly", 58), limit("Weekly · Fable", 71, { model: "Fable" })]) });
    await open();
    // 98 of the window's 168 hours have passed, which is 59%.
    expect(row("Claude Code")).toHaveTextContent(/Weekly58% used1 under paceresets Tue 12:00/);
    expect(row("Claude Code")).toHaveTextContent(/Weekly · Fable71% used12 over pace/);
    expect(screen.getByRole("meter", { name: "Weekly" })).toHaveAttribute("aria-valuenow", "58");
    expect(screen.getByText(/even rate of use/)).toBeInTheDocument();
  });

  it("shows no pace for a limit without a window, and none once the window has ended", async () => {
    answer([claude()], {
      "claude:": usage([
        limit("Monthly", 10, { resetsAt: null, windowMinutes: null }),
        limit("5-hour", 34, { resetsAt: seconds(new Date(2026, 11, 26, 14, 0)), windowMinutes: 300 }),
      ]),
    });
    await open();
    expect(row("Claude Code")).not.toHaveTextContent("pace");
    expect(row("Claude Code")).toHaveTextContent("34% usedhas reset since");
    expect(screen.queryByText(/even rate of use/)).toBeNull();
  });

  it("shows a plan as soon as it answers, whatever the others do", async () => {
    let finish: (value: PlanUsage) => void = () => {};
    answer([claude(), claudeWork(), codex()], {
      "claude:": () => new Promise((resolve) => (finish = resolve)),
      [`claude:${WORK}`]: () => Promise.reject("Claude Code did not report its plan limits in time"),
      "codex:": usage([limit("Weekly", 71)], { plan: "Plus", account: account("me@example.com", "ChatGPT Plus") }),
    });
    await open();
    expect(row("Codex")).toHaveTextContent("ChatGPT Plus · me@example.com");
    expect(row("Codex")).toHaveTextContent("71% used");
    expect(row("Claude Code · Work")).toHaveTextContent("Could not check this plan: Claude Code did not report its plan limits in time.");
    expect(row("Claude Code · Default")).toHaveTextContent("Checking…");
    expect(screen.getByRole("status")).toHaveTextContent("Checking 1 of 3 plans");
    expect(refresh()).toBeDisabled();

    finish(usage([limit("Weekly", 58)]));
    await settle();
    expect(row("Claude Code · Default")).toHaveTextContent("58% used");
    expect(screen.getByRole("status")).toHaveTextContent(/^Checked 2:20/);
    expect(refresh()).toBeEnabled();
  });

  it("shows the other plans while one CLI's setup check hangs", async () => {
    answer([claude(), claudeWork(), codex()], { [`claude:${WORK}`]: usage([limit("Weekly", 92)]), "codex:": usage([limit("Weekly", 71)]) }, {
      checks: { "claude:": () => new Promise(() => {}) },
    });
    await open();
    expect(row("Claude Code · Work")).toHaveTextContent("92% used");
    expect(row("Codex")).toHaveTextContent("71% used");
    expect(screen.getByRole("status")).toHaveTextContent("Checking 1 of 3 plans");
  });

  it("keeps the last figures when the CLI does not answer its setup check", async () => {
    const plans: Record<string, Answer> = { "claude:": usage([limit("Weekly", 58)]) };
    answer([claude()], plans);
    await open();
    answer([claude({ state: "unknown", account: null, message: "Claude Code did not answer as expected." })], plans);
    fireEvent.click(refresh());
    await settle();
    expect(row("Claude Code")).toHaveTextContent("Max (20x) · you@example.com");
    expect(row("Claude Code")).toHaveTextContent("58% used");
    expect(row("Claude Code")).toHaveTextContent(/Could not check this plan: Claude Code did not answer as expected\. These figures are from 2:20/);
    answer([claude()], plans);
    fireEvent.click(screen.getByRole("button", { name: "Try again: Claude Code" }));
    await settle();
    expect(row("Claude Code")).not.toHaveTextContent("Could not check");
  });

  it("reads a plan again after a failure, even with a recent reading", async () => {
    let fails = false;
    answer([claude()], { "claude:": () => (fails ? Promise.reject("No answer") : Promise.resolve(usage([limit("Weekly", 58)]))) });
    const page = await open();
    fails = true;
    fireEvent.click(refresh());
    await settle();
    page.unmount();
    await open();
    expect(reads()).toHaveLength(3);
    expect(row("Claude Code")).toHaveTextContent("Could not check this plan: No answer.");
  });

  it("can refresh again when the settings cannot be read after a failure", async () => {
    answer([claude()], { "claude:": () => Promise.reject("No answer") });
    (await open()).unmount();
    mockInvoke({ read_settings: () => Promise.reject("Settings cannot be read") });
    await open();
    expect(screen.getByRole("alert")).toHaveTextContent("Could not read the settings: Settings cannot be read.");
    expect(refresh()).toBeEnabled();
  });

  it("keeps the last figures when a check fails, says when they are from, and tries again", async () => {
    let fails = false;
    answer([claude()], { "claude:": () => (fails ? Promise.reject("The network is down.") : Promise.resolve(usage([limit("Weekly", 58)]))) });
    await open();
    fails = true;
    act(() => void vi.advanceTimersByTime(60 * 60_000));
    fireEvent.click(refresh());
    await settle();
    expect(row("Claude Code")).toHaveTextContent("58% used");
    expect(row("Claude Code")).toHaveTextContent(/Could not check this plan: The network is down\. These figures are from 2:20/);

    fails = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again: Claude Code" }));
    await settle();
    expect(row("Claude Code")).not.toHaveTextContent("Could not check");
    expect(screen.getByRole("status")).toHaveTextContent(/^Checked 3:20/);
  });

  it("reuses a recent reading when it opens again, and Refresh always asks", async () => {
    answer([claude()], { "claude:": usage([limit("Weekly", 58)]) });
    (await open()).unmount();
    (await open()).unmount();
    expect(reads()).toHaveLength(1);

    const page = await open();
    fireEvent.click(refresh());
    await settle();
    expect(reads()).toHaveLength(2);
    page.unmount();
    (await open()).unmount();
    expect(reads()).toHaveLength(2);

    vi.setSystemTime(Date.now() + READING_MAX_AGE_MS);
    await open();
    expect(reads()).toHaveLength(3);
  });

  it("shows the answer of a refresh that was still running when the page closed", async () => {
    let finish: (value: PlanUsage) => void = () => {};
    const plans: Record<string, Answer> = { "claude:": usage([limit("Weekly", 58)]) };
    answer([claude()], plans);
    const page = await open();
    plans["claude:"] = () => new Promise((resolve) => (finish = resolve));
    fireEvent.click(refresh());
    await settle();
    page.unmount();
    await open();
    expect(row("Claude Code")).toHaveTextContent("Checking…");
    finish(usage([limit("Weekly", 90)]));
    await settle();
    expect(row("Claude Code")).toHaveTextContent("90% used");
    expect(reads()).toHaveLength(2);
  });

  it("still reads a plan again when a refresh is cut short during its setup check", async () => {
    const plans: Record<string, Answer> = { "codex:": usage([limit("Weekly", 5)]) };
    answer([codex()], plans);
    const page = await open();
    plans["codex:"] = usage([limit("Weekly", 9)]);
    answer([codex()], plans, { checks: { "codex:": () => new Promise(() => {}) } });
    fireEvent.click(refresh());
    await settle();
    page.unmount();
    answer([codex()], plans);
    await open();
    expect(row("Codex")).toHaveTextContent("9% used");
    expect(reads()).toHaveLength(2);
  });

  it("keeps a sign-in it started running across a visit to another page", async () => {
    const signIn = { id: "signIn" as const, label: "Sign in", command: SIGN_IN };
    const tab: TerminalTab = { key: "1", place: "bottom", title: "", cwd: null, command: SIGN_IN, terminalId: "t", exit: null, error: null };
    answer([claude({ state: "signedOut", account: null, actions: [signIn] })], { "claude:": usage([limit("Weekly", 58)]) });
    const page = await open();
    fireEvent.click(screen.getByRole("button", { name: "Sign in: Claude Code" }));
    await settle();
    terminal.tabs = [tab];
    page.rerender(<p>Another page</p>);
    page.rerender(<Usage />);
    await settle();
    expect(screen.getByRole("button", { name: "Sign in: Claude Code" })).toBeDisabled();
    answer([claude()], { "claude:": usage([limit("Weekly", 58)]) });
    terminal.tabs = [{ ...tab, exit: { exitCode: 0, signal: null } }];
    page.rerender(<Usage />);
    await settle();
    expect(row("Claude Code")).toHaveTextContent("58% used");
  });

  it("gives the reason of the newest check, not of the one before", async () => {
    const plans: Record<string, Answer> = { "claude:": usage([limit("Weekly", 58)]) };
    answer([claude()], plans);
    await open();
    answer([claude({ state: "tooOld", message: "Claude Code is older than 2.0.0." })], plans);
    fireEvent.click(refresh());
    await settle();
    expect(row("Claude Code")).toHaveTextContent("Could not check this plan: Claude Code is older than 2.0.0.");
    answer([claude()], plans, { checks: { "claude:": () => Promise.reject("The settings are broken") } });
    fireEvent.click(refresh());
    await settle();
    expect(row("Claude Code")).toHaveTextContent("Could not check this plan: The settings are broken.");
    expect(row("Claude Code")).toHaveTextContent("58% used");
  });

  it("says once that a plan's folder is missing", async () => {
    const message = "The folder of Work is missing.";
    answer([claudeWork({ state: "signedOut", account: null, message, actionsProblem: message })]);
    await open();
    expect(row("Claude Code · Work").textContent?.split(message)).toHaveLength(2);
  });

  it("joins a read still running when the page opens again", async () => {
    answer([claude()], { "claude:": () => new Promise(() => {}) });
    (await open()).unmount();
    await open();
    expect(reads()).toHaveLength(1);
  });

  it.each([
    ["another email", account("other@example.com", "Pro")],
    ["another plan of the same email", account("you@example.com", "Team")],
  ])("never shows one account's figures for %s", async (_what, other) => {
    answer([claude()], { "claude:": usage([limit("Weekly", 58)]) });
    (await open()).unmount();
    answer([claude({ account: other })], { "claude:": () => Promise.reject("No answer") });
    await open();
    expect(row("Claude Code")).toHaveTextContent("Could not check this plan: No answer.");
    expect(row("Claude Code")).not.toHaveTextContent("58% used");
  });

  it("does not take an answer still on its way for the account before", async () => {
    let finish: (value: PlanUsage) => void = () => {};
    answer([claude()], { "claude:": () => new Promise((resolve) => (finish = resolve)) });
    (await open()).unmount();
    answer([claude({ account: account("other@example.com", "Pro") })], { "claude:": usage([limit("Weekly", 7)]) });
    const page = await open();
    finish(usage([limit("Weekly", 58)]));
    await settle();
    page.unmount();
    await open();
    expect(row("Claude Code")).toHaveTextContent("Pro · other@example.com");
    expect(row("Claude Code")).toHaveTextContent("7% used");
  });

  it("ignores a setup check of an earlier visit that ends late", async () => {
    let finish: (setup: AgentSetup) => void = () => {};
    const plans: Record<string, Answer> = { "claude:": usage([limit("Weekly", 58)]) };
    answer([claude()], plans, { checks: { "claude:": () => new Promise((resolve) => (finish = resolve)) } });
    (await open()).unmount();
    answer([claude()], plans);
    await open();
    finish(claude({ account: account("other@example.com", "Pro") }));
    await settle();
    expect(reads()).toHaveLength(1);
  });

  it("stays on Checking while the newest check of a plan runs, when an older one fails", async () => {
    const fail: ((reason: string) => void)[] = [];
    const signIn = { id: "signIn" as const, label: "Sign in", command: SIGN_IN };
    answer([claude({ state: "signedOut", account: null, actions: [signIn] }), codex()], {}, {
      checks: { "codex:": () => new Promise((_resolve, reject) => fail.push(reject)) },
    });
    const page = await open();
    fireEvent.click(screen.getByRole("button", { name: "Sign in: Claude Code" }));
    await settle();
    terminal.tabs = [{ key: "1", place: "bottom", title: "", cwd: null, command: SIGN_IN, terminalId: "t", exit: { exitCode: 0, signal: null }, error: null }];
    page.rerender(<Usage />);
    await settle();
    expect(fail).toHaveLength(2);
    fail[0]("Too late");
    await settle();
    expect(refresh()).toBeDisabled();
    expect(page.container).not.toHaveTextContent("Too late");
  });

  it("asks again after the readings are dropped, as a sign-in in Settings does", async () => {
    answer([codex()], { "codex:": usage([limit("Weekly", 5)]) });
    (await open()).unmount();
    forgetReading({ agent: "codex", plan: null });
    await open();
    expect(reads()).toHaveLength(2);
  });

  it("drops an answer asked for before the readings were dropped", async () => {
    let finish: (value: PlanUsage) => void = () => {};
    answer([codex()], { "codex:": () => new Promise((resolve) => (finish = resolve)) });
    (await open()).unmount();
    forgetReading({ agent: "codex", plan: null });
    finish(usage([limit("Weekly", 58)]));
    await settle();
    answer([codex()], { "codex:": usage([limit("Weekly", 7)]) });
    await open();
    expect(row("Codex")).toHaveTextContent("7% used");
  });

  it("says why a plan has no limits to show, and reads only the plans that can have them", async () => {
    answer(
      [
        claude({ state: "apiKey", account: null }),
        claudeWork({ state: "signedOut", account: null, message: "It is not signed in.", actionsProblem: "Its path cannot be used." }),
        codex(),
        cursor(),
      ],
      { "codex:": usage([]), "cursor:": usage([], { account: account("you@example.com", "Pro+") }) },
    );
    await open();
    expect(row("Claude Code · Default")).toHaveTextContent("Signed in with an API key. It is billed per token, so it has no plan limits.");
    expect(row("Claude Code · Work")).toHaveTextContent("It is not signed in. Its path cannot be used.");
    expect(row("Codex")).toHaveTextContent("Codex reports no limits for this plan.");
    expect(row("Cursor")).toHaveTextContent("Pro+ · you@example.comCursor does not report plan limits.");
    expect(reads()).toHaveLength(2);
  });

  it("signs in from the row, and reads the plan when the sign-in ends", async () => {
    const plans: Record<string, Answer> = { "claude:": usage([limit("Weekly", 58)]) };
    const signIn = { id: "signIn" as const, label: "Sign in", command: SIGN_IN };
    answer([claude({ state: "signedOut", account: null, actions: [signIn] })], plans);
    const page = await open();
    expect(row("Claude Code")).toHaveTextContent("Signed out. Sign in to see this plan's usage.");
    const button = screen.getByRole("button", { name: "Sign in: Claude Code" });
    fireEvent.click(button);
    await settle();
    expect(terminal.runCommand).toHaveBeenCalledWith({ command: SIGN_IN, folder: "/Users/you" });
    expect(button).toBeDisabled();

    answer([claude()], plans);
    const announced = vi.fn();
    window.addEventListener(AGENT_CLIS_CHANGED_EVENT, announced, { once: true });
    const tab: TerminalTab = { key: "1", place: "bottom", title: "", cwd: null, command: SIGN_IN, terminalId: "t", exit: null, error: null };
    terminal.tabs = [tab];
    page.rerender(<Usage />);
    terminal.tabs = [];
    page.rerender(<Usage />);
    await settle();
    expect(row("Claude Code")).toHaveTextContent("58% used");
    expect(announced).toHaveBeenCalled();
  });

  it("says why a sign-in could not start", async () => {
    answer([claude({ state: "signedOut", actions: [{ id: "signIn", label: "Sign in", command: SIGN_IN }] })]);
    terminal.runCommand.mockResolvedValue("No terminal");
    await open();
    fireEvent.click(screen.getByRole("button", { name: "Sign in: Claude Code" }));
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent('Could not run "Sign in": No terminal.');
  });

  it("offers Coding agents settings with no agents, only where that page shows", async () => {
    answer([claude({ state: "notInstalled" })]);
    const onOpenAgentSettings = vi.fn();
    const page = await open({ onOpenAgentSettings });
    expect(screen.getByText("No coding agents found")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Open Coding agents settings" }));
    expect(onOpenAgentSettings).toHaveBeenCalled();
    page.rerender(<Usage />);
    expect(screen.queryByRole("button", { name: "Open Coding agents settings" })).toBeNull();
    expect(screen.queryByText(/turned off/)).toBeNull();
  });

  it("says that agents turned off are not listed when there is nothing else", async () => {
    answer([claude()], {}, { off: ["claude"] });
    const page = await open({ onOpenAgentSettings: vi.fn() });
    expect(screen.getByText("Agents turned off in Settings > Coding agents are not listed.")).toBeInTheDocument();
    // That page is hidden while agent sessions are off, so it is not named.
    page.rerender(<Usage />);
    expect(screen.getByText("Agents that are turned off are not listed.")).toBeInTheDocument();
  });

  it("says when the settings could not be read, and can try again", async () => {
    mockInvoke({ read_settings: () => Promise.reject("Settings cannot be read") });
    await open();
    expect(screen.getByRole("alert")).toHaveTextContent("Could not read the settings: Settings cannot be read.");
    answer([codex()], { "codex:": usage([limit("Weekly", 5)]) });
    fireEvent.click(refresh());
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(row("Codex")).toHaveTextContent("5% used");
  });
});
