import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { agentSetup } from "../../test/agentSetup";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { AGENT_CLIS_CHANGED_EVENT, type AgentId } from "../../lib/agentSessions";
import { forgetPlanUsage, recall, remember } from "../../lib/planUsage";
import { AgentCommandsProvider, useAgentCommands } from "./AgentCommands";
import type { TerminalTab } from "./TerminalContext";

vi.mock("@tauri-apps/api/path", () => ({ homeDir: vi.fn().mockResolvedValue("/Users/you") }));

const terminal = vi.hoisted(() => ({ runCommand: vi.fn(), tabs: [] as TerminalTab[] }));
vi.mock("./TerminalContext", () => ({ useTerminal: () => terminal }));

const LOGIN = "'/bin/codex' login";
const CODEX = { agent: "codex", plan: null } as const;
const CLAUDE = { agent: "claude", plan: null } as const;
const tab: TerminalTab = { key: "1", place: "bottom", title: "", cwd: null, command: LOGIN, terminalId: "t", exit: null, error: null };
const ended: TerminalTab = { ...tab, exit: { exitCode: 0, signal: null } };

const onEnded = vi.fn();
function Page() {
  const { running, run } = useAgentCommands(onEnded);
  return (
    <button type="button" disabled={running.has(LOGIN)} onClick={() => void run(LOGIN, CODEX)}>
      Switch account
    </button>
  );
}

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));
const read = (choice: { agent: AgentId; plan: string | null }) =>
  remember(choice, { reading: { usage: { plan: null, account: null, limits: [] }, account: null, at: Date.now() } });

describe("agent commands", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ agent_session_list_agents: () => [agentSetup()] });
    forgetPlanUsage();
    onEnded.mockReset();
    terminal.runCommand.mockReset().mockResolvedValue(null);
    terminal.tabs = [];
  });

  it("drops the plan's reading and tells New session when a sign-in ends after its page closed", async () => {
    const announced = vi.fn();
    window.addEventListener(AGENT_CLIS_CHANGED_EVENT, announced, { once: true });
    const app = render(<Page />, { wrapper: AgentCommandsProvider });
    fireEvent.click(screen.getByRole("button"));
    await settle();
    app.rerender(<p>Another page</p>);
    terminal.tabs = [tab];
    app.rerender(<p>Another page</p>);
    // Another page can read the old account while the sign-in still runs.
    read(CODEX);
    read(CLAUDE);
    terminal.tabs = [ended];
    app.rerender(<p>Another page</p>);
    await settle();
    expect(recall(CODEX).reading).toBeNull();
    expect(recall(CLAUDE).reading).not.toBeNull();
    expect(announced).toHaveBeenCalledTimes(1);
    expect(onEnded).not.toHaveBeenCalled();
  });

  it("tells the open page once, and leaves New session to it", async () => {
    const announced = vi.fn();
    window.addEventListener(AGENT_CLIS_CHANGED_EVENT, announced);
    const app = render(<Page />, { wrapper: AgentCommandsProvider });
    fireEvent.click(screen.getByRole("button"));
    await settle();
    expect(screen.getByRole("button")).toBeDisabled();
    terminal.tabs = [ended];
    app.rerender(<Page />);
    app.rerender(<Page />);
    await settle();
    window.removeEventListener(AGENT_CLIS_CHANGED_EVENT, announced);
    expect(onEnded).toHaveBeenCalledTimes(1);
    expect(announced).not.toHaveBeenCalled();
    expect(screen.getByRole("button")).toBeEnabled();
  });

  it("does not take an earlier tab of the same command for this one", async () => {
    terminal.tabs = [ended];
    const app = render(<Page />, { wrapper: AgentCommandsProvider });
    fireEvent.click(screen.getByRole("button"));
    await settle();
    terminal.tabs = [ended, { ...tab, key: "2" }];
    app.rerender(<Page />);
    expect(onEnded).not.toHaveBeenCalled();
    expect(screen.getByRole("button")).toBeDisabled();
  });

  it("can be tried again when the command could not start", async () => {
    terminal.runCommand.mockResolvedValue("No terminal");
    render(<Page />, { wrapper: AgentCommandsProvider });
    fireEvent.click(screen.getByRole("button"));
    await settle();
    expect(screen.getByRole("button")).toBeEnabled();
  });
});
