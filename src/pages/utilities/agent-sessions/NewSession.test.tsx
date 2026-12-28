/**
 * The new-session screen starts from the project's last pick, then the new
 * session defaults in Settings > Workspace, then the built-in fallbacks.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../test/tauriMock";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import NewSession from "./NewSession";
import { resetSessionDefaultsForTests } from "../../../lib/sessionDefaultsSetting";
import type { AgentId, AgentSetup, ModelOption, SessionDefaults } from "../../../lib/agentSessions";
import { agentSetup } from "../../../test/agentSetup";
import { chooseModel, openModelPicker } from "../../../test/footerPickers";
import { OPEN_SETTINGS_PAGE_EVENT } from "../../../lib/settingsNavigation";
import { untrustedFolder } from "../../../test/folderTrust";
import { sessionFixture } from "../../../test/agentMapFixtures";
import { deleteWorkType, GENERAL_WORK_TYPE, type WorkType } from "../../../lib/workTypes";

const AGENTS: AgentSetup[] = [
  agentSetup({ agent: "claude", label: "Claude", version: "2" }),
  agentSetup({ agent: "codex", label: "Codex", version: "1", program: "/usr/local/bin/codex" }),
];

const MODELS: Record<AgentId, ModelOption[]> = {
  claude: [{ id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null }],
  codex: [{ id: "gpt", label: "GPT", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: true, defaultEffort: null }],
  cursor: [{ id: "default[]", label: "Auto", group: null, effortKind: "effort", efforts: [], isDefault: true, defaultEffort: null }],
};

const DEFAULTS: SessionDefaults = {
  agent: "codex",
  claude: { model: "opus", effort: "high" },
  codex: { model: "gpt", effort: "high" },
  cursor: { model: null, effort: null },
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

function renderScreen(agents: AgentSetup[] = AGENTS) {
  render(
    <NewSession
      agents={agents}
      projects={[{ key: "key-app", name: "App", directory: "/tmp/app", readOnly: false }]}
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
    expect(whereButton()).toHaveTextContent("Project folder");
  });

  it("starts with the saved agent, model, effort, mode and Where", async () => {
    mockScreen(() => ({ agent_session_defaults: DEFAULTS }));
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription("Codex GPT High"));
    expect(modeButton()).toHaveTextContent("Plan");
    expect(whereButton()).toHaveTextContent("New worktree");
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
    await waitFor(() => expect(whereButton()).toHaveTextContent("New worktree"));
    expect(modeButton()).toHaveTextContent("Accept edits");
    expect(modelButton()).toHaveAccessibleDescription(/^Claude/);
  });

  it("starts in the project folder when the default is a worktree and the folder has no repository", async () => {
    mockScreen(() => ({ agent_session_defaults: DEFAULTS }), { projectIsRepository: false, repositories: [] });
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Codex/));
    await waitFor(() => expect(whereButton()).toHaveTextContent("Project folder"));
    expect(screen.queryByText(/is not a git repository and has none inside it/)).toBeNull();
  });

  it("keeps a worktree the user picked, and says why it cannot start", async () => {
    mockScreen(() => ({ agent_sessions_enabled: true }), { projectIsRepository: false, repositories: [] });
    renderScreen();
    fireEvent.click(whereButton());
    fireEvent.click(within(screen.getByRole("listbox", { name: "Where" })).getByRole("option", { name: /New worktree/ }));
    expect(await screen.findByText(/is not a git repository and has none inside it/)).toBeTruthy();
    expect(whereButton()).toHaveTextContent("New worktree");
  });
});

describe("NewSession coding agents", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
  });

  it("leaves a turned-off agent out, and starts with one that is on", async () => {
    mockScreen(() => ({ agent_session_defaults: DEFAULTS }));
    renderScreen([AGENTS[0], { ...AGENTS[1], enabled: false }]);
    // Codex is the saved default, but it is off.
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Claude/));
    await openModelPicker();
    const panel = screen.getByRole("dialog", { name: "Model and effort" });
    expect(within(panel).queryByRole("button", { name: "Codex" })).toBeNull();
  });

  it("says when every agent is off, links to the settings, and cannot start", async () => {
    mockScreen(() => ({ agent_sessions_enabled: true }));
    renderScreen(AGENTS.map((a) => ({ ...a, enabled: false })));
    expect(await screen.findByText(/Every coding agent is turned off/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Open Coding agents settings" })).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Fix the build" } });
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
    // The Skills dialog says why a run cannot start.
    fireEvent.click(screen.getByRole("button", { name: /Skills/ }));
    expect(await screen.findByText("This agent is turned off in Settings > Coding agents.")).toBeTruthy();
  });

  it("links a setup problem to Settings > Coding agents", async () => {
    mockScreen(() => ({ agent_sessions_enabled: true }));
    renderScreen([
      agentSetup({ state: "signedOut", message: "Claude Code is not signed in.", fix: "'/usr/local/bin/claude' auth login" }),
    ]);
    expect(await screen.findByText("Claude Code is not signed in.")).toBeTruthy();
    const opened: string[] = [];
    const listener = (e: Event) => opened.push((e as CustomEvent<string>).detail);
    window.addEventListener(OPEN_SETTINGS_PAGE_EVENT, listener);
    fireEvent.click(screen.getByRole("button", { name: "Open Coding agents settings" }));
    window.removeEventListener(OPEN_SETTINGS_PAGE_EVENT, listener);
    expect(opened).toEqual(["coding-agents"]);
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
      { key: "key-app", name: "App", directory: "/tmp/app", readOnly: false },
      { key: "key-docs", name: "Docs", directory: "/tmp/docs", readOnly: false },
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

  describe("project picker", () => {
    // More projects than the dropdown lists in full.
    const MANY = Array.from({ length: 10 }, (_, i) => ({
      key: `key-p${i}`,
      name: `Project ${i}`,
      directory: `/work/p${i}`,
      readOnly: false,
    }));
    const renderMany = () =>
      render(
        <NewSession
          agents={AGENTS}
          projects={MANY}
          groups={[{ name: "Clients", projects: ["key-p7", "key-p8"] }]}
          sessions={[sessionFixture("s1", "key-p4"), sessionFixture("s2", "key-p2")]}
          preferredProject="key-p0"
          onRecheck={async () => {}}
          onStarted={() => {}}
        />,
      );
    const rows = () =>
      within(screen.getByRole("listbox", { name: "Project" }))
        .queryAllByRole("option")
        .map((o) => [o.getAttribute("data-section"), o.textContent]);

    it("lists the current project, favourites, then projects with open sessions", async () => {
      mockScreen(() => ({}));
      localStorage.setItem("automatic.favouriteProjects", JSON.stringify(["key-p5", "key-p4"]));
      renderMany();
      fireEvent.click(screen.getByRole("button", { name: "Project" }));
      expect(rows()).toEqual([
        ["Current", "Project 0"],
        ["Favourites", "Project 41 open"],
        ["Favourites", "Project 5"],
        ["Open sessions", "Project 21 open"],
      ]);
      expect(screen.getByRole("button", { name: /All projects \(10\)/ })).toBeInTheDocument();
      await waitFor(() => expect(screen.getByRole("textbox", { name: "Message" })).toBeInTheDocument());
    });

    it("searches every project by name, folder and group, and Enter picks the first", async () => {
      mockScreen(() => ({}));
      renderMany();
      fireEvent.click(screen.getByRole("button", { name: "Project" }));
      const search = screen.getByRole("combobox", { name: "Search projects" });
      fireEvent.change(search, { target: { value: "clients" } });
      expect(rows().map(([, text]) => text)).toEqual(["Project 7Clients", "Project 8Clients"]);
      fireEvent.change(search, { target: { value: "/work/p9" } });
      expect(rows().map(([, text]) => text)).toEqual(["Project 9"]);
      fireEvent.keyDown(search, { key: "Enter" });
      expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("Project 9");
      expect(screen.queryByRole("listbox", { name: "Project" })).toBeNull();
      await waitFor(() => expect(screen.getByRole("textbox", { name: "Message" })).toBeInTheDocument());
    });

    it("opens the full list with the search typed so far, and picks from it", async () => {
      mockScreen(() => ({}));
      renderMany();
      fireEvent.click(screen.getByRole("button", { name: "Project" }));
      fireEvent.change(screen.getByRole("combobox", { name: "Search projects" }), { target: { value: "Project 8" } });
      fireEvent.click(screen.getByRole("button", { name: /Search in the full list/ }));
      const dialog = screen.getByRole("dialog", { name: "Choose a project" });
      expect(within(dialog).getByRole("textbox", { name: "Search projects" })).toHaveValue("Project 8");
      fireEvent.click(within(dialog).getByRole("option", { name: /Project 8/ }));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("Project 8");
      await waitFor(() => expect(screen.getByRole("textbox", { name: "Message" })).toBeInTheDocument());
    });

    it("stars a project from the full list", async () => {
      mockScreen(() => ({}));
      renderMany();
      fireEvent.keyDown(window, { key: "o", metaKey: true });
      const dialog = screen.getByRole("dialog", { name: "Choose a project" });
      fireEvent.click(within(dialog).getByRole("button", { name: "Add Project 3 to favourites" }));
      expect(JSON.parse(localStorage.getItem("automatic.favouriteProjects") ?? "[]")).toEqual(["key-p3"]);
      expect(within(dialog).getByRole("button", { name: "Remove Project 3 from favourites" })).toBeInTheDocument();
      // Starring does not choose the project.
      expect(screen.getByRole("dialog")).toBeInTheDocument();
      fireEvent.keyDown(within(dialog).getByRole("textbox", { name: "Search projects" }), { key: "Escape" });
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("Project 0");
      expect(screen.getByRole("button", { name: "Project" })).toHaveFocus();
      // A second Cmd+O while the picker is open does not stack another.
      fireEvent.keyDown(window, { key: "o", metaKey: true });
      fireEvent.keyDown(window, { key: "o", metaKey: true });
      expect(screen.getAllByRole("dialog")).toHaveLength(1);
      await waitFor(() => expect(screen.getByRole("textbox", { name: "Message" })).toBeInTheDocument());
    });
  });

  it("an empty draft picks its project and keeps that project's unsent message", async () => {
    mockScreen(() => ({}));
    const projects = [
      { key: "key-app", name: "App", directory: "/tmp/app", readOnly: false },
      { key: "key-docs", name: "Docs", directory: "/tmp/docs", readOnly: false },
    ];
    const view = (draft: { id: number; project: string; text: string }) => (
      <NewSession
        agents={AGENTS}
        projects={projects}
        preferredProject={null}
        draft={draft}
        onDraftUsed={() => {}}
        onRecheck={async () => {}}
        onStarted={() => {}}
      />
    );
    const { rerender } = render(view({ id: 1, project: "key-docs", text: "Tidy the memories" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue("Tidy the memories"));
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Half typed" } });

    rerender(view({ id: 2, project: "key-app", text: "" }));
    expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("App");
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue("");

    rerender(view({ id: 3, project: "key-docs", text: "" }));
    expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("Docs");
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue("Half typed");
  });
});

const PROJECTS = [
  { key: "key-app", name: "App", directory: "/tmp/app", readOnly: false },
  { key: "key-site", name: "Site", directory: "/tmp/site", readOnly: false },
];

function screenFor(preferredProject: string | null, onStarted: (id: string) => void = () => {}) {
  return (
    <NewSession
      agents={AGENTS}
      projects={PROJECTS}
      preferredProject={preferredProject}
      onRecheck={async () => {}}
      onStarted={onStarted}
    />
  );
}

const messageBox = () => screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement;
const projectButton = () => screen.getByRole("button", { name: "Project" });

describe("NewSession unsent message", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
    sessionStorage.clear();
  });

  it("keeps the message after the screen closes", () => {
    mockScreen(() => ({}));
    const first = render(screenFor("key-app"));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    first.unmount();

    render(screenFor("key-app"));
    expect(messageBox().value).toBe("fix the build");
  });

  it("keeps a message for each project", () => {
    mockScreen(() => ({}));
    const view = render(screenFor("key-app"));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    view.rerender(screenFor("key-site"));
    expect(messageBox().value).toBe("");
    fireEvent.change(messageBox(), { target: { value: "new page" } });
    view.rerender(screenFor("key-app"));
    expect(messageBox().value).toBe("fix the build");
    view.rerender(screenFor("key-site"));
    expect(messageBox().value).toBe("new page");
  });

  it("moves the message to a picked project that has none", () => {
    mockScreen(() => ({}));
    render(screenFor("key-app"));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    fireEvent.click(projectButton());
    fireEvent.click(within(screen.getByRole("listbox", { name: "Project" })).getByRole("option", { name: /Site/ }));
    expect(messageBox().value).toBe("fix the build");
    expect(localStorage.getItem("automatic.agentSessions.draft.key-site")).toBe("fix the build");
    expect(localStorage.getItem("automatic.agentSessions.draft.key-app")).toBeNull();
  });

  it("keeps attached files, and drops one that can no longer be attached", async () => {
    sessionStorage.setItem("automatic.agentSessions.draftFiles.key-app", '["/tmp/kept.txt", "/tmp/gone.txt"]');
    mockInvoke({
      read_settings: {},
      agent_session_models: (args: InvokeArgs) => MODELS[(args as { agent: AgentId }).agent],
      agent_session_check_attachments: (args: InvokeArgs) =>
        (args as { attachments: string[] }).attachments[0] === "/tmp/gone.txt"
          ? Promise.reject(new Error("missing"))
          : undefined,
    });
    render(screenFor("key-app"));
    expect(screen.getByRole("button", { name: "Remove kept.txt" })).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("button", { name: "Remove gone.txt" })).toBeNull());
    expect(screen.getByRole("button", { name: "Remove kept.txt" })).toBeTruthy();
    expect(sessionStorage.getItem("automatic.agentSessions.draftFiles.key-app")).toBe('["/tmp/kept.txt"]');
  });

  it("forgets the message once the session starts", async () => {
    mockInvoke({
      read_settings: {},
      agent_session_models: (args: InvokeArgs) => MODELS[(args as { agent: AgentId }).agent],
      agent_session_folder_trust: { folder: "/tmp/app", trusted: true, settings: [], fingerprint: "f" },
      agent_session_start: "session-1",
      agent_session_prompt: "sent",
    });
    let started: string | null = null;
    render(screenFor("key-app", (id) => (started = id)));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(started).toBe("session-1"));
    await waitFor(() => expect(localStorage.getItem("automatic.agentSessions.draft.key-app")).toBeNull());
    expect(messageBox().value).toBe("");
  });

  it("forgets the message when the screen closes as the session starts", async () => {
    sessionStorage.setItem("automatic.agentSessions.draftFiles.key-app", '["/tmp/kept.txt"]');
    mockInvoke({
      read_settings: {},
      agent_session_models: (args: InvokeArgs) => MODELS[(args as { agent: AgentId }).agent],
      agent_session_check_attachments: undefined,
      agent_session_folder_trust: { folder: "/tmp/app", trusted: true, settings: [], fingerprint: "f" },
      agent_session_start: "session-1",
      agent_session_prompt: "sent",
    });
    let started: string | null = null;
    // The app swaps this screen for the session's chat once it starts.
    const view = render(
      screenFor("key-app", (id) => {
        started = id;
        view.unmount();
      }),
    );
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(started).toBe("session-1"));
    expect(localStorage.getItem("automatic.agentSessions.draft.key-app")).toBeNull();
    expect(sessionStorage.getItem("automatic.agentSessions.draftFiles.key-app")).toBeNull();

    render(screenFor("key-app"));
    expect(messageBox().value).toBe("");
  });
});

describe("NewSession archived projects", () => {
  const WITH_ARCHIVED = [
    { key: "key-old", name: "Old", directory: "/tmp/old", readOnly: false, archived: true },
    { key: "key-app", name: "App", directory: "/tmp/app", readOnly: false },
  ];

  function renderFor(preferredProject: string | null) {
    render(
      <NewSession
        agents={AGENTS}
        projects={WITH_ARCHIVED}
        preferredProject={preferredProject}
        onRecheck={async () => {}}
        onStarted={() => {}}
      />,
    );
  }

  const options = () =>
    within(screen.getByRole("listbox", { name: "Project" }))
      .getAllByRole("option")
      .map((o) => o.textContent);

  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
    sessionStorage.clear();
    mockScreen(() => ({}));
  });

  it("does not offer an archived project, and does not start on one", () => {
    renderFor(null);
    expect(projectButton()).toHaveTextContent("App");
    fireEvent.click(projectButton());
    expect(options().some((text) => text?.includes("Old"))).toBe(false);
  });

  it("keeps an archived project that is already chosen", () => {
    renderFor("key-old");
    expect(projectButton()).toHaveTextContent("Old");
    fireEvent.click(projectButton());
    expect(options().some((text) => text?.includes("Old"))).toBe(true);
  });
});

/** A promise the test settles by hand. */
function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

