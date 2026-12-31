/**
 * Each rail panel's actions: they fill the message box, attach files, or
 * call the backend command they name. Nothing is sent to the agent.
 */
import { invokeMock, resetInvokeMock, type InvokeArgs } from "../../../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { clearGitActivityCache } from "../../../workspace/projects/editor/useProjectGitActivity";
import { ContextsPanel } from "./ContextsPanel";
import { FeaturePanel } from "./FeaturePanel";
import { GitPanel } from "./GitPanel";
import { LoadoutPanel } from "./LoadoutPanel";
import { MemoryPanel } from "./MemoryPanel";
import { NotesPanel } from "./NotesPanel";
import { PullPanel } from "./PullPanel";
import { ScriptsPanel } from "./ScriptsPanel";
import { ServersPanel } from "./ServersPanel";
import { SyncPanel } from "./SyncPanel";
import { UsagePanel } from "./UsagePanel";
import { mockRail, PROJECT_KEY, project, PULLS_PLUGINS, renderInRail, SESSION_ID, sessionPull, storePulls, WORKTREE } from "./railFixtures";
import { resetInboxStoreForTests } from "../../../../plugins/github-prs/inboxStore";
import { resetOpenPullForTests, takePendingPull } from "../../../../plugins/github-prs/openPull";

const terminal = vi.hoisted(() => ({
  current: null as { runScript: (command: { folder: string; command: string }) => Promise<string | null> } | null,
}));
vi.mock("../../../../components/terminal/TerminalContext", () => ({ useOptionalTerminal: () => terminal.current }));

const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command);

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  clearGitActivityCache();
  terminal.current = null;
});

describe("ScriptsPanel", () => {
  const plugins = [{ id: "scripts", enabled: true }];
  const scripts = (folder: string) => ({
    scripts: [{ origin: "found", id: null, name: "check", command: "make check", detail: null, file: "Makefile", subdirectory: "", folder }],
    hidden: [],
    problems: ["Invalid package.json: expected a comma"],
  });

  it("reads and runs a worktree session's scripts in its worktree", async () => {
    const runScript = vi.fn().mockResolvedValue(null);
    terminal.current = { runScript };
    await mockRail({ list_app_plugins: plugins, list_project_scripts: scripts(WORKTREE.folder) });
    renderInRail(<ScriptsPanel />, WORKTREE);
    fireEvent.click(await screen.findByRole("button", { name: "Run check" }));
    expect(calls("list_project_scripts")).toEqual([["list_project_scripts", { project: PROJECT_KEY, folder: WORKTREE.folder }]]);
    expect(runScript).toHaveBeenCalledWith({ folder: WORKTREE.folder, command: "make check" });
    expect(screen.getByText("Invalid package.json: expected a comma")).toBeInTheDocument();
  });

  it("puts a request to run the script in the message box", async () => {
    await mockRail({ list_app_plugins: plugins, list_project_scripts: scripts("/work/app") });
    const spies = renderInRail(<ScriptsPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Add check to message" }));
    expect(spies.insert).toHaveBeenCalledWith("Run `make check` and tell me the result.");
    expect(calls("list_project_scripts")).toEqual([["list_project_scripts", { project: PROJECT_KEY, folder: null }]]);
    expect(screen.queryByRole("button", { name: "Run check" })).toBeNull();
  });

  it("says why a script did not start", async () => {
    terminal.current = { runScript: vi.fn().mockResolvedValue("the folder is gone.") };
    await mockRail({ list_app_plugins: plugins, list_project_scripts: scripts("/work/app") });
    const onDone = vi.fn();
    renderInRail(<ScriptsPanel onDone={onDone} />);
    const run = await screen.findByRole("button", { name: "Run check" });
    fireEvent.click(run);
    fireEvent.click(run);
    expect(await screen.findByText("Could not run check: the folder is gone.")).toBeInTheDocument();
    expect(onDone, "a double click must not close the panel over the reason").not.toHaveBeenCalled();
  });
});

describe("SyncPanel", () => {
  it("syncs the project and says when the session picks it up", async () => {
    await mockRail({
      check_project_drift: JSON.stringify({
        drifted: true,
        agents: [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: "CLAUDE.md", reason: "modified" }] }],
      }),
      sync_project: "ok",
    });
    renderInRail(<SyncPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Sync now" }));
    await waitFor(() => expect(calls("sync_project")).toEqual([["sync_project", { name: PROJECT_KEY }]]));
  });

  it("offers Review, not Sync now, for files edited outside Automatic", async () => {
    await mockRail({
      check_project_drift: JSON.stringify({
        drifted: true,
        agents: [],
        instruction_conflicts: [
          { filename: "CLAUDE.md", agent_labels: ["Claude Code"], disk_content: "a", automatic_content: "b" },
        ],
      }),
    });
    const spies = renderInRail(<SyncPanel />);
    expect(await screen.findByText("Changed outside Automatic")).toBeInTheDocument();
    expect(screen.getByText("CLAUDE.md")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Sync now" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    expect(spies.openProject).toHaveBeenCalledWith("summary");
  });

  it("stays open and names the files a sync did not change", async () => {
    await mockRail({
      check_project_drift: JSON.stringify({
        drifted: true,
        agents: [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: ".mcp.json", reason: "modified" }] }],
      }),
      sync_project: "ok",
    });
    const onDone = vi.fn();
    renderInRail(<SyncPanel onDone={onDone} />);
    fireEvent.click(await screen.findByRole("button", { name: "Sync now" }));
    expect(await screen.findByText("The sync did not change .mcp.json. Open the project to see why.")).toBeInTheDocument();
    expect(onDone).not.toHaveBeenCalled();
  });

  it("points a pending context to the project", async () => {
    await mockRail({ read_project: JSON.stringify(project({ contexts: ["docs"], pending_contexts: ["docs"] })) });
    const spies = renderInRail(<SyncPanel />);
    expect(await screen.findByText("Contexts wait for approval")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Sync now" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Review" }));
    expect(spies.openProject).toHaveBeenCalledWith("summary");
  });
});

