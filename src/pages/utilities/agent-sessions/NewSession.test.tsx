/**
 * The new-session screen starts from the project's last pick, then the new
 * session defaults in Settings > Workspace, then the built-in fallbacks.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import NewSession from "./NewSession";
import { resetSessionDefaultsForTests } from "../../../lib/sessionDefaultsSetting";
import type { AgentId, AgentSetup, ModelOption, SessionDefaults } from "../../../lib/agentSessions";

const AGENTS: AgentSetup[] = [
  { agent: "claude", label: "Claude", state: "ready", version: "2", message: null, fix: null },
  { agent: "codex", label: "Codex", state: "ready", version: "1", message: null, fix: null },
];

const MODELS: Record<AgentId, ModelOption[]> = {
  claude: [{ id: "opus", label: "Opus", efforts: ["low", "high"], isDefault: false, defaultEffort: null }],
  codex: [{ id: "gpt", label: "GPT", efforts: ["low", "high"], isDefault: true, defaultEffort: null }],
};

const DEFAULTS: SessionDefaults = {
  agent: "codex",
  claude: { model: "opus", effort: "high" },
  codex: { model: "gpt", effort: "high" },
  permission_mode: "plan",
  worktree: true,
};

/** Route the commands the screen calls. `settings` answers read_settings. */
function mockScreen(
  settings: () => unknown,
  repositories: { projectIsRepository: boolean; repositories: string[] } = {
    projectIsRepository: true,
    repositories: [],
  },
) {
  mockInvoke({
    read_settings: settings,
    agent_session_models: (args: InvokeArgs) => MODELS[(args as { agent: AgentId }).agent],
    agent_session_default_choice: { model: null, effort: null },
    agent_session_worktree_repositories: repositories,
  });
}

function renderScreen() {
  render(
    <NewSession
      agents={AGENTS}
      projects={[{ key: "key-app", name: "App", directory: "/tmp/app" }]}
      preferredProject={null}
      onRecheck={async () => {}}
      onStarted={() => {}}
    />,
  );
}

const modeButton = () => screen.getByRole("button", { name: "Permission mode" });
const whereButton = () => screen.getByRole("button", { name: "Where" });
const modelButton = () => screen.getByRole("button", { name: "Model" });

describe("NewSession defaults", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
  });

  it("starts with the built-in fallbacks when no defaults are saved", async () => {
    mockScreen(() => ({ agent_sessions_enabled: true }));
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Claude/));
    expect(modeButton()).toHaveTextContent("Ask");
    expect(whereButton()).toHaveTextContent("Local");
  });

  it("starts with the saved agent, model, effort, mode and Where", async () => {
    mockScreen(() => ({ agent_session_defaults: DEFAULTS }));
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription("Codex GPT High"));
    expect(modeButton()).toHaveTextContent("Plan");
    expect(whereButton()).toHaveTextContent("Worktree");
  });

  it("lets the project's last pick win over the defaults", async () => {
    localStorage.setItem("automatic.agentSessions.mode.key-app", "acceptEdits");
    mockScreen(() => ({ agent_session_defaults: DEFAULTS }));
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Codex/));
    expect(modeButton()).toHaveTextContent("Accept edits");
  });

  it("never starts in Allow all", async () => {
    mockScreen(() => ({ agent_session_defaults: { ...DEFAULTS, permission_mode: "allowAll" } }));
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Codex/));
    expect(modeButton()).toHaveTextContent("Ask");
  });

  it("keeps what the user picked before the defaults arrived", async () => {
    let answer: (value: unknown) => void = () => {};
    mockScreen(() => new Promise((resolve) => (answer = resolve)));
    renderScreen();
    expect(modelButton()).toHaveAccessibleDescription(/^Claude/);

    fireEvent.click(modeButton());
    fireEvent.click(within(screen.getByRole("listbox", { name: "Permission mode" })).getByRole("option", { name: /Accept edits/ }));
    await act(async () => answer({ agent_session_defaults: DEFAULTS }));

    // The mode and the agent it was picked with stay. Where was not touched, so it follows the default.
    await waitFor(() => expect(whereButton()).toHaveTextContent("Worktree"));
    expect(modeButton()).toHaveTextContent("Accept edits");
    expect(modelButton()).toHaveAccessibleDescription(/^Claude/);
  });

  it("starts in the project folder when the default is a worktree and the folder has no repository", async () => {
    mockScreen(() => ({ agent_session_defaults: DEFAULTS }), { projectIsRepository: false, repositories: [] });
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Codex/));
    await waitFor(() => expect(whereButton()).toHaveTextContent("Local"));
    expect(screen.queryByText(/is not a git repository and has none inside it/)).toBeNull();
  });

  it("keeps a worktree the user picked, and says why it cannot start", async () => {
    mockScreen(() => ({ agent_sessions_enabled: true }), { projectIsRepository: false, repositories: [] });
    renderScreen();
    fireEvent.click(whereButton());
    fireEvent.click(within(screen.getByRole("listbox", { name: "Where" })).getByRole("option", { name: /New worktree/ }));
    expect(await screen.findByText(/is not a git repository and has none inside it/)).toBeTruthy();
    expect(whereButton()).toHaveTextContent("Worktree");
  });
});

describe("NewSession draft", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
  });

  it("puts a draft's project and text in the form without sending, and applies it once", async () => {
    mockScreen(() => ({}));
    const used: number[] = [];
    const projects = [
      { key: "key-app", name: "App", directory: "/tmp/app" },
      { key: "key-docs", name: "Docs", directory: "/tmp/docs" },
    ];
    const view = (draft: { id: number; project: string; text: string } | null) => (
      <NewSession
        agents={AGENTS}
        projects={projects}
        preferredProject={null}
        draft={draft}
        onDraftUsed={() => used.push(draft?.id ?? 0)}
        onRecheck={async () => {}}
        onStarted={() => {}}
      />
    );
    const { rerender } = render(view({ id: 1, project: "key-docs", text: "Tidy the memories" }));

    const message = screen.getByRole("textbox", { name: "Message" });
    await waitFor(() => expect(message).toHaveValue("Tidy the memories"));
    expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("Docs");
    expect(used).toEqual([1]);

    // Typing after the draft is kept when the same draft is passed again.
    fireEvent.change(message, { target: { value: "Edited" } });
    rerender(view({ id: 1, project: "key-docs", text: "Tidy the memories" }));
    expect(message).toHaveValue("Edited");
    expect(used).toEqual([1]);
  });
});