describe("NewSession start-up steps", () => {
  const FOLDER = "/tmp/app/.automatic/worktrees/session-1";
  const CHECKED_OUT = { folder: FOLDER, branch: "session/1", warnings: [], startBranch: "dev" };
  const TRUSTED = { folder: FOLDER, trusted: true, fingerprint: "wt-fp", settings: [] };
  const FINISHED = { ...CHECKED_OUT, warnings: ["git may list the worktree."], trust: TRUSTED };

  const status = () => screen.getByRole("status");
  const row = (step: string) => document.querySelector(`[data-step="${step}"]`) as HTMLElement;
  /** The worktree and session commands called so far, in order. */
  const startCalls = () =>
    invokeMock.mock.calls
      .map((c) => c[0] as string)
      .filter((cmd) =>
        [
          "agent_session_check_out_worktree",
          "agent_session_finish_worktree",
          "agent_session_worktree_trust",
          "agent_session_folder_trust",
          "agent_session_start",
          "agent_session_prompt",
        ].includes(cmd),
      );

  function mockStart(over: Record<string, unknown>) {
    mockInvoke({
      read_settings: {},
      agent_session_models: (args: InvokeArgs) => MODELS[(args as { agent: AgentId }).agent],
      agent_session_default_choice: { model: null, effort: null },
      agent_session_worktree_repositories: { projectIsRepository: true, repositories: [] },
      agent_session_prompt: "sent",
      ...over,
    });
  }

  async function sendInWorktree(onStarted: (id: string, sendError: string | null) => void = () => {}) {
    render(
      <NewSession
        agents={AGENTS}
        projects={PROJECTS}
        preferredProject="key-app"
        onRecheck={async () => {}}
        onStarted={onStarted}
      />,
    );
    fireEvent.click(whereButton());
    fireEvent.click(within(screen.getByRole("listbox", { name: "Where" })).getByRole("option", { name: /New worktree/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "New branch" }), { target: { value: "session/1" } });
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    const send = screen.getByRole("button", { name: "Send" });
    await waitFor(() => expect(send).toBeEnabled());
    fireEvent.click(send);
  }

  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
    sessionStorage.clear();
  });

  it("runs each step in order, then starts the session in the new worktree", async () => {
    const checkOut = deferred<typeof CHECKED_OUT>();
    const finish = deferred<typeof FINISHED>();
    mockStart({
      agent_session_check_out_worktree: () => checkOut.promise,
      agent_session_finish_worktree: () => finish.promise,
      agent_session_start: "session-1",
    });
    const started: [string, string | null][] = [];
    await sendInWorktree((id, sendError) => started.push([id, sendError]));

    await waitFor(() => expect(status()).toHaveTextContent("Checking out files"));
    expect(row("files")).toHaveTextContent("none");
    expect(row("config")).toHaveAttribute("data-state", "pending");
    // The steps show progress, so Send shows no spinner of its own.
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();

    await act(async () => checkOut.resolve(CHECKED_OUT));
    await waitFor(() => expect(status()).toHaveTextContent("Copying agent config"));
    expect(row("checkout")).toHaveAttribute("data-state", "done");

    await act(async () => finish.resolve(FINISHED));
    await waitFor(() => expect(started).toHaveLength(1));
    expect(startCalls()).toEqual([
      "agent_session_check_out_worktree",
      "agent_session_finish_worktree",
      "agent_session_start",
      "agent_session_prompt",
    ]);
    expect(invokeMock.mock.calls.find((c) => c[0] === "agent_session_finish_worktree")?.[1]).toEqual({
      project: "key-app",
      worktree: FOLDER,
      agent: "claude",
    });
    // The start branch Automatic chose goes to the session's record.
    expect(
      (invokeMock.mock.calls.find((c) => c[0] === "agent_session_start")?.[1] as { worktree: unknown }).worktree,
    ).toEqual({ folder: FOLDER, branch: "session/1", startBranch: "dev" });
    // The worktree's warnings still reach the chat.
    expect(started[0]).toEqual(["session-1", "The worktree was created, but: git may list the worktree."]);
  });

  it("shows a failed step's error, and tries again with the kept worktree", async () => {
    const second = deferred<string>();
    let starts = 0;
    mockStart({
      agent_session_check_out_worktree: CHECKED_OUT,
      agent_session_finish_worktree: FINISHED,
      agent_session_worktree_trust: TRUSTED,
      agent_session_start: () => {
        starts += 1;
        return starts === 1 ? Promise.reject("Claude Code is not signed in.") : second.promise;
      },
    });
    const started: string[] = [];
    await sendInWorktree((id) => started.push(id));

    await waitFor(() => expect(status()).toHaveTextContent("Session did not start"));
    expect(row("start")).toHaveAttribute("data-state", "failed");
    expect(screen.getAllByText("Claude Code is not signed in.")).toHaveLength(1);
    expect(row("send")).toHaveAttribute("data-state", "pending");
    expect(messageBox().value).toBe("fix the build");

    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(status()).toHaveTextContent("Starting agent"));
    expect(row("checkout")).toHaveTextContent("reused");
    expect(row("config")).toHaveTextContent("reused");
    expect(row("trust")).toHaveTextContent("trusted");
    await act(async () => second.resolve("session-1"));
    await waitFor(() => expect(started).toEqual(["session-1"]));
    expect(startCalls()).toEqual([
      "agent_session_check_out_worktree",
      "agent_session_finish_worktree",
      "agent_session_start",
      "agent_session_worktree_trust",
      "agent_session_start",
      "agent_session_prompt",
    ]);
  });

  it("cancels after the running step, keeps the worktree and message, and starts again", async () => {
    const checkOut = deferred<typeof CHECKED_OUT>();
    mockStart({
      agent_session_check_out_worktree: () => checkOut.promise,
      agent_session_finish_worktree: FINISHED,
      agent_session_start: "session-1",
    });
    const started: string[] = [];
    await sendInWorktree((id) => started.push(id));

    await waitFor(() => expect(status()).toHaveTextContent("Checking out files"));
    // The message box is locked while the steps run.
    expect(messageBox()).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(status()).toHaveTextContent("Cancelling…Checking out files");
    await act(async () => checkOut.resolve(CHECKED_OUT));

    await waitFor(() => expect(status()).toHaveTextContent("Start cancelled"));
    expect(row("checkout")).toHaveAttribute("data-state", "done");
    for (const step of ["config", "trust", "start", "send"]) expect(row(step)).toHaveTextContent("cancelled");
    expect(startCalls()).toEqual(["agent_session_check_out_worktree"]);
    // The message box unlocks with the message kept.
    expect(messageBox().value).toBe("fix the build");
    expect(messageBox()).toBeEnabled();
    expect(whereButton()).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: "Start again" }));
    await waitFor(() => expect(started).toEqual(["session-1"]));
    // The kept checkout is reused: only the config step runs on it.
    expect(startCalls()).toEqual([
      "agent_session_check_out_worktree",
      "agent_session_finish_worktree",
      "agent_session_start",
      "agent_session_prompt",
    ]);
  });

  it("skips the worktree steps in the project folder", async () => {
    const start = deferred<string>();
    mockStart({
      agent_session_folder_trust: { folder: "/tmp/app", trusted: true, settings: [], fingerprint: "f" },
      agent_session_start: () => start.promise,
    });
    render(screenFor("key-app"));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(status()).toHaveTextContent("Starting agent"));
    expect(row("checkout")).toHaveTextContent("no worktree");
    expect(row("config")).toHaveTextContent("no worktree");
    expect(row("trust")).toHaveTextContent("trusted");
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    await act(async () => start.resolve("session-1"));
  });

  it("waits on the trust review, and its Cancel stops the start", async () => {
    const untrusted = { ...TRUSTED, trusted: false };
    mockStart({
      agent_session_check_out_worktree: CHECKED_OUT,
      agent_session_finish_worktree: { ...FINISHED, trust: untrusted },
    });
    await sendInWorktree();

    expect(await screen.findByText("Trust this folder?")).toBeTruthy();
    expect(status()).toHaveTextContent("Waiting for you");
    expect(row("trust")).toHaveAttribute("data-state", "waiting");
    expect(row("trust")).toHaveTextContent("needs your review");
    expect(messageBox()).toBeDisabled();

    // The review's own Cancel: the checklist offers none while it waits.
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(status()).toHaveTextContent("Start cancelled"));
    expect(screen.queryByText("Trust this folder?")).toBeNull();
    for (const step of ["trust", "start", "send"]) expect(row(step)).toHaveTextContent("cancelled");
    expect(row("config")).toHaveAttribute("data-state", "done");
    expect(messageBox()).toBeEnabled();
    expect(startCalls()).not.toContain("agent_session_start");
  });

  it("counts the attached files", async () => {
    sessionStorage.setItem("automatic.agentSessions.draftFiles.key-app", '["/tmp/a.txt", "/tmp/b.txt"]');
    const start = deferred<string>();
    mockStart({
      agent_session_folder_trust: { folder: "/tmp/app", trusted: true, settings: [], fingerprint: "f" },
      agent_session_start: () => start.promise,
    });
    render(screenFor("key-app"));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(status()).toHaveTextContent("Starting agent"));
    expect(row("files")).toHaveAttribute("data-state", "done");
    expect(row("files")).toHaveTextContent("2 files");
    await act(async () => start.resolve("session-1"));
  });

  it("copies the config again on the kept checkout when that step failed", async () => {
    let finishes = 0;
    mockStart({
      agent_session_check_out_worktree: CHECKED_OUT,
      agent_session_finish_worktree: () => {
        finishes += 1;
        return finishes === 1 ? Promise.reject("The project is read only.") : FINISHED;
      },
      agent_session_start: "session-1",
    });
    const started: string[] = [];
    await sendInWorktree((id) => started.push(id));

    await waitFor(() => expect(status()).toHaveTextContent("Session did not start"));
    expect(row("config")).toHaveAttribute("data-state", "failed");
    expect(row("config")).toHaveTextContent("The project is read only.");
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(started).toEqual(["session-1"]));
    expect(startCalls()).toEqual([
      "agent_session_check_out_worktree",
      "agent_session_finish_worktree",
      "agent_session_finish_worktree",
      "agent_session_start",
      "agent_session_prompt",
    ]);
  });

  it("does not start again with an empty message box", async () => {
    const checkOut = deferred<typeof CHECKED_OUT>();
    mockStart({
      agent_session_check_out_worktree: () => checkOut.promise,
      agent_session_finish_worktree: FINISHED,
      agent_session_start: "session-1",
    });
    await sendInWorktree();
    await waitFor(() => expect(status()).toHaveTextContent("Checking out files"));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => checkOut.resolve(CHECKED_OUT));
    await waitFor(() => expect(status()).toHaveTextContent("Start cancelled"));

    fireEvent.change(messageBox(), { target: { value: "  " } });
    const again = screen.getByRole("button", { name: "Start again" });
    expect(again).toBeDisabled();
    fireEvent.click(again);
    await act(async () => {});
    expect(startCalls()).toEqual(["agent_session_check_out_worktree"]);
  });

  it("finishes the trust step before a cancel takes effect", async () => {
    const trust = deferred<unknown>();
    mockStart({
      agent_session_folder_trust: () => trust.promise,
      agent_session_start: "session-1",
    });
    render(screenFor("key-app"));
    fireEvent.change(messageBox(), { target: { value: "fix the build" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(status()).toHaveTextContent("Checking folder trust"));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => trust.resolve({ folder: "/tmp/app", trusted: true, settings: [], fingerprint: "f" }));

    await waitFor(() => expect(status()).toHaveTextContent("Start cancelled"));
    expect(row("trust")).toHaveAttribute("data-state", "done");
    expect(row("trust")).toHaveTextContent("trusted");
    expect(row("start")).toHaveTextContent("cancelled");
    expect(startCalls()).toEqual(["agent_session_folder_trust"]);
  });
});

