/**
 * A session that works on several repositories, in the chat: a line per
 * repository, one merge for all, a push for each, and its changes grouped.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../../../test/tauriMock";
import { untrustedFolder } from "../../../../test/folderTrust";
import { refreshPlugins } from "../../../../plugins/usePlugin";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../../lib/agentSessions";
import { H1, H2, statusReply, trustReply } from "../../../workspace/projects/git/fixtures";
import SessionPanel from "../SessionPanel";
import SessionChangesSection from "../changes/SessionChangesSection";
import { forgetNextStep } from "../nextStepCache";
import { GitPanel } from "../rail/GitPanel";
import { DIRECTORY, PROJECT_KEY, railRoutes, renderInRail, SESSION_ID } from "../rail/railFixtures";
import { SessionGitProvider } from "./SessionGit";

const SET = "/work/app/.automatic/worktrees/.sets/session-x";
const REPOSITORIES = ["crm", "web"].map((name) => ({ name, folder: `${SET}/${name}`, branch: "session/x" }));
const IN_FOLDER = ["crm", "web"].map((name) => ({ name, folder: `${DIRECTORY}/${name}`, branch: null }));

const session: SessionSummary = {
  id: SESSION_ID,
  agent: "claude",
  project: PROJECT_KEY,
  folder: SET,
  worktreeBranch: null,
  repositories: REPOSITORIES,
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

const ended: SessionView = {
  ...EMPTY_SESSION,
  entries: [
    { kind: "user", text: "Add a field", attachments: [] },
    { kind: "assistant", text: "Done." },
  ],
};

const one = { state: "unmerged", folder: SET, inWorktree: true, branch: "session/x", mainBranch: "main", uncommittedFiles: 0, beforeSessionFiles: [], aheadOfMain: 1, sessionCommits: null, head: "50a2b9ea" };
const step = (over: Record<string, unknown> = {}) => ({ ...one, repositories: REPOSITORIES.map(({ name, folder }) => ({ ...one, name, folder })), ...over });
const merge = (name: string, over: Record<string, unknown> = {}) => ({ name, branch: "session/x", into: "main", head: name === "crm" ? H1 : H2, state: "ready", commits: 1, ...over });

const calls = (command: string): InvokeArgs[] => invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args as InvokeArgs);

async function backend(over: Record<string, InvokeRoute> = {}) {
  mockInvoke(
    railRoutes({
      list_app_plugins: [{ id: "git", enabled: true }],
      agent_session_models: [],
      agent_session_next_step: step(),
      agent_session_changes: { available: false },
      agent_features_enabled: false,
      git_status: (args: InvokeArgs) => (args?.repository ? statusReply({ branch: "session/x", upstream: null }) : Promise.reject("Name a repository.")),
      git_trust: trustReply({ trusted: true, folderTrusted: true }),
      git_remotes: [],
      git_session_merge_set_preview: [merge("crm"), merge("web")],
      ...over,
    }),
  );
  await refreshPlugins();
}

function renderPanel(over: Partial<SessionSummary> = {}, onSend = vi.fn((_text: string, _files: string[]) => Promise.resolve(true))) {
  const noop = () => {};
  render(
    <SessionPanel
      session={{ ...session, ...over }}
      agents={[]}
      projectName="App"
      projectDirectory={DIRECTORY}
      onOpenProject={noop}
      view={ended}
      loading={false}
      error={null}
      onDismissError={noop}
      onSend={onSend}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
      onAnswerSessionRequest={() => Promise.resolve()}
      onSetMode={noop}
      onSetChoice={noop}
      onSwitchAgent={noop}
      onResume={() => Promise.resolve()}
      onRestartTurn={noop}
      onArchive={noop}
      onRename={noop}
    />,
  );
  return onSend;
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  forgetNextStep(SESSION_ID);
  resetInvokeMock();
  localStorage.clear();
});

const bar = () => screen.findByRole("region", { name: "Next step" });

describe("the Next Step bar", () => {
  it("shows where each repository stands, and reads no state of the folder around them", async () => {
    await backend({ agent_session_next_step: step({ repositories: [{ ...one, name: "crm" }, { ...one, name: "web", state: "merged" }] }) });
    renderPanel();
    const lines = within(await within(await bar()).findByRole("list", { name: "Repositories" })).getAllByRole("listitem");
    expect(lines.map((l) => l.textContent)).toEqual(["crm1 commit not in main", "webMerged into main"]);
    for (const command of ["git_status", "git_trust", "agent_session_worktree_git_activity"]) expect(calls(command)).toEqual([]);
  });

  it("merges every repository at the commits it showed", async () => {
    await backend({ git_session_merge_set: [merge("crm", { state: "merged" }), merge("web", { state: "merged" })] });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    fireEvent.click(await screen.findByRole("button", { name: "Merge 2 repositories" }));
    expect(await screen.findByText("Merged crm, web.")).toBeInTheDocument();
    expect(calls("git_session_merge_set")).toEqual([
      {
        project: PROJECT_KEY,
        session: SESSION_ID,
        work: [
          { name: "crm", branch: "session/x", into: "main", head: H1 },
          { name: "web", branch: "session/x", into: "main", head: H2 },
        ],
      },
    ]);
  });

  it("merges nothing while one repository is blocked", async () => {
    await backend({ git_session_merge_set_preview: [merge("crm"), merge("web", { state: "blocked", reason: "main has uncommitted changes." })] });
    const onSend = renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    const panel = await screen.findByRole("region", { name: "Merge repositories" });
    expect(await within(panel).findByText("main has uncommitted changes.")).toBeInTheDocument();
    expect(within(panel).getByRole("button", { name: "Merge" })).toBeDisabled();
    fireEvent.click(within(panel).getByRole("button", { name: "Ask the agent instead" }));
    expect(onSend.mock.calls[0]![0]).toContain('`"web"`: `"main has uncommitted changes."`');
    expect(calls("git_session_merge_set")).toEqual([]);
  });

  it("says what merged when one fails part way, and tries only the rest again", async () => {
    let tried = false;
    await backend({
      git_session_merge_set_preview: () => (tried ? [merge("crm", { state: "nothingToMerge" }), merge("web")] : [merge("crm"), merge("web")]),
      git_session_merge_set: () => {
        tried = true;
        return [merge("crm", { state: "merged" }), merge("web", { state: "failed", reason: "the hook failed" })];
      },
    });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    fireEvent.click(await screen.findByRole("button", { name: "Merge 2 repositories" }));
    const last = await screen.findByRole("list", { name: "Last merge" });
    expect(within(last).getByText("Merged into main")).toBeInTheDocument();
    expect(within(last).getByText(/the hook failed/)).toBeInTheDocument();
    const again = await screen.findByRole("button", { name: "Merge" });
    await waitFor(() => expect(again).toBeEnabled());
    fireEvent.click(again);
    await waitFor(() => expect(calls("git_session_merge_set")).toHaveLength(2));
    expect(calls("git_session_merge_set")[1]).toMatchObject({ work: [{ name: "web" }] });
  });

  it("asks the agent to merge a session in the project folder, and offers no queue", async () => {
    const own = { ...one, folder: DIRECTORY, inWorktree: false, branch: "feature" };
    await backend({ agent_session_next_step: { ...own, repositories: [{ ...own, name: "crm" }] } });
    const onSend = renderPanel({ folder: DIRECTORY, repositories: IN_FOLDER });
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main" }));
    expect(onSend.mock.calls[0]![0]).toContain('"crm"');
    expect(screen.queryByRole("button", { name: "Add to merge queue" })).toBeNull();
    expect(calls("session_merge_queue_list")).toEqual([]);
  });
});

describe("the rail's Git panel", () => {
  const inRail = (repositories = REPOSITORIES as typeof REPOSITORIES | typeof IN_FOLDER, inSet = true) =>
    renderInRail(
      <SessionGitProvider
        enabled
        projectKey={PROJECT_KEY}
        sessionId={SESSION_ID}
        repositories={repositories.map((r) => ({ name: r.name, beforeSession: r.name === "crm" ? ["notes.txt"] : [], uncommitted: 1 }))}
        inSet={inSet}
        turnActive={false}
        onChanged={() => {}}
      >
        <GitPanel />
      </SessionGitProvider>,
      inSet ? { branch: "session/x", folder: SET } : null,
      { repositories },
    );

  it("pushes one repository at a time, named in the call", async () => {
    await backend({ git_push: { kind: "pushed", remote: "origin", target: "session/x", upToDate: false } });
    inRail();
    const push = await screen.findByRole("button", { name: "Push web" });
    await waitFor(() => expect(push).toBeEnabled());
    fireEvent.click(push);
    await waitFor(() => expect(calls("git_push")).toHaveLength(1));
    expect(calls("git_push")[0]).toMatchObject({ project: PROJECT_KEY, session: SESSION_ID, repository: "web", branch: "session/x" });
  });

  it("keeps Push off in a repository that is not trusted, whatever the others are", async () => {
    await backend({ git_trust: (args: InvokeArgs) => trustReply({ trusted: args?.repository === "crm", folderTrusted: true }) });
    inRail();
    await waitFor(() => expect(screen.getByRole("button", { name: "Push crm" })).toBeEnabled());
    expect(screen.getByRole("button", { name: "Push web" })).toBeDisabled();
  });

  it("commits each ticked repository of the session, and leaves out files from before it", async () => {
    await backend({ git_stage: null, git_commit: { hash: H1 } });
    inRail();
    fireEvent.click(await screen.findByRole("button", { name: "Commit manually…" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stage all in crm" }));
    await waitFor(() => expect(calls("git_stage")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID, repository: "crm", paths: ["src/lib.rs"] }]));
    fireEvent.change(screen.getByRole("textbox", { name: "Commit message" }), { target: { value: "Add a field" } });
    const commit = await screen.findByRole("button", { name: "Commit to 2 repositories" });
    await waitFor(() => expect(commit).toBeEnabled());
    fireEvent.click(commit);
    await waitFor(() => expect(calls("git_commit").map((c) => [c?.session, c?.repository])).toEqual([[SESSION_ID, "crm"], [SESSION_ID, "web"]]));
  });

  it("keeps Stage all off until it knows which files were there before", async () => {
    await backend();
    renderInRail(
      <SessionGitProvider enabled projectKey={PROJECT_KEY} sessionId={SESSION_ID} repositories={[{ name: "crm", beforeSession: null, uncommitted: 0 }]} inSet={false} turnActive={false} onChanged={() => {}}>
        <GitPanel />
      </SessionGitProvider>,
      null,
      { repositories: IN_FOLDER },
    );
    fireEvent.click(await screen.findByRole("button", { name: "Commit manually…" }));
    expect(await screen.findByRole("button", { name: "Stage all in crm" })).toBeDisabled();
  });

  it("offers no merge for a session in the project folder", async () => {
    await backend();
    inRail(IN_FOLDER, false);
    await screen.findByRole("button", { name: "Commit manually…" });
    expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
  });
});

describe("Changes", () => {
  const changes = (files: string[]) => ({
    available: true, folder: SET, inWorktree: true, baseKind: "forkPoint", base: "50a2b9ea", mainBranch: "main", head: "f3975ab3", truncated: false, insertions: files.length, deletions: 0,
    files: files.map((path) => ({ path, kind: "added", insertions: 1, deletions: 0, committed: false, beforeSession: false })),
  });
  const show = (repositories: typeof REPOSITORIES | typeof IN_FOLDER) =>
    render(<SessionChangesSection sessionId={SESSION_ID} projectKey={PROJECT_KEY} repositories={repositories} turnActive={false} />);
  const all = { projectIsRepository: false, repositories: ["crm", "sdk", "web"] };

  it("groups the files by repository, and reads a diff from the right one", async () => {
    await backend({
      agent_session_worktree_repositories: all,
      agent_session_changes: (args: InvokeArgs) => changes([`${String(args?.repository)}.ts`]),
      agent_session_file_diff: { path: "web.ts", kind: "added", body: { type: "empty" } },
    });
    show(REPOSITORIES);
    const web = await screen.findByRole("region", { name: "Changes in web" });
    fireEvent.click(await within(web).findByText("web.ts"));
    await waitFor(() => expect(calls("agent_session_file_diff")).toEqual([{ sessionId: SESSION_ID, path: "web.ts", repository: "web" }]));
    expect(within(web).queryByText("crm.ts")).toBeNull();
  });

  it("shows only the changed repositories of a session in the project folder, with nothing to add", async () => {
    await backend({ agent_session_changes: (args: InvokeArgs) => changes(args?.repository === "crm" ? ["a.ts"] : []) });
    show(IN_FOLDER);
    await screen.findByText("a.ts");
    await waitFor(() => expect(screen.queryByRole("region", { name: "Changes in web" })).toBeNull());
    expect(screen.queryByRole("button", { name: "Add to session" })).toBeNull();
  });

  const made = (trust: unknown[]) => ({ folder: SET, branch: "session/x", repositories: [{ name: "sdk", folder: `${SET}/sdk`, startBranch: "main" }], warnings: [], trust });
  const sdk = (fingerprint: string) => ({ repository: "sdk", trust: untrustedFolder(`${DIRECTORY}/sdk`, fingerprint) });
  const pickSdk = async () => {
    fireEvent.click(await screen.findByRole("button", { name: /^Repositories:/ }));
    fireEvent.click(screen.getByRole("checkbox", { name: "sdk" }));
    fireEvent.click(screen.getByRole("button", { name: "Add to session" }));
  };

  it("adds a repository only once the user trusts it", async () => {
    await backend({ agent_session_worktree_repositories: all, agent_session_review_added: [sdk("one")], agent_session_add_repositories: made([]) });
    show(REPOSITORIES);
    await pickSdk();
    expect(await screen.findByRole("region", { name: "sdk" })).toBeInTheDocument();
    expect(calls("agent_session_add_repositories")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Trust and add" }));
    await waitFor(() => expect(calls("agent_session_add_repositories")).toHaveLength(1));
    expect(calls("agent_session_add_repositories")[0]).toMatchObject({
      sessionId: SESSION_ID,
      repositories: ["sdk"],
      accepted: [{ repository: "sdk", shown: { fingerprint: "one" }, shownProject: null }],
    });
    await waitFor(() => expect(screen.queryByRole("region", { name: "sdk" })).toBeNull());
  });

  it("adds nothing when the user cancels the review", async () => {
    await backend({ agent_session_worktree_repositories: all, agent_session_review_added: [sdk("one")] });
    show(REPOSITORIES);
    await pickSdk();
    await screen.findByRole("region", { name: "sdk" });
    expect(screen.getByRole("button", { name: "Add to session" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(await screen.findByText("Nothing was added.")).toBeInTheDocument();
    expect(calls("agent_session_add_repositories")).toEqual([]);
  });

  it("reads a folder again when it changed during the review", async () => {
    let reads = 0;
    await backend({
      agent_session_worktree_repositories: all,
      agent_session_review_added: () => [sdk(reads++ === 0 ? "one" : "two")],
      agent_session_add_repositories: () => (reads === 1 ? Promise.reject("The settings changed.") : made([])),
    });
    show(REPOSITORIES);
    await pickSdk();
    fireEvent.click(await screen.findByRole("button", { name: "Trust and add" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The settings changed.");
    const again = screen.getByRole("button", { name: "Trust and add" });
    await waitFor(() => expect(again).toBeEnabled());
    fireEvent.click(again);
    await waitFor(() => expect(calls("agent_session_add_repositories")).toHaveLength(2));
    expect(calls("agent_session_add_repositories")[1]).toMatchObject({ accepted: [{ shown: { fingerprint: "two" } }] });
  });

  it("asks about a new worktree whose settings differ", async () => {
    await backend({ agent_session_worktree_repositories: all, agent_session_review_added: [], agent_session_add_repositories: made([sdk("worktree")]), agent_session_trust_set: null });
    show(REPOSITORIES);
    await pickSdk();
    fireEvent.click(await screen.findByRole("button", { name: "Trust" }));
    await waitFor(() => expect(calls("agent_session_trust_set")).toHaveLength(1));
    expect(calls("agent_session_trust_set")[0]).toMatchObject({ project: PROJECT_KEY, folder: SET, accepted: [{ repository: "sdk" }] });
  });

  it("says why a repository could not be added", async () => {
    await backend({ agent_session_worktree_repositories: all, agent_session_review_added: [], agent_session_add_repositories: () => Promise.reject("sdk: the branch session/x exists.") });
    show(REPOSITORIES);
    fireEvent.click(await screen.findByRole("button", { name: /^Repositories:/ }));
    fireEvent.click(screen.getByRole("checkbox", { name: "sdk" }));
    fireEvent.click(screen.getByRole("button", { name: "Add to session" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("sdk: the branch session/x exists.");
  });
});
