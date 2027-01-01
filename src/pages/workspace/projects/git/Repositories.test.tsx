import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../../test/tauriMock";
import { commitTargets, type RepositoryState } from "./changeset";
import { branchesReply, H1, H2, logReply, statusReply, trustReply } from "./fixtures";
import GitArea from "./GitArea";
import { parseGitStatus, parseGitTrust } from "./gitTypes";
import { linksForRepository, type GitLinks } from "./links";
import { shownRepositories } from "./repositoryChoice";

const TWO = { projectIsRepository: false, repositories: ["crm", "web"] };

/** The status of each repository, named by its branch so the two cannot be mixed up. */
function status(args: InvokeArgs): Record<string, unknown> {
  return statusReply({ branch: `${String(args?.repository)}-branch` });
}

function routes(over: Record<string, unknown> = {}) {
  mockInvoke({
    git_repositories: TWO,
    git_status: status,
    git_trust: trustReply({ trusted: true }),
    git_branches: branchesReply(),
    git_log: logReply(),
    git_remotes: [],
    git_tags: [],
    git_commit: (args: InvokeArgs) => ({ hash: args?.repository === "crm" ? H1 : H2 }),
    ...over,
  });
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args as InvokeArgs);
}

async function pickOnly(name: string) {
  fireEvent.click(await screen.findByRole("button", { name: /^Repositories:/ }));
  fireEvent.click(screen.getByRole("button", { name: `Only ${name}` }));
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  vi.spyOn(console, "warn").mockImplementation(() => undefined);
  routes();
});

describe("GitArea with several repositories", () => {
  it("shows the changes of every repository together at first", async () => {
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByText("crm-branch")).toBeInTheDocument();
    expect(await screen.findByText("web-branch")).toBeInTheDocument();
    expect(calls("git_status")).toEqual(
      expect.arrayContaining([
        { project: "key-a", repository: "crm" },
        { project: "key-a", repository: "web" },
      ]),
    );
  });

  it("names the chosen repository in every read, and never shows another one's data", async () => {
    render(<GitArea projectKey="key-a" />);
    await pickOnly("crm");
    expect(await screen.findByRole("tab", { name: "History" })).toBeInTheDocument();
    expect(screen.queryByText("web-branch")).toBeNull();

    // The next repository's read never answers: nothing of the last one stays.
    routes({ git_status: () => new Promise(() => undefined) });
    invokeMock.mockClear();
    await pickOnly("web");
    await waitFor(() => expect(screen.queryByText("crm-branch")).toBeNull());
    expect(calls("git_status").length).toBeGreaterThan(0);
    for (const [command, args] of invokeMock.mock.calls) {
      if (String(command).startsWith("git_") && command !== "git_repositories") expect(args).toMatchObject({ repository: "web" });
    }
  });

  it("sends an action to the chosen repository", async () => {
    render(<GitArea projectKey="key-a" />);
    await pickOnly("web");
    fireEvent.click(await screen.findByRole("button", { name: "Fetch" }));
    await waitFor(() => expect(calls("git_fetch")).toEqual([{ project: "key-a", repository: "web", remote: null }]));
  });

  it("remembers the choice for the project", async () => {
    const first = render(<GitArea projectKey="key-a" />);
    await pickOnly("web");
    first.unmount();
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByRole("button", { name: "Repositories: web" })).toBeInTheDocument();
  });

  it("commits each ticked repository with one message, and keeps the message when one fails", async () => {
    routes({ git_commit: (args: InvokeArgs) => (args?.repository === "crm" ? { hash: H1 } : Promise.reject(new Error("hook failed"))) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.change(await screen.findByRole("textbox", { name: "Commit message" }), { target: { value: "Add stage" } });
    fireEvent.click(await screen.findByRole("button", { name: "Commit to 2 repositories" }));
    const results = await screen.findByRole("list", { name: "Commit results" });
    await waitFor(() => expect(within(results).getAllByRole("listitem")).toHaveLength(2));
    expect(within(results).getByText("Committed 1111111")).toBeInTheDocument();
    expect(within(results).getByText("hook failed")).toBeInTheDocument();
    expect(calls("git_commit")).toEqual([
      { project: "key-a", repository: "crm", message: "Add stage", amend: false },
      { project: "key-a", repository: "web", message: "Add stage", amend: false },
    ]);
    expect(screen.getByRole("textbox", { name: "Commit message" })).toHaveValue("Add stage");
  });

  it("leaves out an unticked repository", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.change(await screen.findByRole("textbox", { name: "Commit message" }), { target: { value: "One side" } });
    await screen.findByRole("button", { name: "Commit to 2 repositories" });
    fireEvent.click(screen.getByRole("checkbox", { name: "Commit to crm" }));
    fireEvent.click(screen.getByRole("button", { name: "Commit to 1 repository" }));
    await waitFor(() => expect(calls("git_commit")).toEqual([{ project: "key-a", repository: "web", message: "One side", amend: false }]));
  });

  it("shows no picker for a project that is a repository, and names none", async () => {
    routes({ git_repositories: { projectIsRepository: true, repositories: [] } });
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByRole("tab", { name: "History" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Repositories:/ })).toBeNull();
    expect(calls("git_status")[0]).toEqual({ project: "key-a" });
  });
});