describe("ContextsPanel", () => {
  it("tells the agent about a context by name and shows where it comes from", async () => {
    await mockRail({
      read_project: JSON.stringify(
        project({ contexts: ["auto", "later"], pending_contexts: ["later"], group_context_contributions: { Automatic: ["auto"] } }),
      ),
      list_contexts: [
        { slug: "auto", display_name: "Automatic", description: "", created_at: "", updated_at: "", location: "local", sources: [{ id: "pages", kind: "documentation", display_name: "", description: "" }] },
      ],
      list_context_documentation_pages: ["a.md", "b.md"],
    });
    const spies = renderInRail(<ContextsPanel />);
    const row = (await screen.findByText("Automatic")).closest("li")!;
    await waitFor(() => expect(row).toHaveTextContent('2 pages · from group "Automatic"'));
    expect(screen.getByText(/One context waits for approval/)).toBeInTheDocument();
    fireEvent.click(within(row).getByRole("button", { name: "Tell the agent about Automatic" }));
    expect(spies.insert).toHaveBeenCalledWith(
      'Read the "Automatic" context (auto) with automatic_read_context before you continue.',
    );
  });
});

describe("NotesPanel", () => {
  const docs = JSON.stringify({
    release: { path: ".automatic/docs/release.md", summary: "Release checklist" },
    plan: { path: "./docs/plan.md" },
    outside: { path: "/elsewhere/spec.md" },
    crafted: { path: ".automatic/docs/../../secret.md" },
    rmcp: { path: "https://docs.rs/rmcp", summary: "rmcp docs" },
  });

  it("attaches an entry by its key through the backend, and opens links", async () => {
    await mockRail({
      get_project_docs: docs,
      agent_session_offer_project_doc: (args: InvokeArgs) => `/real/app/${args?.docKey === "plan" ? "docs/plan.md" : ".automatic/docs/release.md"}`,
    });
    const spies = renderInRail(<NotesPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Attach release" }));
    await waitFor(() => expect(spies.attach).toHaveBeenLastCalledWith(["/real/app/.automatic/docs/release.md"]));
    fireEvent.click(screen.getByRole("button", { name: "Attach ./docs/plan.md" }));
    await waitFor(() => expect(spies.attach).toHaveBeenLastCalledWith(["/real/app/docs/plan.md"]));
    // The page names only the session, the project and the entry, never a path.
    expect(calls("agent_session_offer_project_doc")).toEqual([
      ["agent_session_offer_project_doc", { sessionId: SESSION_ID, project: PROJECT_KEY, docKey: "release" }],
      ["agent_session_offer_project_doc", { sessionId: SESSION_ID, project: PROJECT_KEY, docKey: "plan" }],
    ]);
    // docs.json is untrusted: paths outside the project are listed, never attached.
    expect(screen.queryByRole("button", { name: "Attach /elsewhere/spec.md" })).toBeNull();
    expect(screen.getByText("Only paths inside the project folder are attached.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Open rmcp docs" }));
    await waitFor(() => expect(openUrl).toHaveBeenCalledWith("https://docs.rs/rmcp"));
  });

  it("attaches nothing and says why when the backend refuses", async () => {
    await mockRail({
      get_project_docs: docs,
      agent_session_offer_project_doc: () => Promise.reject("Could not attach docs/plan.md. Part of the path is a link."),
    });
    const spies = renderInRail(<NotesPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Attach ./docs/plan.md" }));
    expect(await screen.findByText(/Part of the path is a link/)).toBeInTheDocument();
    expect(spies.attach).not.toHaveBeenCalled();
  });

  it("reads a note by its file name in the notes folder, never by its key", async () => {
    await mockRail({ get_project_docs: docs, read_doc_note: "Step one" });
    renderInRail(<NotesPanel />);
    fireEvent.click((await screen.findAllByRole("button", { name: "Read" }))[0]);
    expect(await screen.findByText("Step one")).toBeInTheDocument();
    expect(calls("read_doc_note")).toEqual([["read_doc_note", { name: PROJECT_KEY, noteName: "release.md" }]]);
  });
});

describe("MemoryPanel", () => {
  it("searches the memories and inserts a reference", async () => {
    await mockRail({
      get_project_memories: {
        "gotchas/drift": { value: "Drift polls even when dirty", timestamp: "2026-12-01T00:00:00Z", source: null },
        "setup/db": { value: "Run make db-up", timestamp: "2026-12-02T00:00:00Z", source: null },
      },
    });
    const spies = renderInRail(<MemoryPanel />);
    await screen.findByText("setup/db");
    fireEvent.change(screen.getByRole("searchbox", { name: "Search project memories" }), { target: { value: "dirty" } });
    expect(screen.queryByText("setup/db")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Insert gotchas/drift" }));
    expect(spies.insert).toHaveBeenCalledWith(
      'Read the project memory "gotchas/drift" with automatic_get_memory and take it into account.',
    );
  });
});

describe("ServersPanel", () => {
  const vite = { id: "s1", project: "App", name: "Vite", package_manager: "npm", script: "dev", subdirectory: "", running: true, port: 1420, urls: ["http://localhost:1420/"] };
  const web = { id: "s2", project: "App", name: "Web", package_manager: "pnpm", script: "dev", subdirectory: "", running: false, exit_code: 1 };

  it("starts, restarts and opens servers, and adds a failed server's log", async () => {
    await mockRail({
      list_dev_server_statuses: [vite, web],
      get_dev_server_log: [
        { stream: "stdout", text: "starting" },
        { stream: "stderr", text: "Error: DATABASE_URL is not set" },
      ],
    });
    const spies = renderInRail(<ServersPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Start Web" }));
    await waitFor(() => expect(calls("start_dev_server")).toEqual([["start_dev_server", { project: PROJECT_KEY, id: "s2" }]]));

    fireEvent.click(screen.getByRole("button", { name: "Restart Vite" }));
    await waitFor(() => expect(calls("restart_dev_server")).toEqual([["restart_dev_server", { project: PROJECT_KEY, id: "s1" }]]));

    fireEvent.click(screen.getByRole("button", { name: "Open Vite" }));
    await waitFor(() => expect(openUrl).toHaveBeenCalledWith("http://localhost:1420/"));

    expect(await screen.findByLabelText("Last log lines of Web")).toHaveTextContent("DATABASE_URL is not set");
    fireEvent.click(screen.getByRole("button", { name: "Add last 50 log lines" }));
    expect(spies.insert).toHaveBeenCalledWith(
      'The dev server "Web" logged this:\n\n```\nstarting\nError: DATABASE_URL is not set\n```',
    );
  });

  it("says when a server runs in a session's worktree", async () => {
    await mockRail({ list_dev_server_statuses: [{ ...vite, checkout: "/work/app/.automatic/worktrees/session-1" }] });
    renderInRail(<ServersPanel />);
    expect(await screen.findByText("localhost:1420 in worktree session-1")).toBeInTheDocument();
  });
});

describe("ServersPanel links", () => {
  it("opens the clicked server in the project", async () => {
    await mockRail({
      list_dev_server_statuses: [
        { id: "s1", project: "App", name: "Vite", package_manager: "npm", script: "dev", subdirectory: "", running: true },
      ],
    });
    const spies = renderInRail(<ServersPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Show Vite in the project's servers" }));
    expect(spies.openServer).toHaveBeenCalledWith("s1");
  });
});

describe("FeaturePanel", () => {
  const feature = (id: string, title: string, state: string, updated_at: string) => ({
    id, project: "App", title, description: "", state, priority: "medium", assignee: null, tags: [], linked_files: [],
    effort: null, created_at: "", updated_at, created_by: null, position: 0, archived: false,
  });
  const features = [
    feature("f-old", "Old work", "in_progress", "2026-12-01T00:00:00Z"),
    feature("f-new", "Drift fix", "in_progress", "2026-12-09T00:00:00Z"),
    feature("f-todo", "Typography", "todo", "2026-12-05T00:00:00Z"),
  ];

  it("shows the newest feature in progress and acts on it", async () => {
    await mockRail({ list_features: features });
    const spies = renderInRail(<FeaturePanel />);
    expect(await screen.findByText("Drift fix")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Tell the agent" }));
    expect(spies.insert).toHaveBeenCalledWith(
      'Work on the feature "Drift fix" (f-new). Read it first with the automatic_get_feature tool.',
    );

    fireEvent.change(screen.getByRole("textbox", { name: "Feature update" }), { target: { value: "Tests pass" } });
    fireEvent.click(screen.getByRole("button", { name: "Add update" }));
    await waitFor(() =>
      expect(calls("add_feature_update")).toEqual([
        ["add_feature_update", { project: PROJECT_KEY, featureId: "f-new", content: "Tests pass", author: "user" }],
      ]),
    );

    fireEvent.click(screen.getByRole("button", { name: "Feature state" }));
    fireEvent.click(screen.getByRole("option", { name: "Review" }));
    // Moving the auto-picked feature keeps it as the session's choice.
    expect(localStorage.getItem("automatic.agentSessions.rail.feature.session-1")).toBe("f-new");
    await waitFor(() =>
      expect(calls("move_feature")).toEqual([
        ["move_feature", { project: PROJECT_KEY, featureId: "f-new", newState: "review", newPosition: 0 }],
      ]),
    );
  });

  it("switches feature and remembers it for the session", async () => {
    await mockRail({ list_features: features });
    renderInRail(<FeaturePanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Switch to Typography" }));
    expect(screen.getByRole("list", { name: "Current feature" })).toHaveTextContent("Typography");
    expect(localStorage.getItem("automatic.agentSessions.rail.feature.session-1")).toBe("f-todo");
  });
});

describe("GitPanel", () => {
  const activity = {
    repo: { branch: "main", uncommitted_files: 2, upstream: "origin/main", ahead: 1, behind: 0, has_commits: true },
    commits: [{ hash: "abc", timestamp: "2026-12-09T00:00:00Z", author: "Chris", subject: "feat: thing", insertions: 1, deletions: 0, touches_agent_config: false }],
    truncated: false,
    history_days: 30,
    line_stats: true,
  };

  it("reads a worktree session's own git state by session id", async () => {
    await mockRail({
      get_project_git_activity: { ...activity, commits: [] },
      agent_session_worktree_git_activity: { ...activity, repo: { ...activity.repo, branch: "feature/x" } },
    });
    const spies = renderInRail(<GitPanel />, { branch: "feature/x", folder: "/work/app/.automatic/worktrees/x" });
    expect(await screen.findByText("feat: thing")).toBeInTheDocument();
    expect(screen.getByText(/2 uncommitted files · 1 ahead, 0 behind origin\/main/)).toBeInTheDocument();
    expect(calls("agent_session_worktree_git_activity")[0]).toEqual(["agent_session_worktree_git_activity", { sessionId: SESSION_ID }]);
    expect(calls("get_project_git_activity")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Ask the agent to review these changes" }));
    expect(spies.insert).toHaveBeenCalledWith("Review the uncommitted changes in this worktree for correctness before we commit.");
  });
});

describe("PullPanel", () => {
  beforeEach(() => {
    resetInboxStoreForTests();
    resetOpenPullForTests();
  });

  it("shows the branch's pull request, opens it, and asks the agent to fix its conflicts", async () => {
    storePulls(
      sessionPull({ mergeable: "CONFLICTING", reviewDecision: "APPROVED" }),
      sessionPull({ number: 8, title: "Another branch", headRef: "session/other" }),
      sessionPull({ number: 9, title: "From a fork", isCrossRepository: true }),
    );
    await mockRail({ list_app_plugins: PULLS_PLUGINS });
    const spies = renderInRail(<PullPanel />, WORKTREE);
    const list = await screen.findByRole("list", { name: "Pull requests" });
    expect(list).toHaveTextContent("#7 Fix the login drawer");
    expect(list).toHaveTextContent("acme/app · Approved · Merge conflicts");
    expect(list).not.toHaveTextContent("Another branch");
    expect(list).not.toHaveTextContent("From a fork");

    fireEvent.click(screen.getByRole("button", { name: "Ask the agent to fix the conflicts" }));
    expect(spies.insert).toHaveBeenCalledWith(expect.stringContaining("Pull request #7 in acme/app has merge conflicts"));

    fireEvent.click(within(list).getByRole("button", { name: "Open" }));
    expect(takePendingPull()).toEqual({ repo: "acme/app", number: 7 });
  });

  it("says when no pull request comes from the branch, and refreshes the list", async () => {
    storePulls(sessionPull({ headRef: "session/other" }));
    await mockRail({ list_app_plugins: PULLS_PLUGINS, github_inbox: { login: "ana", pulls: [sessionPull()], truncated: false, projects: [] } });
    renderInRail(<PullPanel />, WORKTREE);
    expect(await screen.findByText(/No open pull request comes from the branch/)).toHaveTextContent(WORKTREE.branch);
    expect(screen.queryByRole("button", { name: /fix the conflicts/ })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByRole("list", { name: "Pull requests" })).toHaveTextContent("#7 Fix the login drawer");
    expect(calls("github_inbox")).toHaveLength(1);
  });

  it("matches nothing while the Pull Requests plugin is off", async () => {
    storePulls(sessionPull());
    await mockRail();
    renderInRail(<PullPanel />, WORKTREE);
    expect(await screen.findByText(/No open pull request comes from the branch/)).toBeInTheDocument();
  });
});

describe("LoadoutPanel", () => {
  it("lists the MCP servers with their status and opens the skills", async () => {
    await mockRail({
      read_project: JSON.stringify(project({ mcp_servers: ["github"], disabled_mcp_servers: ["playwright"] })),
      list_mcp_server_local_status: { github: { state: "signed_in", message: null, checked_at: null } },
    });
    const spies = renderInRail(<LoadoutPanel />);
    const servers = await screen.findByRole("list", { name: "MCP servers" });
    expect(servers).toHaveTextContent("github");
    await waitFor(() => expect(servers).toHaveTextContent("Signed in"));
    expect(servers).toHaveTextContent("playwrightOff");
    expect(screen.getByText(/apply to the next session or on resume/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Run a skill" }));
    expect(spies.openSkills).toHaveBeenCalled();
  });
});

describe("failed reads", () => {
  it("says when the features cannot be read", async () => {
    await mockRail({ list_features: () => Promise.reject("features db locked") });
    renderInRail(<FeaturePanel />);
    expect(await screen.findByText("Could not read the features: features db locked")).toBeInTheDocument();
  });

  it("says when the notes or the memories cannot be read", async () => {
    await mockRail({
      get_project_docs: () => Promise.reject("docs.json is damaged"),
      get_project_memories: () => Promise.reject("store locked"),
    });
    renderInRail(
      <>
        <NotesPanel />
        <MemoryPanel />
      </>,
    );
    expect(await screen.findByText(/Could not read the notes: docs.json is damaged/)).toBeInTheDocument();
    expect(await screen.findByText(/Could not read the memories: store locked/)).toBeInTheDocument();
  });

  it("treats a docs reply that is not an index as a failed read", async () => {
    await mockRail({ get_project_docs: JSON.stringify({ bad: { summary: "no path" } }) });
    renderInRail(<NotesPanel />);
    expect(await screen.findByText(/Could not read the notes: The docs entry 'bad' has no path./)).toBeInTheDocument();
  });
});

describe("UsagePanel", () => {
  const usage = {
    plan: "Max",
    limits: [
      { label: "Weekly", percent: 13, resetsAt: null, windowMinutes: 10080, severity: "normal" as const, model: null },
      { label: "Weekly · Fable", percent: 40, resetsAt: null, windowMinutes: 10080, severity: "normal" as const, model: "Fable" },
    ],
    context: {
      usedTokens: 145_817,
      maxTokens: 1_000_000,
      autoCompactAt: 967_000,
      parts: [{ label: "Skills", tokens: 10_000, kind: "used" as const }],
    },
  };

  it("shows the plan, the limits for the selected model, and the context breakdown", async () => {
    await mockRail();
    renderInRail(<UsagePanel />, null, { usage, selectedModel: "opus" });
    expect(await screen.findByText("Max plan")).toBeInTheDocument();
    const body = screen.getByText("Max plan").parentElement!;
    expect(body).toHaveTextContent("Weekly13% used");
    expect(within(body).queryByText(/Fable/)).not.toBeInTheDocument();
    expect(body).toHaveTextContent("Skills10K · 1.0%");
    expect(body).toHaveTextContent("Compacts automatically at 967K tokens");
  });

  it("says when the agent has not reported usage", async () => {
    await mockRail();
    renderInRail(<UsagePanel />);
    expect(await screen.findByText("The agent has not reported usage yet.")).toBeInTheDocument();
  });

  it("shows no numbers and no Compact now for an ended session", async () => {
    await mockRail();
    renderInRail(<UsagePanel />, null, { usage, running: false });
    expect(await screen.findByText("Usage shows while the session runs.")).toBeInTheDocument();
    expect(screen.queryByText("Max plan")).toBeNull();
    expect(screen.queryByRole("button", { name: "Compact now" })).toBeNull();
  });

  it("compacts and closes when the session can take it", async () => {
    await mockRail();
    const onDone = vi.fn();
    const spies = renderInRail(<UsagePanel onDone={onDone} />, null, { usage });
    fireEvent.click(await screen.findByRole("button", { name: "Compact now" }));
    expect(spies.compact).toHaveBeenCalledOnce();
    expect(onDone).toHaveBeenCalledOnce();
  });

  it("disables Compact now while it cannot compact, as during a turn", async () => {
    await mockRail();
    renderInRail(<UsagePanel />, null, { usage, canCompact: false });
    expect(await screen.findByRole("button", { name: "Compact now" })).toBeDisabled();
  });
});
