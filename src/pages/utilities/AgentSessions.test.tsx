/**
 * The Workspace section's agent sessions: the trust review before a
 * folder's first session, the setup notice, opening a saved session from
 * the sidebar and resuming it.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { ask, message } from "@tauri-apps/plugin-dialog";
import AgentSessions from "./AgentSessions";
import { AgentSessionsProvider } from "./agent-sessions/AgentSessionsProvider";
import SessionList from "./agent-sessions/SessionList";
import type { AgentSetup, FolderTrust, ModelOption, SavedEvent, SessionSummary } from "../../lib/agentSessions";
import { saveEffort, saveModel } from "../../lib/agentSessions";

const SESSION_ID = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

const ready = (agent: "claude" | "codex", label: string): AgentSetup => ({
  agent,
  label,
  state: "ready",
  version: "1.0.0",
  message: null,
  fix: null,
});

const summary = (over: Partial<SessionSummary> = {}): SessionSummary => ({
  id: SESSION_ID,
  agent: "claude",
  project: "key-app",
  folder: "/work/app",
  title: "Fix the build",
  agentSessionId: "cli-1",
  startedAt: "2026-12-07T00:00:00Z",
  updatedAt: "2026-12-07T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  ...over,
});

const transcript: SavedEvent[] = [
  { seq: 1, event: { type: "userPrompt", text: "Fix the build" } },
  { seq: 2, event: { type: "messageChunk", text: "Done, the build passes." } },
  { seq: 3, event: { type: "exited", code: 0 } },
];

const model = (id: string, label: string, efforts: string[], isDefault = false): ModelOption => ({
  id,
  label,
  efforts,
  isDefault,
  defaultEffort: null,
});

const CLAUDE_MODELS = [model("opus", "Opus", ["low", "high", "xhigh"]), model("haiku", "Haiku", ["low", "high", "xhigh"])];
const CODEX_MODELS = [model("gpt-a", "GPT A", ["low", "ultra"], true), model("gpt-b", "GPT B", ["medium"])];

function routes(over: Record<string, InvokeRoute> = {}): Record<string, InvokeRoute> {
  return {
    agent_session_list_agents: [ready("claude", "Claude Code"), ready("codex", "Codex")],
    agent_session_models: (args: InvokeArgs) => (args?.agent === "codex" ? CODEX_MODELS : CLAUDE_MODELS),
    agent_session_list: [],
    get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
    agent_session_transcript: transcript,
    ...over,
  };
}

/** The Workspace sidebar list and the session pane, as App renders them. */
function page(active = true) {
  return (
    <AgentSessionsProvider active={active}>
      <SessionList onShowSessions={() => {}} />
      <AgentSessions />
    </AgentSessionsProvider>
  );
}

/** Type a message in the box and press Enter. */
function typeAndSend(text: string) {
  const box = screen.getByRole("textbox", { name: "Message" });
  fireEvent.change(box, { target: { value: text } });
  fireEvent.keyDown(box, { key: "Enter" });
}