describe("NewSession work types", () => {
  const FEATURE: WorkType = { ...GENERAL_WORK_TYPE, id: "new-feature", name: "New feature", instructions: "Plan.", effort: "high", worktree: true };
  const typeButton = () => screen.getByRole("button", { name: "Work type" });
  const pick = (picker: string, option: RegExp) => {
    fireEvent.click(screen.getByRole("button", { name: picker }));
    fireEvent.click(within(screen.getByRole("listbox", { name: picker })).getByRole("option", { name: option }));
  };
  const SONNET: ModelOption = { ...MODELS.claude[0]!, id: "sonnet", label: "Sonnet" };
  const renderWithTypes = async (
    repositories = { projectIsRepository: true, repositories: [] as string[] },
    general: WorkType = GENERAL_WORK_TYPE,
    shows = "Claude Opus Low",
    defaultType?: string,
  ) => {
    mockInvoke({
      read_settings: { agent_session_defaults: { ...DEFAULTS, agent: "claude", claude: { model: "opus", effort: "low" }, worktree: false, work_type: defaultType } },
      agent_session_models: (args: InvokeArgs) => {
        const { agent } = args as { agent: AgentId };
        return agent === "claude" ? [...MODELS.claude, SONNET] : MODELS[agent];
      },
      agent_session_default_choice: { model: null, effort: null },
      agent_session_worktree_repositories: repositories,
      agent_session_work_types: { types: [general, FEATURE], problem: null },
      agent_session_folder_trust: { trusted: true },
      agent_session_start: "session-1",
    });
    renderScreen();
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(shows));
  };

  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
  });

  it("starts with the user's edited General, also when the picked type is deleted", async () => {
    const edited: WorkType = { ...GENERAL_WORK_TYPE, name: "Usual", effort: "high", worktree: true, edited: true };
    await renderWithTypes(undefined, edited, "Claude Opus High");
    expect(typeButton()).toHaveTextContent("Work type: Usual");
    expect(whereButton()).toHaveTextContent("New worktree");

    pick("Work type", /New feature/);
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) =>
      cmd === "agent_session_work_types" ? Promise.resolve({ types: [edited], problem: null }) : answer(cmd, args),
    );
    await deleteWorkType(FEATURE.id);
    await waitFor(() => expect(typeButton()).toHaveTextContent("Work type: Usual"));
    expect(modelButton()).toHaveAccessibleDescription("Claude Opus High");
  });

  it("starts with the default type and its choices, and lets another pick win", async () => {
    await renderWithTypes(undefined, undefined, "Claude Opus High", "new-feature");
    expect(typeButton()).toHaveTextContent("Work type: New feature");
    expect(whereButton()).toHaveTextContent("New worktree");

    pick("Work type", /General/);
    expect(typeButton()).toHaveTextContent("Work type: General");
    expect(modelButton()).toHaveAccessibleDescription("Claude Opus Low");
    expect(whereButton()).toHaveTextContent("Project folder");
  });

  it("starts with General when the default type was deleted", async () => {
    await renderWithTypes(undefined, undefined, undefined, "deleted-type");
    expect(typeButton()).toHaveTextContent("Work type: General");
  });

  it.each(["read_settings", "agent_session_work_types"])("does not send before %s has given the default type", async (slow) => {
    let release = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    mockInvoke({
      read_settings: { agent_session_defaults: { ...DEFAULTS, agent: "claude", worktree: false, work_type: "quick" } },
      agent_session_models: MODELS.claude,
      agent_session_default_choice: { model: null, effort: null },
      agent_session_work_types: { types: [GENERAL_WORK_TYPE, { ...FEATURE, id: "quick", name: "Quick", worktree: null }], problem: null },
      agent_session_folder_trust: { trusted: true },
      agent_session_start: "session-1",
    });
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (cmd: string, args: InvokeArgs) => {
      if (cmd === slow) await gate;
      return answer(cmd, args);
    });
    renderScreen();
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Add a page" } });
    await act(async () => {});
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();

    release();
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("agent_session_start", expect.objectContaining({ workType: "quick", effort: "high" })),
    );
  });

  it.each(["read_settings", "agent_session_work_types"])("can still send when %s fails", async (broken) => {
    await renderWithTypes(undefined, undefined, "Claude Opus High", "new-feature");
    cleanup();
    resetSessionDefaultsForTests();
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) => (cmd === broken ? Promise.reject("broken") : answer(cmd, args)));
    renderScreen();
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Add a page" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    expect(typeButton()).toHaveTextContent("Work type: General");
  });

  it("fills in the type's effort and folder, and General brings the user's own back", async () => {
    await renderWithTypes();
    expect(typeButton()).toHaveTextContent("Work type: General");
    pick("Work type", /New feature/);
    expect(modelButton()).toHaveAccessibleDescription("Claude Opus High");
    expect(whereButton()).toHaveTextContent("New worktree");
    expect(screen.getByText("New feature set effort to High and the folder to New worktree. You can change either.")).toBeTruthy();

    pick("Work type", /General/);
    expect(modelButton()).toHaveAccessibleDescription("Claude Opus Low");
    expect(whereButton()).toHaveTextContent("Project folder");
    expect(Object.keys(localStorage).filter((k) => k.includes("effort"))).toEqual([]);
  });

  it("lets a later choice win, and starts the session with the type", async () => {
    await renderWithTypes();
    pick("Work type", /New feature/);
    pick("Where", /Project folder/);
    expect(whereButton()).toHaveTextContent("Project folder");
    await openModelPicker();
    fireEvent.click(within(screen.getByRole("listbox", { name: "Effort" })).getByRole("option", { name: "Low" }));
    expect(modelButton()).toHaveAccessibleDescription("Claude Opus Low");
    expect(screen.queryByText(/New feature set/)).toBeNull();

    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Add a page" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("agent_session_start", expect.objectContaining({ workType: "new-feature", effort: "low", worktree: null })),
    );
  });

  it("keeps the type's effort on another model or agent, without saving it as the user's own", async () => {
    await renderWithTypes();
    pick("Work type", /New feature/);
    await chooseModel(/^Sonnet/);
    expect(modelButton()).toHaveAccessibleDescription("Claude Sonnet High");
    fireEvent.click(screen.getByRole("button", { name: "Codex" }));
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Codex.*High$/));
    fireEvent.click(screen.getByRole("button", { name: "Claude" }));

    pick("Work type", /General/);
    await waitFor(() => expect(modelButton()).toHaveAccessibleDescription(/^Claude Sonnet/));
    expect(modelButton()).not.toHaveAccessibleDescription(/High/);
    expect(Object.values(localStorage)).not.toContain("high");
  });

  it("gives the effort the Default row names", async () => {
    await renderWithTypes();
    await chooseModel(/^Sonnet/);
    pick("Work type", /New feature/);
    await chooseModel(/^Default/);
    expect(modelButton()).toHaveAccessibleDescription("Claude Opus Low");
  });

  it("stays in the project folder when a worktree cannot be made", async () => {
    await renderWithTypes({ projectIsRepository: false, repositories: [] });
    pick("Work type", /New feature/);
    await waitFor(() => expect(whereButton()).toHaveTextContent("Project folder"));
    expect(screen.getByText("New feature set effort to High. You can change it.")).toBeTruthy();
  });

  it("runs a skill with the work type picked in the Skills list", async () => {
    await renderWithTypes();
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) => {
      if (cmd === "read_project") return Promise.resolve(JSON.stringify({ name: "App", skills: ["release-prep"] }));
      if (cmd === "get_skills") return Promise.resolve([{ name: "release-prep", description: null }]);
      return answer(cmd, args);
    });
    fireEvent.click(screen.getByRole("button", { name: "Skills" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Skills in App" }));
    fireEvent.click(dialog.getByRole("button", { name: "Work type" }));
    fireEvent.click(dialog.getByRole("option", { name: /New feature/ }));
    expect(dialog.getByRole("button", { name: "Work type" })).toHaveTextContent("New feature");
    expect(whereButton()).toHaveTextContent("New worktree");
    // The project folder keeps this test clear of the worktree steps.
    pick("Where", /Project folder/);

    fireEvent.click(await dialog.findByRole("button", { name: "Run release-prep" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("agent_session_start", expect.objectContaining({ workType: "new-feature", effort: "high" })),
    );
  });

  it("opens the editor without changing the type", async () => {
    await renderWithTypes();
    let page: unknown = null;
    const onOpen = (e: Event) => (page = (e as CustomEvent).detail);
    window.addEventListener(OPEN_SETTINGS_PAGE_EVENT, onOpen);
    pick("Work type", /Edit work types/);
    window.removeEventListener(OPEN_SETTINGS_PAGE_EVENT, onOpen);
    expect(page).toBe("work-types");
    expect(typeButton()).toHaveTextContent("Work type: General");
  });
});

describe("NewSession over several repositories", () => {
  const SET = "/tmp/app/.automatic/worktrees/.sets/fix-1";
  const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args);
  const trustOf = (trusted: readonly string[]) => [
    { repository: null, trust: untrustedFolder(SET, "set-fp", { trusted: true }) },
    ...["crm", "web"].map((repository) => ({ repository, trust: untrustedFolder(`${SET}/${repository}`, `${repository}-fp`, { trusted: trusted.includes(repository) }) })),
  ];
  const made = (trusted: readonly string[]) => ({
    folder: SET,
    branch: "fix/1",
    repositories: ["crm", "web"].map((name) => ({ name, folder: `${SET}/${name}`, startBranch: "main" })),
    warnings: [],
    trust: trustOf(trusted),
  });

  async function start(over: Parameters<typeof mockInvoke>[0]) {
    mockInvoke({
      read_settings: { agent_session_defaults: { ...DEFAULTS, agent: "claude" } },
      agent_session_models: MODELS.claude,
      agent_session_default_choice: { model: null, effort: null },
      agent_session_worktree_repositories: { projectIsRepository: false, repositories: ["crm", "sdk", "web"] },
      agent_session_start: "session-1",
      agent_session_prompt: "sent",
      ...over,
    });
    renderScreen();
    // The first repository is chosen until the user picks others.
    fireEvent.click(await screen.findByRole("button", { name: "Repositories: crm" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "web" }));
    fireEvent.change(screen.getByRole("textbox", { name: "New branch" }), { target: { value: "fix/1" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Add a field" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
  }

  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
  });

  it("makes one folder with every picked repository and starts there", async () => {
    await start({ agent_session_create_set: made(["crm", "web"]) });
    await waitFor(() => expect(calls("agent_session_start")).toHaveLength(1));
    expect(calls("agent_session_create_set")).toEqual([{ project: "key-app", branch: "fix/1", repositories: ["crm", "web"], agent: "claude" }]);
    expect(calls("agent_session_start")[0]).toMatchObject({
      worktree: null,
      set: { folder: SET, branch: "fix/1", repositories: [{ name: "crm", startBranch: "main" }, { name: "web", startBranch: "main" }] },
    });
    expect(calls("agent_session_check_out_worktree")).toEqual([]);
  });

  it("reviews only the repositories that are not trusted, and does not start before they are", async () => {
    await start({ agent_session_create_set: made(["crm"]), agent_session_trust_set: null });
    expect(await screen.findByRole("region", { name: "web" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "crm" })).toBeNull();
    expect(calls("agent_session_start")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Trust and start" }));
    await waitFor(() => expect(calls("agent_session_start")).toHaveLength(1));
    expect(calls("agent_session_trust_set")).toEqual([
      { project: "key-app", folder: SET, accepted: [{ repository: "web", shown: expect.objectContaining({ fingerprint: "web-fp" }), shownProject: null }] },
    ]);
  });

  it("starts nothing when the worktrees cannot be made, and makes them on the next try", async () => {
    let fail = true;
    await start({
      agent_session_create_set: () => (fail ? Promise.reject("web: the branch exists") : made(["crm", "web"])),
    });
    expect(await screen.findByText(/web: the branch exists/)).toBeInTheDocument();
    expect(calls("agent_session_start")).toEqual([]);
    fail = false;
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(calls("agent_session_start")).toHaveLength(1));
  });

  it("says so when a new choice of repositories replaces the branch name", async () => {
    await start({ agent_session_create_set: made(["crm"]) });
    await screen.findByRole("region", { name: "web" });
    fireEvent.click(screen.getAllByRole("button", { name: "Cancel" }).slice(-1)[0]!);
    // The list of repositories is still open.
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "web" })).toBeEnabled());
    fireEvent.click(screen.getByRole("checkbox", { name: "web" }));
    expect(await screen.findByText(/fix\/1 is already used by the worktrees/)).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "New branch" })).not.toHaveValue("fix/1");
  });

  it("keeps the folder after a cancelled review, and reads its trust again", async () => {
    await start({ agent_session_create_set: made(["crm"]), agent_session_set_trust: trustOf(["crm", "web"]) });
    await screen.findByRole("region", { name: "web" });
    // The start's own Cancel is above the review's.
    fireEvent.click(screen.getAllByRole("button", { name: "Cancel" }).slice(-1)[0]!);
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(calls("agent_session_start")).toHaveLength(1));
    expect(calls("agent_session_create_set")).toHaveLength(1);
    expect(calls("agent_session_set_trust")).toEqual([{ project: "key-app", folder: SET, repositories: ["crm", "web"], agent: "claude" }]);
  });
});