describe("the repository rules", () => {
  it("falls back to every repository when no chosen one is left", () => {
    expect(shownRepositories(["a", "b", "c"], ["c", "a"])).toEqual(["a", "c"]);
    expect(shownRepositories(["a", "b"], ["gone"])).toEqual(["a", "b"]);
    expect(shownRepositories(["a", "b"], [])).toEqual(["a", "b"]);
  });

  it("commits only repositories that are trusted, staged and free of conflicts", () => {
    const state = (over: Record<string, unknown>, trusted = true): RepositoryState => ({
      status: parseGitStatus(statusReply(over)),
      trust: parseGitTrust(trustReply({ trusted })),
    });
    const conflict = { path: "x", origPath: null, kind: "conflicted" };
    const states = new Map([
      ["ready", state({})],
      ["empty", state({ staged: [] })],
      ["untrusted", state({}, false)],
      ["conflicted", state({ conflicted: [conflict] })],
      ["left-out", state({})],
    ]);
    expect(commitTargets([...states.keys(), "unread"], states, new Set(["left-out"]))).toEqual(["ready"]);
  });

  it("links only the sessions of that repository and tells the agent which it is", () => {
    const session = (id: string, folder: string) => ({ id, folder, worktreeBranch: "session/x", updatedAt: "2026-12-01T00:00:00Z" });
    const askAgent = vi.fn().mockResolvedValue(null);
    const links: GitLinks = {
      sessions: [session("a", "/k/.automatic/worktrees/crm/x"), session("b", "/k/.automatic/worktrees/web/x"), session("c", "/k/.automatic/worktrees/crm-old/x")],
      askAgent,
    };
    const inSet = { ...session("set", "/k/.automatic/worktrees/.sets/x"), worktreeBranch: null, repositories: [{ name: "web", folder: "/k/.automatic/worktrees/.sets/x/web", branch: "session/s" }] };
    const inFolder = { ...session("folder", "/k"), worktreeBranch: null, repositories: [{ name: "web", folder: "/k/web", branch: null }] };
    const web = linksForRepository({ sessions: [inSet, inFolder] }, "web").sessions;
    expect(web?.map((s) => [s.id, s.folder, s.worktreeBranch])).toEqual([["set", "/k/.automatic/worktrees/.sets/x/web", "session/s"]]);
    expect(linksForRepository({ sessions: [inSet, inFolder] }, "crm").sessions).toEqual([]);
    const scoped = linksForRepository(links, "crm");
    expect(scoped.sessions?.map((s) => s.id)).toEqual(["a"]);
    void scoped.askAgent?.({ title: "t", prompt: "Review it.", edits: false });
    expect(askAgent.mock.calls[0]![0].prompt).toMatch(/folder "crm" of this project[\s\S]*Review it\.$/);
  });
});