/** Type `text`, wait until the message can be sent, then send it. */
async function sendWhenReady(text: string) {
  const box = screen.getByRole("textbox", { name: "Message" });
  fireEvent.change(box, { target: { value: text } });
  await waitFor(() => expect((screen.getByRole("button", { name: /send/i }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.keyDown(box, { key: "Enter" });
}

function callsTo(command: string) {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command);
}

describe("AgentSessions", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  it("asks to trust a folder, listing its own settings, before the first session", async () => {
    const untrusted: FolderTrust = {
      folder: "/work/app",
      trusted: false,
      fingerprint: "fp-1",
      settings: [
        { file: ".mcp.json", kind: "mcpServer", detail: "github: npx gh", addedByAutomatic: false },
        { file: ".claude/settings.json", kind: "allowedTool", detail: "Runs without asking: Bash(*)", addedByAutomatic: false },
        { file: ".claude/settings.json", kind: "hook", detail: "On Stop: ./ours.sh", addedByAutomatic: true },
      ],
    };
    let sessions: SessionSummary[] = [];
    mockInvoke(
      routes({
        agent_session_folder_trust: untrusted,
        agent_session_start: () => {
          sessions = [summary({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z" })];
          return SESSION_ID;
        },
        agent_session_list: () => sessions,
        agent_session_transcript: [],
        agent_session_prompt: "sent",
      }),
    );
    render(page());

    await screen.findByRole("option", { name: "Claude Code" });
    typeAndSend("Fix the build");
    expect(await screen.findByText("Trust this folder?")).toBeTruthy();
    expect(screen.getByText("Runs without asking: Bash(*)")).toBeTruthy();
    expect(screen.getByText("github: npx gh")).toBeTruthy();
    // A hook marked as Automatic's is still listed: the folder can set the mark.
    expect(screen.getByText("On Stop: ./ours.sh")).toBeTruthy();
    expect(screen.getByText("(marked as written by Automatic)")).toBeTruthy();
    expect(callsTo("agent_session_start")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: /Trust and start/ }));
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_trust_folder")[0][1]).toEqual({ project: "key-app", fingerprint: "fp-1" });
    // The message typed before the trust review is the session's first.
    await waitFor(() => expect(callsTo("agent_session_prompt")).toHaveLength(1));
    expect(callsTo("agent_session_prompt")[0][1]).toEqual({ sessionId: SESSION_ID, text: "Fix the build", attachments: [] });
    expect(await screen.findByRole("button", { name: /End session/ })).toBeTruthy();
  });

  it("starts in a new worktree, asking to trust it when its settings differ", async () => {
    const worktree = {
      folder: "/work/app/.automatic/worktrees/fix-1",
      branch: "fix/1",
      warnings: [],
      trust: { folder: "/work/app/.automatic/worktrees/fix-1", trusted: false, fingerprint: "wt-fp", settings: [] },
    };
    mockInvoke(
      routes({
        agent_session_worktree_repositories: { projectIsRepository: true, repositories: [] },
        agent_session_create_worktree: worktree,
        agent_session_start: SESSION_ID,
        agent_session_prompt: null,
      }),
    );
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    fireEvent.change(screen.getByRole("combobox", { name: "Where" }), { target: { value: "worktree" } });
    const branch = screen.getByRole("textbox", { name: "New branch" }) as HTMLInputElement;
    expect(branch.value).toMatch(/^session\/\d{8}-[0-9a-f]{4}$/);
    fireEvent.change(branch, { target: { value: "fix/1" } });
    await waitFor(() => expect(callsTo("agent_session_worktree_repositories")).toHaveLength(1));
    // A repository project folder needs no repository picked.
    expect(screen.queryByRole("combobox", { name: "Repository" })).toBeNull();
    await sendWhenReady("Fix the build");

    expect(await screen.findByText("Trust this folder?")).toBeTruthy();
    expect(callsTo("agent_session_create_worktree")[0][1]).toEqual({
      project: "key-app",
      branch: "fix/1",
      repository: null,
    });
    // The project folder's own trust is not asked for.
    expect(callsTo("agent_session_folder_trust")).toHaveLength(0);
    expect(callsTo("agent_session_start")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: /Trust and start/ }));
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_trust_worktree")[0][1]).toEqual({
      project: "key-app",
      worktree: worktree.folder,
      fingerprint: "wt-fp",
    });
    expect(callsTo("agent_session_start")[0][1]).toMatchObject({
      project: "key-app",
      worktree: { folder: worktree.folder, branch: "fix/1" },
    });
    expect(callsTo("agent_session_create_worktree")).toHaveLength(1);
  });

  it("makes the worktree from a picked repository when the project folder holds several", async () => {
    const folder = "/work/app/.automatic/worktrees/web/fix-1";
    mockInvoke(
      routes({
        agent_session_worktree_repositories: { projectIsRepository: false, repositories: ["crm", "web"] },
        agent_session_create_worktree: {
          folder,
          branch: "fix/1",
          warnings: [],
          trust: { folder, trusted: true, fingerprint: "wt-fp", settings: [] },
        },
        agent_session_start: SESSION_ID,
        agent_session_prompt: null,
      }),
    );
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    fireEvent.change(screen.getByRole("combobox", { name: "Where" }), { target: { value: "worktree" } });
    fireEvent.change(screen.getByRole("textbox", { name: "New branch" }), { target: { value: "fix/1" } });
    const picker = (await screen.findByRole("combobox", { name: "Repository" })) as HTMLSelectElement;
    expect(picker.value).toBe("crm");
    fireEvent.change(picker, { target: { value: "web" } });
    await sendWhenReady("Fix the build");

    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_create_worktree")[0][1]).toEqual({
      project: "key-app",
      branch: "fix/1",
      repository: "web",
    });
    expect(callsTo("agent_session_start")[0][1]).toMatchObject({ worktree: { folder, branch: "fix/1" } });
  });

  it("explains that a worktree needs a git repository when the project folder has none", async () => {
    mockInvoke(routes({ agent_session_worktree_repositories: { projectIsRepository: false, repositories: [] } }));
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    fireEvent.change(screen.getByRole("combobox", { name: "Where" }), { target: { value: "worktree" } });
    expect(await screen.findByText(/not a git repository and has none inside it/)).toBeTruthy();
    typeAndSend("Fix the build");
    expect(callsTo("agent_session_create_worktree")).toHaveLength(0);
  });

  it("starts with the chosen model and effort, and remembers them for the project", async () => {
    const trusted = { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] };
    mockInvoke(routes({ agent_session_folder_trust: trusted, agent_session_start: SESSION_ID, agent_session_prompt: "sent" }));
    const { unmount } = render(page());
    await screen.findByRole("option", { name: "Opus" });
    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "opus" } });
    fireEvent.change(screen.getByRole("combobox", { name: "Effort" }), { target: { value: "xhigh" } });
    typeAndSend("Hello");
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_start")[0][1]).toEqual({
      project: "key-app",
      agent: "claude",
      model: "opus",
      effort: "xhigh",
      permissionMode: "ask",
      worktree: null,
    });
    unmount();

    // A new chat starts from the last choice.
    render(page());
    await screen.findByRole("option", { name: "Opus" });
    expect((screen.getByRole("combobox", { name: "Model" }) as HTMLSelectElement).value).toBe("opus");
    expect((screen.getByRole("combobox", { name: "Effort" }) as HTMLSelectElement).value).toBe("xhigh");
  });

  it("keeps each model's effort in the project when the model is switched", async () => {
    mockInvoke(routes({ agent_session_folder_trust: { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] } }));
    render(page());
    await screen.findByRole("option", { name: "Opus" });
    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "opus" } });
    fireEvent.change(screen.getByRole("combobox", { name: "Effort" }), { target: { value: "high" } });
    // Haiku has never been used in this project, so it starts at Default effort.
    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "haiku" } });
    expect((screen.getByRole("combobox", { name: "Effort" }) as HTMLSelectElement).value).toBe("");
    fireEvent.change(screen.getByRole("combobox", { name: "Effort" }), { target: { value: "xhigh" } });
    // Back to Opus: its high is still there, not Haiku's XHigh.
    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "opus" } });
    expect((screen.getByRole("combobox", { name: "Effort" }) as HTMLSelectElement).value).toBe("high");
    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "haiku" } });
    expect((screen.getByRole("combobox", { name: "Effort" }) as HTMLSelectElement).value).toBe("xhigh");
  });

  it("offers the efforts of the chosen model, and drops one it does not accept", async () => {
    mockInvoke(routes());
    render(page());
    await screen.findByRole("option", { name: "Codex" });
    fireEvent.change(screen.getByRole("combobox", { name: "Agent" }), { target: { value: "codex" } });
    // With no model chosen, the efforts are those of Codex's default model.
    await screen.findByRole("option", { name: "GPT A" });
    expect(screen.getByRole("option", { name: "Ultra" })).toBeTruthy();
    fireEvent.change(screen.getByRole("combobox", { name: "Effort" }), { target: { value: "ultra" } });

    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "gpt-b" } });
    expect(screen.queryByRole("option", { name: "Ultra" })).toBeNull();
    expect((screen.getByRole("combobox", { name: "Effort" }) as HTMLSelectElement).value).toBe("");
  });

  it("starts on the defaults when the model list cannot be read", async () => {
    saveModel("key-app", "claude", "opus");
    saveEffort("key-app", "claude", "opus", "high");
    mockInvoke(
      routes({
        agent_session_models: () => Promise.reject(new Error("Claude Code is not installed")),
        agent_session_folder_trust: { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] },
        agent_session_start: SESSION_ID,
        agent_session_prompt: "sent",
      }),
    );
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    typeAndSend("Hello");
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_start")[0][1]).toEqual({
      project: "key-app",
      agent: "claude",
      model: null,
      effort: null,
      permissionMode: "ask",
      worktree: null,
    });
  });

  it("starts at once in a trusted folder", async () => {
    mockInvoke(
      routes({
        agent_session_folder_trust: { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] },
        agent_session_start: SESSION_ID,
        agent_session_prompt: "sent",
      }),
    );
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    typeAndSend("Hello");
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    await waitFor(() => expect(callsTo("agent_session_prompt")).toHaveLength(1));
    expect(screen.queryByText("Trust this folder?")).toBeNull();
    expect(callsTo("agent_session_trust_folder")).toHaveLength(0);
  });

  it("shows the fix for a signed-out agent and keeps Start off", async () => {
    mockInvoke(
      routes({
        agent_session_list_agents: [
          {
            agent: "claude",
            label: "Claude Code",
            state: "signedOut",
            version: "2.1.332",
            message: "Claude Code is not signed in.",
            fix: "claude auth login",
          },
        ],
      }),
    );
    render(page());
    expect(await screen.findByText("Claude Code is not signed in.")).toBeTruthy();
    expect(screen.getByText("claude auth login")).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Hello" } });
    const send = screen.getByRole("button", { name: "Send" }) as HTMLButtonElement;
    expect(send.disabled).toBe(true);
  });

  it("opens a saved session from its transcript and resumes it", async () => {
    mockInvoke(routes({ agent_session_list: [summary()] }));
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    expect(await screen.findByText("Done, the build passes.")).toBeTruthy();
    expect(screen.getByText("The session has ended.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Resume/ }));
    await waitFor(() => expect(callsTo("agent_session_resume")).toHaveLength(1));
    expect(callsTo("agent_session_resume")[0][1]).toEqual({ sessionId: SESSION_ID });
  });

  it("accepts a message once a resumed session is running, after its earlier end", async () => {
    mockInvoke(
      routes({
        agent_session_list: [summary({ running: true, activity: null })],
        agent_session_transcript: [...transcript, { seq: 4, event: { type: "resumed" } }],
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    expect(await screen.findByText("Resumed this session.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Resume/ })).toBeNull();
    expect(screen.getByRole("button", { name: /End session/ })).toBeTruthy();
    const message = screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement;
    expect(message.disabled).toBe(false);
  });

  it("shows a compact footer: provider, short model, effort size, and verbosity behind an eye", async () => {
    mockInvoke(
      routes({
        agent_session_list: [summary({ effort: "medium" })],
        agent_session_transcript: [
          { seq: 1, event: { type: "started", agentSessionId: "cli-1", model: "claude-opus-5-5" } },
          ...transcript.map((e) => ({ ...e, seq: e.seq + 1 })),
        ],
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    // With both agents ready the provider is a picker, showing the short name.
    const agentPicker = (await screen.findByRole("combobox", { name: "Agent" })) as HTMLSelectElement;
    expect(agentPicker.value).toBe("claude");
    expect(agentPicker.closest("label")?.firstChild?.textContent).toBe("Claude");
    // No model chosen: the picker shows the model the CLI reported.
    const modelPicker = screen.getByRole("combobox", { name: "Model" }) as HTMLSelectElement;
    expect(modelPicker.closest("label")?.textContent).toBe("Opus 5.5Default (Opus 5.5)OpusHaiku");
    const effortPicker = screen.getByRole("combobox", { name: "Effort" }) as HTMLSelectElement;
    expect(effortPicker.value).toBe("medium");
    expect(effortPicker.closest("label")?.firstChild?.textContent).toBe("M");

    // The verbosity picker shows only its icon; its value is in the menu alone.
    const verbosity = screen.getByRole("combobox", { name: "Verbosity" }) as HTMLSelectElement;
    expect(verbosity.value).toBe("all");
    const shown = screen.queryAllByText("All messages").filter((el) => el.tagName !== "OPTION");
    expect(shown).toHaveLength(0);
    fireEvent.change(verbosity, { target: { value: "hideTools" } });
    expect(localStorage.getItem("automatic.agentSessions.verbosity")).toContain("hideTools");
  });

  it("shows why a resume failed and lets the user try again", async () => {
    mockInvoke(
      routes({
        agent_session_list: [summary()],
        agent_session_resume: () => {
          throw new Error("Trust the folder '/work/app' before starting a session there");
        },
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    fireEvent.click(await screen.findByRole("button", { name: /Resume/ }));
    expect(await screen.findByText(/Trust the folder/)).toBeTruthy();
    await waitFor(() => expect((screen.getByRole("button", { name: /Resume/ }) as HTMLButtonElement).disabled).toBe(false));
  });

  it("checks the agent CLIs only once the Workspace section opens", async () => {
    mockInvoke(routes());
    const { rerender } = render(page(false));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(callsTo("agent_session_list_agents")).toHaveLength(0);

    rerender(page(true));
    await waitFor(() => expect(callsTo("agent_session_list_agents")).toHaveLength(1));
    rerender(page(false));
    rerender(page(true));
    expect(callsTo("agent_session_list_agents")).toHaveLength(1);
  });

  it("lists a project added after the section first opened", async () => {
    let summaries = [{ name: "App", local_key: "key-app", directory: "/work/app" }];
    mockInvoke(routes({ get_project_summaries: () => summaries }));
    const { rerender } = render(page());
    await screen.findByRole("option", { name: "App" });

    // Added in the Projects page while the section is open.
    summaries = [...summaries, { name: "Site", local_key: "key-site", directory: "/work/site" }];
    window.dispatchEvent(new CustomEvent("project-added", { detail: { name: "Site", local_key: "key-site" } }));
    expect(await screen.findByRole("option", { name: "Site" })).toBeTruthy();

    // Registered by an agent, which sends no event: seen on the next visit.
    summaries = [...summaries, { name: "Docs", local_key: "key-docs", directory: "/work/docs" }];
    rerender(page(false));
    rerender(page(true));
    expect(await screen.findByRole("option", { name: "Docs" })).toBeTruthy();
  });

  it("starts a new line on Shift+Enter instead of sending", async () => {
    mockInvoke(routes({ agent_session_folder_trust: { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] } }));
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    const box = screen.getByRole("textbox", { name: "Message" });
    fireEvent.change(box, { target: { value: "First line" } });
    fireEvent.keyDown(box, { key: "Enter", shiftKey: true });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(callsTo("agent_session_folder_trust")).toHaveLength(0);
  });

  it("starts in Allow all only after the user confirms it", async () => {
    const trusted = { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] };
    mockInvoke(routes({ agent_session_folder_trust: trusted, agent_session_start: SESSION_ID, agent_session_prompt: "sent" }));
    vi.mocked(ask).mockReset();
    vi.mocked(ask).mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    render(page());
    const picker = (await screen.findByRole("combobox", { name: "Permission mode" })) as HTMLSelectElement;
    expect(picker.value).toBe("ask");

    fireEvent.change(picker, { target: { value: "allowAll" } });
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(picker.value).toBe("ask"));

    fireEvent.change(picker, { target: { value: "allowAll" } });
    await waitFor(() => expect(picker.value).toBe("allowAll"));
    expect(picker.closest("label")?.className).toContain("text-danger");

    typeAndSend("Hello");
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_start")[0][1]).toMatchObject({ permissionMode: "allowAll" });
  });

  it("starts a new chat in the mode last picked in its project", async () => {
    const trusted = { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] };
    mockInvoke(
      routes({
        get_project_summaries: [
          { name: "App", local_key: "key-app", directory: "/work/app" },
          { name: "Site", local_key: "key-site", directory: "/work/site" },
        ],
        agent_session_folder_trust: trusted,
        agent_session_start: SESSION_ID,
        agent_session_prompt: null,
      }),
    );
    localStorage.setItem("automatic.agentSessions.mode.key-app", "acceptEdits");
    render(page());
    const picker = (await screen.findByRole("combobox", { name: "Permission mode" })) as HTMLSelectElement;
    await screen.findByRole("option", { name: "Site" });
    expect(picker.value).toBe("acceptEdits");

    // Another project has its own mode.
    const project = screen.getByRole("combobox", { name: "Project" }) as HTMLSelectElement;
    fireEvent.change(project, { target: { value: "key-site" } });
    await waitFor(() => expect(picker.value).toBe("ask"));
    fireEvent.change(picker, { target: { value: "plan" } });
    await waitFor(() => expect(picker.value).toBe("plan"));
    expect(localStorage.getItem("automatic.agentSessions.mode.key-site")).toBe("plan");

    fireEvent.change(project, { target: { value: "key-app" } });
    await waitFor(() => expect(picker.value).toBe("acceptEdits"));
    typeAndSend("Hello");
    await waitFor(() => expect(callsTo("agent_session_start")).toHaveLength(1));
    expect(callsTo("agent_session_start")[0][1]).toMatchObject({ project: "key-app", permissionMode: "acceptEdits" });
  });

  it("changes a running session's mode, asking once before Allow all", async () => {
    const running: SavedEvent[] = [
      { seq: 1, event: { type: "userPrompt", text: "Fix the build" } },
      { seq: 2, event: { type: "modeChanged", mode: "auto", nextTurn: false } },
    ];
    mockInvoke(
      routes({
        agent_session_list: [summary({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z", permissionMode: "ask" })],
        agent_session_transcript: running,
        agent_session_set_permission_mode: null,
      }),
    );
    vi.mocked(ask).mockReset();
    vi.mocked(ask).mockResolvedValue(true);
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    expect(await screen.findByText("Permission mode: Auto.")).toBeTruthy();
    const picker = screen.getByRole("combobox", { name: "Permission mode" }) as HTMLSelectElement;
    // The transcript's change wins over the record's mode.
    expect(picker.value).toBe("auto");
    expect(picker.closest("label")?.className).toContain("text-warning");

    fireEvent.change(picker, { target: { value: "plan" } });
    await waitFor(() => expect(callsTo("agent_session_set_permission_mode")).toHaveLength(1));
    expect(callsTo("agent_session_set_permission_mode")[0][1]).toEqual({ sessionId: SESSION_ID, mode: "plan" });
    expect(ask).not.toHaveBeenCalled();
    // The next new chat in the project starts in the picked mode.
    await waitFor(() => expect(localStorage.getItem("automatic.agentSessions.mode.key-app")).toBe("plan"));

    fireEvent.change(picker, { target: { value: "allowAll" } });
    await waitFor(() => expect(callsTo("agent_session_set_permission_mode")).toHaveLength(2));
    fireEvent.change(picker, { target: { value: "allowAll" } });
    await waitFor(() => expect(callsTo("agent_session_set_permission_mode")).toHaveLength(3));
    expect(ask).toHaveBeenCalledTimes(1);
    // Allow all is never carried over to a new chat.
    expect(localStorage.getItem("automatic.agentSessions.mode.key-app")).toBe("plan");
  });

  it("shows a question under Needs you and sends the answers, or skips it", async () => {
    const asking: SavedEvent[] = [
      { seq: 1, event: { type: "userPrompt", text: "Fix the build" } },
      { seq: 2, event: { type: "turnStarted" } },
      {
        seq: 3,
        event: {
          type: "questionAsked",
          requestId: "q1",
          answerAsMessage: false,
          questions: [
            {
              id: "0",
              header: "Target",
              question: "Which target?",
              options: [
                { label: "Debug", description: "Fast build" },
                { label: "Release", description: null },
              ],
              multiSelect: false,
              allowOther: true,
              secret: false,
            },
          ],
        },
      },
    ];
    mockInvoke(
      routes({
        agent_session_list: [summary({ running: true, activity: "question", activitySince: "2026-12-07T00:00:00Z" })],
        agent_session_transcript: asking,
        agent_session_answer_question: null,
      }),
    );
    render(page());
    expect(await screen.findByText("Needs you")).toBeTruthy();
    expect(screen.getByText(/Question ·/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Fix the build/ }));
    expect(await screen.findByText("Which target?")).toBeTruthy();
    const submit = screen.getByRole("button", { name: "Submit" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    fireEvent.click(screen.getByRole("radio", { name: /Release/ }));
    expect(submit.disabled).toBe(false);
    fireEvent.click(submit);
    await waitFor(() => expect(callsTo("agent_session_answer_question")).toHaveLength(1));
    expect(callsTo("agent_session_answer_question")[0][1]).toEqual({
      sessionId: SESSION_ID,
      requestId: "q1",
      answers: { "0": ["Release"] },
    });

    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    await waitFor(() => expect(callsTo("agent_session_answer_question")).toHaveLength(2));
    expect(callsTo("agent_session_answer_question")[1][1]).toEqual({ sessionId: SESSION_ID, requestId: "q1", answers: null });
  });

  it("locks the mode, model and effort of a session that is not running", async () => {
    mockInvoke(routes({ agent_session_list: [summary({ permissionMode: "plan", model: "haiku", effort: "high" })] }));
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    await screen.findByText("Done, the build passes.");
    const picker = screen.getByRole("combobox", { name: "Permission mode" }) as HTMLSelectElement;
    expect(picker.value).toBe("plan");
    expect(picker.disabled).toBe(true);
    for (const [name, value] of [["Model", "haiku"], ["Effort", "high"]]) {
      const select = screen.getByRole("combobox", { name }) as HTMLSelectElement;
      expect(select.value).toBe(value);
      expect(select.disabled).toBe(true);
    }
  });

  it("changes a running session's model and effort", async () => {
    const running: SavedEvent[] = [
      { seq: 1, event: { type: "userPrompt", text: "Fix the build" } },
      { seq: 2, event: { type: "choiceChanged", model: "opus", effort: "xhigh", nextTurn: false } },
    ];
    mockInvoke(
      routes({
        agent_session_list: [summary({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z", model: "haiku" })],
        agent_session_transcript: running,
        agent_session_set_choice: null,
      }),
    );
    vi.mocked(message).mockReset();
    vi.mocked(message).mockResolvedValue("Switch model");
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    expect(await screen.findByText("Model: Opus. Effort: XHigh.")).toBeTruthy();
    // The transcript's change wins over the record's model.
    const modelPicker = screen.getByRole("combobox", { name: "Model" }) as HTMLSelectElement;
    expect(modelPicker.value).toBe("opus");
    expect(modelPicker.disabled).toBe(false);

    fireEvent.change(modelPicker, { target: { value: "haiku" } });
    await waitFor(() => expect(callsTo("agent_session_set_choice")).toHaveLength(1));
    // Haiku has no effort saved in this project, so it starts at Default.
    expect(callsTo("agent_session_set_choice")[0][1]).toEqual({ sessionId: SESSION_ID, model: "haiku", effort: null });

    fireEvent.change(screen.getByRole("combobox", { name: "Effort" }), { target: { value: "" } });
    await waitFor(() => expect(callsTo("agent_session_set_choice")).toHaveLength(2));
    expect(callsTo("agent_session_set_choice")[1][1]).toEqual({ sessionId: SESSION_ID, model: "opus", effort: null });
    // Only the model change asked: an effort change keeps the cache.
    expect(message).toHaveBeenCalledTimes(1);
  });

  /** Open a running session whose transcript is `events`. */
  async function openRunning(events: SavedEvent[]) {
    mockInvoke(
      routes({
        agent_session_list: [summary({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z", model: "opus" })],
        agent_session_transcript: events,
        agent_session_set_choice: null,
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    return (await screen.findByRole("combobox", { name: "Model" })) as HTMLSelectElement;
  }

  it("asks before a model switch, and keeps the model when cancelled", async () => {
    vi.mocked(message).mockReset();
    vi.mocked(message).mockResolvedValue("Cancel");
    const picker = await openRunning([{ seq: 1, event: { type: "userPrompt", text: "Fix the build" } }]);

    fireEvent.change(picker, { target: { value: "haiku" } });
    await waitFor(() => expect(message).toHaveBeenCalledTimes(1));
    expect(vi.mocked(message).mock.calls[0][0]).toMatch(/whole conversation/);
    await waitFor(() => expect(picker.value).toBe("opus"));
    expect(callsTo("agent_session_set_choice")).toHaveLength(0);
  });

  it("stops asking after Switch, don't ask again", async () => {
    vi.mocked(message).mockReset();
    vi.mocked(message).mockResolvedValue("Switch, don't ask again");
    const picker = await openRunning([{ seq: 1, event: { type: "userPrompt", text: "Fix the build" } }]);

    fireEvent.change(picker, { target: { value: "haiku" } });
    await waitFor(() => expect(callsTo("agent_session_set_choice")).toHaveLength(1));
    fireEvent.change(picker, { target: { value: "" } });
    await waitFor(() => expect(callsTo("agent_session_set_choice")).toHaveLength(2));
    expect(message).toHaveBeenCalledTimes(1);
  });

  /** Open a running session of Claude with one message and both agents ready. */
  async function openForSwitch(events: SavedEvent[] = [{ seq: 1, event: { type: "userPrompt", text: "Fix the build" } }]) {
    mockInvoke(
      routes({
        agent_session_list: [summary({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z" })],
        agent_session_transcript: events,
        agent_session_switch_agent: null,
        agent_session_set_choice: null,
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    return (await screen.findByRole("combobox", { name: "Agent" })) as HTMLSelectElement;
  }

  it("switches a running session to the other agent after asking", async () => {
    vi.mocked(message).mockReset();
    vi.mocked(message).mockResolvedValue("Switch agent");
    saveModel("key-app", "codex", "gpt-b");
    saveEffort("key-app", "codex", "gpt-b", "medium");
    const picker = await openForSwitch();
    expect(picker.value).toBe("claude");

    fireEvent.change(picker, { target: { value: "codex" } });
    await waitFor(() => expect(callsTo("agent_session_switch_agent")).toHaveLength(1));
    expect(vi.mocked(message).mock.calls[0][1]).toMatchObject({ title: "Switch agent?" });
    // The new agent starts on the model last chosen for it in this project.
    expect(callsTo("agent_session_switch_agent")[0][1]).toEqual({
      sessionId: SESSION_ID,
      agent: "codex",
      model: "gpt-b",
      effort: "medium",
    });
  });

  it("keeps the agent when the switch is cancelled", async () => {
    vi.mocked(message).mockReset();
    vi.mocked(message).mockResolvedValue("Cancel");
    const picker = await openForSwitch();
    fireEvent.change(picker, { target: { value: "codex" } });
    await waitFor(() => expect(message).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(picker.value).toBe("claude"));
    expect(callsTo("agent_session_switch_agent")).toHaveLength(0);
  });

  it("locks the agent while a turn runs", async () => {
    const picker = await openForSwitch([
      { seq: 1, event: { type: "userPrompt", text: "Fix the build" } },
      { seq: 2, event: { type: "turnStarted" } },
    ]);
    expect(picker.disabled).toBe(true);
  });

  it("shares one don't-ask-again between model and agent switches", async () => {
    vi.mocked(message).mockReset();
    vi.mocked(message).mockResolvedValue("Switch, don't ask again");
    const picker = await openForSwitch();
    fireEvent.change(screen.getByRole("combobox", { name: "Model" }), { target: { value: "haiku" } });
    await waitFor(() => expect(callsTo("agent_session_set_choice")).toHaveLength(1));
    fireEvent.change(picker, { target: { value: "codex" } });
    await waitFor(() => expect(callsTo("agent_session_switch_agent")).toHaveLength(1));
    expect(message).toHaveBeenCalledTimes(1);
  });

  it("does not ask in a session with no messages yet", async () => {
    vi.mocked(message).mockReset();
    const picker = await openRunning([]);
    fireEvent.change(picker, { target: { value: "haiku" } });
    await waitFor(() => expect(callsTo("agent_session_set_choice")).toHaveLength(1));
    expect(message).not.toHaveBeenCalled();
  });
});

describe("AgentSessions attachments", () => {
  const trusted = { folder: "/work/app", trusted: true, fingerprint: "fp", settings: [] };
  const running = summary({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z" });

  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  it("sends picked files with a new chat's first message, after checking them", async () => {
    mockInvoke(
      routes({
        agent_session_folder_trust: trusted,
        agent_session_start: SESSION_ID,
        agent_session_prompt: "sent",
        agent_session_pick_files: ["/Users/me/shot.png", "/Users/me/notes.txt"],
        agent_session_check_attachments: null,
      }),
    );
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    expect(await screen.findByText("shot.png")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Remove notes.txt" }));
    expect(screen.queryByText("notes.txt")).toBeNull();

    typeAndSend("Look at this");
    await waitFor(() => expect(callsTo("agent_session_prompt")).toHaveLength(1));
    expect(callsTo("agent_session_check_attachments")[0][1]).toEqual({ attachments: ["/Users/me/shot.png"] });
    expect(callsTo("agent_session_prompt")[0][1]).toEqual({
      sessionId: SESSION_ID,
      text: "Look at this",
      attachments: ["/Users/me/shot.png"],
    });
  });

  it("keeps a new chat's message and files when a file is refused, and starts nothing", async () => {
    mockInvoke(
      routes({
        agent_session_folder_trust: trusted,
        agent_session_start: SESSION_ID,
        agent_session_pick_files: ["/Users/me/folder"],
        agent_session_check_attachments: () => Promise.reject("Could not attach folder. It is a folder. Attach files only."),
      }),
    );
    render(page());
    await screen.findByRole("option", { name: "Claude Code" });
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    await screen.findByText("folder");
    typeAndSend("Look");
    expect(await screen.findByText(/It is a folder/)).toBeTruthy();
    expect(callsTo("agent_session_start")).toHaveLength(0);
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("Look");
    expect(screen.getByText("folder")).toBeTruthy();
  });

  it("keeps the message and files in a session when sending fails, and clears them once sent", async () => {
    let fail = true;
    mockInvoke(
      routes({
        agent_session_list: [running],
        agent_session_transcript: [],
        agent_session_pick_files: ["/Users/me/big.png"],
        agent_session_prompt: () => (fail ? Promise.reject("Could not attach big.png. Images must be 3.75 MB or smaller.") : "sent"),
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Attach files" }));
    await screen.findByText("big.png");

    typeAndSend("Look");
    expect(await screen.findByText(/3.75 MB/)).toBeTruthy();
    const box = screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement;
    await waitFor(() => expect(box.value).toBe("Look"));
    expect(screen.getByText("big.png")).toBeTruthy();

    fail = false;
    typeAndSend("Look");
    await waitFor(() => expect(screen.queryByText("big.png")).toBeNull());
    expect(callsTo("agent_session_prompt")[1][1]).toEqual({ sessionId: SESSION_ID, text: "Look", attachments: ["/Users/me/big.png"] });
  });

  it("lists attached file names under the message", async () => {
    mockInvoke(
      routes({
        agent_session_list: [summary()],
        agent_session_transcript: [
          { seq: 1, event: { type: "userPrompt", text: "Fix the build", attachments: [{ name: "log.txt", path: "/c/1-log.txt" }] } },
        ],
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    expect(await screen.findByText("log.txt")).toBeTruthy();
  });

  it("clears a pending message and says it may still arrive", async () => {
    mockInvoke(
      routes({
        agent_session_list: [running],
        agent_session_transcript: [],
        agent_session_pick_files: ["/Users/me/a.txt"],
        agent_session_prompt: "pending",
      }),
    );
    render(page());
    fireEvent.click(await screen.findByRole("button", { name: /Fix the build/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Attach files" }));
    await screen.findByText("a.txt");
    typeAndSend("Look");
    expect(await screen.findByText(/It may still arrive/)).toBeTruthy();
    await waitFor(() => expect(screen.queryByText("a.txt")).toBeNull());
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe("");
  });
});
