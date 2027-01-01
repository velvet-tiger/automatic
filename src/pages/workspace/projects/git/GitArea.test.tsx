import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../../test/tauriMock";
import GitArea from "./GitArea";
import { branchesReply, commitReply, detailReply, H1, logReply, statusReply, textDiff, trustReply } from "./fixtures";
import { useRefreshTick } from "./useRefreshTick";
import { resetTextWrapForTests } from "./textWrap";

function routes(over: Record<string, unknown> = {}) {
  mockInvoke({
    git_status: statusReply(),
    git_branches: branchesReply(),
    git_log: logReply(),
    git_commit_detail: (args: InvokeArgs) => detailReply(String(args?.hash)),
    git_file_diff: (args: InvokeArgs) => ({ ...textDiff, path: String(args?.path) }),
    git_remotes: [{ name: "origin", fetchUrl: "git@github.com:o/r.git", pushUrl: null, github: { owner: "o", name: "r" }, pushBlock: null }],
    git_stashes: [{ hash: H1, message: "WIP before rebase", branch: "main", timestamp: "2026-12-01T10:00:00Z", files: 3 }],
    git_tags: [{ name: "v1", annotated: true, target: H1, date: "2026-12-01T10:00:00Z", subject: "Release one" }],
    ...over,
  });
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args as InvokeArgs);
}

function lastCall(command: string): InvokeArgs {
  const all = calls(command);
  return all[all.length - 1];
}

describe("GitArea", () => {
  beforeEach(() => {
    resetInvokeMock();
    routes();
  });

  it("says when the folder is not a repository", async () => {
    routes({ git_status: null });
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByText("This project's folder is not in a git repository, or git is not installed.")).toBeInTheDocument();
  });

  it("shows the branch, upstream counts and last fetch, with network controls off until trusted", async () => {
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByText("2 to push")).toBeInTheDocument();
    expect(screen.getByText("3 to pull")).toBeInTheDocument();
    expect(screen.getByText("origin/main")).toBeInTheDocument();
    expect(screen.getByText("Never fetched")).toBeInTheDocument();
    expect(calls("git_status")[0]).toEqual({ project: "key-a" });
    // No trust reply here: Fetch, Pull and Push show, but stay off.
    for (const name of ["Fetch", "Pull", "Push 2"]) {
      const button = screen.getByRole("button", { name });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute("title", "Trust this folder to use git actions");
    }
  });

  it("says when this git cannot show which worktree has each branch", async () => {
    const note = "Git 2.36 or later is needed to show which worktree has each branch checked out. Update git to see it.";
    routes({ git_branches: { ...branchesReply(), worktreesUnavailable: note } });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    expect(await screen.findByRole("note")).toHaveTextContent(note);
  });

  it("shows no worktree note when git lists them", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    await screen.findByRole("list", { name: "Local branches" });
    expect(screen.queryByText(/Git 2.36 or later/)).toBeNull();
  });

  it("names an operation in progress", async () => {
    routes({ git_status: statusReply({ operation: "rebase" }), git_operation: () => Promise.reject(new Error("no access")) });
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByText("A rebase is in progress. Automatic could not read it: no access")).toBeInTheDocument();
  });

  it("lists changes and shows the diff of the chosen file", async () => {
    render(<GitArea projectKey="key-a" />);
    // The buttons that choose a file; the action buttons carry their own names.
    const fileButtons = (list: HTMLElement) => within(list).getAllByRole("button").filter((b) => !b.hasAttribute("aria-label"));
    const staged = await screen.findByRole("list", { name: "Staged" });
    expect(fileButtons(staged).map((b) => b.textContent)).toEqual(["Asrc/new.rs"]);
    const notStaged = screen.getByRole("list", { name: "Not staged" });
    expect(fileButtons(notStaged).map((b) => b.textContent)).toEqual(["Msrc/lib.rs", "?notes.txt"]);
    // The first file is chosen at first.
    await waitFor(() => expect(calls("git_file_diff")[0]).toEqual({ project: "key-a", path: "src/new.rs", source: "staged", hash: null }));
    fireEvent.click(fileButtons(notStaged)[1]!);
    await waitFor(() => expect(lastCall("git_file_diff")).toMatchObject({ path: "notes.txt", source: "untracked" }));
    expect(await screen.findByRole("region", { name: "Diff of notes.txt" })).toHaveTextContent("new line");
  });

  it("opens on Changes when there are changes", async () => {
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByRole("tab", { name: /Changes/ })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: "History" })).toHaveAttribute("aria-selected", "false");
  });

  it("opens on History when there are no changes, and says so under Changes", async () => {
    routes({ git_status: statusReply({ staged: [], unstaged: [], untracked: [] }) });
    render(<GitArea projectKey="key-a" />);
    const tabs = await screen.findAllByRole("tab");
    expect(tabs.map((t) => t.textContent)).toEqual(["History", "Changes", "Branches", "Remotes", "Stashes", "Tags", "Tools"]);
    expect(tabs[0]).toHaveAttribute("aria-selected", "true");
    fireEvent.click(tabs[1]!);
    expect(await screen.findByText("No changes. The working tree matches the last commit.")).toBeInTheDocument();
  });

  it("shows branches with their tracking state and session worktrees", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    const local = await screen.findByRole("list", { name: "Local branches" });
    expect(local).toHaveTextContent("origin/main · 2 to push · 3 to pull");
    expect(local).toHaveTextContent("session worktree");
    expect(local).toHaveTextContent("No upstream");
    expect(screen.getByRole("list", { name: "Remote branches on origin" })).toHaveTextContent("origin/main");
  });

  it("groups branches by prefix, closed at first, and remembers the groups opened", async () => {
    localStorage.clear();
    const reply = branchesReply();
    const [main, session] = reply.local as Record<string, unknown>[];
    const agent = (name: string) => ({ ...session, name, fullRef: `refs/heads/${name}`, worktree: null, sessionWorktree: false });
    const origin = (name: string) => ({ name: `origin/${name}`, fullRef: `refs/remotes/origin/${name}`, remote: "origin", head: H1, date: "2026-11-30T10:00:00Z" });
    routes({
      git_branches: {
        ...reply,
        local: [main, agent("claude/one"), agent("claude/two"), session],
        remote: [origin("main"), origin("claude/one"), origin("claude/two")],
      },
    });
    const { unmount } = render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    const local = await screen.findByRole("list", { name: "Local branches" });
    expect(local).toHaveTextContent("session/1");
    const header = within(local).getByRole("button", { name: /^claude\// });
    expect(header).toHaveAttribute("aria-expanded", "false");
    expect(header).toHaveTextContent("2 branches");
    expect(within(local).queryByText("one")).toBeNull();

    fireEvent.click(header);
    expect(header).toHaveAttribute("aria-expanded", "true");
    const group = within(local).getByRole("list", { name: "claude/ branches" });
    expect(within(group).getByText("one").closest("li")).toHaveAttribute("title", "claude/one");
    expect(within(group).getByRole("button", { name: "Switch to claude/two" })).toBeInTheDocument();

    // Remote branches group within their remote, on their own open state.
    const remote = screen.getByRole("list", { name: "Remote branches on origin" });
    expect(remote).toHaveTextContent("origin/main");
    const remoteHeader = within(remote).getByRole("button", { name: /^claude\// });
    expect(remoteHeader).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(remoteHeader);
    expect(within(remote).getByRole("button", { name: "Check out origin/claude/one" })).toBeInTheDocument();

    // The open groups come back on the next visit.
    unmount();
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    const again = await screen.findByRole("list", { name: "Local branches" });
    expect(within(again).getByRole("button", { name: /^claude\// })).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(within(again).getByRole("button", { name: /^claude\// }));
    expect(within(again).queryByRole("list", { name: "claude/ branches" })).toBeNull();
    localStorage.clear();
  });

  it("puts the History panel's branches in folders, kept apart from the Branches list", async () => {
    localStorage.clear();
    const reply = branchesReply();
    const [main, session] = reply.local as Record<string, unknown>[];
    const agent = (name: string) => ({ ...session, name, fullRef: `refs/heads/${name}`, worktree: null, sessionWorktree: false });
    routes({ git_branches: { ...reply, local: [main, agent("claude/one"), agent("claude/two"), session] } });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("list", { name: "Commits" });

    const tree = screen.getByRole("tree", { name: "Branches and tags shown" });
    const folder = within(tree).getByRole("treeitem", { name: "claude/, 2 branches" });
    expect(folder).toHaveAttribute("aria-expanded", "false");
    expect(within(tree).queryByRole("treeitem", { name: "one" })).toBeNull();
    expect(within(tree).getByRole("treeitem", { name: /^main/ })).toHaveTextContent("current");

    // Only the shown row is a Tab stop until another takes focus.
    const all = within(tree).getByRole("treeitem", { name: "All branches" });
    expect(all).toHaveAttribute("tabindex", "0");
    expect(folder).toHaveAttribute("tabindex", "-1");
    fireEvent.keyDown(all, { key: "ArrowDown" });
    expect(within(tree).getByRole("treeitem", { name: "Current branch" })).toHaveFocus();
    expect(all).toHaveAttribute("tabindex", "-1");

    // Arrow Right opens a folder; a branch inside it is a choice.
    fireEvent.keyDown(folder, { key: "ArrowRight" });
    expect(folder).toHaveAttribute("aria-expanded", "true");
    const two = within(tree).getByRole("treeitem", { name: "two" });
    fireEvent.click(two);
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ scope: "branch", branch: "refs/heads/claude/two" }));
    expect(two).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("claude/two and main")).toBeInTheDocument();

    // Arrow Left on a branch moves to its folder, then closes it.
    fireEvent.keyDown(two, { key: "ArrowLeft" });
    expect(folder).toHaveFocus();

    // The Branches list keeps its own folders closed; the panel's stay open.
    fireEvent.click(screen.getByRole("tab", { name: "Branches" }));
    const local = await screen.findByRole("list", { name: "Local branches" });
    expect(within(local).getByRole("button", { name: /^claude\// })).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(screen.getByRole("tab", { name: "History" }));
    const again = await screen.findByRole("treeitem", { name: "claude/, 2 branches" });
    expect(again).toHaveAttribute("aria-expanded", "true");
    fireEvent.keyDown(again, { key: "ArrowLeft" });
    expect(again).toHaveAttribute("aria-expanded", "false");
    localStorage.clear();
  });

  it("shows a tag's history, and goes back to all branches when the tag is gone", async () => {
    localStorage.clear();
    let tags = [{ name: "v1", annotated: true, target: H1, date: "2026-12-01T10:00:00Z", subject: "Release one" }];
    routes({ git_tags: () => tags });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const folder = await screen.findByRole("treeitem", { name: "All tags, 1 tag" });
    expect(screen.queryByRole("treeitem", { name: "v1" })).toBeNull();
    fireEvent.click(folder);
    const row = screen.getByRole("treeitem", { name: "v1" });
    fireEvent.click(row);
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ scope: "tag", branch: "refs/tags/v1" }));
    expect(row).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Tag v1")).toBeInTheDocument();

    tags = [];
    fireEvent.focus(window);
    await waitFor(() => expect(screen.getByRole("treeitem", { name: "All branches" })).toHaveAttribute("aria-selected", "true"));
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ scope: "all", branch: null }));
    localStorage.clear();
  });

  it("hides the History panel, remembers that, and resizes it", async () => {
    localStorage.clear();
    const { unmount } = render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("tree", { name: "Branches and tags shown" });
    const divider = screen.getByRole("separator", { name: "Resize branches" });
    fireEvent.keyDown(divider, { key: "ArrowRight" });
    fireEvent.keyDown(divider, { key: "ArrowRight" });
    fireEvent.keyDown(divider, { key: "ArrowLeft" });
    expect(divider).toHaveAttribute("aria-valuenow", "246");

    fireEvent.click(screen.getByRole("button", { name: "Branch list" }));
    expect(screen.queryByRole("tree", { name: "Branches and tags shown" })).toBeNull();
    unmount();
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("list", { name: "Commits" });
    expect(screen.queryByRole("tree", { name: "Branches and tags shown" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Branch list" }));
    expect(screen.getByRole("tree", { name: "Branches and tags shown" })).toBeInTheDocument();
    expect(screen.getByRole("separator", { name: "Resize branches" })).toHaveAttribute("aria-valuenow", "246");
    localStorage.clear();
  });

  it("resizes the commit details from the width on screen when the area is too narrow for the saved one", async () => {
    localStorage.clear();
    const area = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(750);
    try {
      render(<GitArea projectKey="key-a" />);
      fireEvent.click(await screen.findByRole("tab", { name: "History" }));
      const list = await screen.findByRole("list", { name: "Commits" });
      fireEvent.click(within(list).getByRole("button", { name: /Merge branch 'x'/ }));
      const divider = screen.getByRole("separator", { name: "Resize commit details" });
      expect(divider).toHaveAttribute("aria-valuenow", "450");
      // Showing it narrower does not change the saved width.
      expect(localStorage.getItem("automatic.git.historyDetailWidth")).toBe("520");
      fireEvent.keyDown(divider, { key: "ArrowRight" });
      expect(divider).toHaveAttribute("aria-valuenow", "434");
      fireEvent.keyDown(divider, { key: "ArrowLeft" });
      expect(divider).toHaveAttribute("aria-valuenow", "450");
    } finally {
      area.mockRestore();
      localStorage.clear();
    }
  });

  it("shows the commit details only while a commit is chosen", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const list = await screen.findByRole("list", { name: "Commits" });
    expect(screen.queryByRole("separator", { name: "Resize commit details" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Close commit details" })).toBeNull();

    const row = within(list).getByRole("button", { name: /Merge branch 'x'/ });
    fireEvent.click(row);
    expect(screen.getByRole("separator", { name: "Resize commit details" })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Copy hash" })).toBeInTheDocument();

    const close = screen.getByRole("button", { name: "Close commit details" });
    close.focus();
    fireEvent.click(close);
    expect(screen.queryByRole("separator", { name: "Resize commit details" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Copy hash" })).toBeNull();
    expect(row).not.toHaveAttribute("aria-current");
    expect(row).toHaveFocus();
  });

  it("marks a closed folder that holds the current branch, and makes the shown branch's folder the Tab stop", async () => {
    localStorage.clear();
    const reply = branchesReply();
    const [main, session] = reply.local as Record<string, unknown>[];
    const agent = (name: string, current: boolean) => ({ ...session, name, fullRef: `refs/heads/${name}`, worktree: null, sessionWorktree: false, current });
    routes({
      git_branches: { ...reply, local: [{ ...main, current: false }, agent("claude/one", true), agent("claude/two", false)], current: "claude/one", worktreesUnavailable: "git is too old" },
    });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const folder = await screen.findByRole("treeitem", { name: "claude/, 2 branches, holds the current branch" });
    expect(folder).toHaveTextContent("current");
    expect(screen.getByRole("note")).toHaveTextContent("git is too old");
    fireEvent.click(folder);
    fireEvent.click(screen.getByRole("treeitem", { name: "two" }));
    fireEvent.click(screen.getByRole("treeitem", { name: "claude/, 2 branches" }));
    fireEvent.click(screen.getByRole("button", { name: "Branch list" }));
    fireEvent.click(screen.getByRole("button", { name: "Branch list" }));
    expect(screen.getByRole("treeitem", { name: /^claude\// })).toHaveAttribute("tabindex", "0");
    localStorage.clear();
  });

  it("says when the History panel's branches cannot be read", async () => {
    routes({ git_branches: () => Promise.reject(new Error("boom")) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    expect(await screen.findByText("Could not read the branches: boom")).toBeInTheDocument();
    expect(await screen.findByRole("list", { name: "Commits" })).toBeInTheDocument();
  });

  it("shows remotes, stashes and tags", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Remotes" }));
    expect(await screen.findByRole("list", { name: "Remotes" })).toHaveTextContent("GitHub");
    fireEvent.click(screen.getByRole("tab", { name: "Stashes" }));
    expect(await screen.findByRole("list", { name: "Stashes" })).toHaveTextContent("WIP before rebase");
    expect(screen.getByRole("list", { name: "Stashes" })).toHaveTextContent("on main");
    fireEvent.click(screen.getByRole("tab", { name: "Tags" }));
    expect(await screen.findByRole("list", { name: "Tags" })).toHaveTextContent("annotated");
  });

  it("shows the history as a tree, filters it, finds in it and shows a commit", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const list = await screen.findByRole("list", { name: "Commits" });
    expect(list.querySelectorAll("li")).toHaveLength(4);
    expect(list.querySelectorAll("svg")).toHaveLength(4);
    expect(list).toHaveTextContent("HEAD → main");
    expect(list).toHaveTextContent("session");
    expect(calls("git_log")).toHaveLength(1);
    expect(calls("git_log")[0]).toEqual({ project: "key-a", scope: "all", branch: null, find: null, skip: 0, limit: 200 });

    // List mode draws no tree.
    fireEvent.click(screen.getByRole("button", { name: "List" }));
    expect(screen.getByRole("list", { name: "Commits" }).querySelectorAll("svg")).toHaveLength(0);

    // Choosing a branch shows its history and switches nothing.
    fireEvent.click(screen.getByRole("treeitem", { name: "session/1" }));
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ scope: "branch", branch: "refs/heads/session/1" }));
    expect(screen.getByText("session/1 and main")).toBeInTheDocument();
    expect(calls("git_switch_branch")).toHaveLength(0);

    vi.useFakeTimers();
    try {
      fireEvent.change(screen.getByRole("searchbox", { name: "Find a commit, author or file" }), { target: { value: "fix" } });
      await act(async () => {
        vi.advanceTimersByTime(400);
      });
    } finally {
      vi.useRealTimers();
    }
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ find: "fix" }));

    fireEvent.click(within(screen.getByRole("list", { name: "Commits" })).getByRole("button", { name: /Merge branch 'x'/ }));
    expect(await screen.findByText("Brings in x.")).toBeInTheDocument();
    expect(screen.getByText(/Parents/)).toHaveTextContent("Parents 3333333 and 4444444");
    fireEvent.click(screen.getByRole("button", { name: /src\/x\.rs/ }));
    await waitFor(() => expect(lastCall("git_file_diff")).toMatchObject({ source: "commit", path: "src/x.rs" }));
  });

  it("shows a history read error", async () => {
    routes({ git_log: () => Promise.reject(new Error("boom")) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    expect(await screen.findByText("Could not read the history: boom")).toBeInTheDocument();
  });
});

describe("GitArea links and refresh", () => {
  beforeEach(() => {
    resetInvokeMock();
    routes();
  });

  it("opens the session that works on a session worktree's branch", async () => {
    const openSession = vi.fn();
    const sessions = [
      { id: "old", folder: "/repo/.automatic/worktrees/session-1", worktreeBranch: null, updatedAt: "2026-11-01T00:00:00Z" },
      { id: "s1", folder: "/elsewhere", worktreeBranch: "session/1", updatedAt: "2026-12-01T00:00:00Z" },
    ];
    render(<GitArea projectKey="key-a" links={{ sessions, openSession }} />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    const local = await screen.findByRole("list", { name: "Local branches" });
    const buttons = within(local).getAllByRole("button", { name: "Open session" });
    expect(buttons).toHaveLength(1);
    fireEvent.click(buttons[0]!);
    expect(openSession).toHaveBeenCalledWith("s1");
  });

  it("shows no session link while agents are off", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    await screen.findByRole("list", { name: "Local branches" });
    expect(screen.queryByRole("button", { name: "Open session" })).toBeNull();
  });

  it("links a GitHub remote to the Pull Requests area while that plugin is on", async () => {
    const openPulls = vi.fn();
    const { unmount } = render(<GitArea projectKey="key-a" links={{ openPulls }} />);
    fireEvent.click(await screen.findByRole("tab", { name: "Remotes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Pull requests" }));
    expect(openPulls).toHaveBeenCalledTimes(1);
    unmount();
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Remotes" }));
    await screen.findByRole("list", { name: "Remotes" });
    expect(screen.queryByRole("button", { name: "Pull requests" })).toBeNull();
  });

  it("draws only the rows on screen and loads the next page near the end", async () => {
    const hash = (i: number) => i.toString(16).padStart(40, "0");
    const page = (from: number, count: number, hasMore: boolean) => ({
      commits: Array.from({ length: count }, (_, k) => commitReply(hash(from + k + 1), [hash(from + k + 2)], `commit ${from + k}`)),
      hasMore,
      capped: false,
    });
    routes({ git_log: (args: InvokeArgs) => (args?.skip === 0 ? page(0, 60, true) : page(60, 10, false)) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const list = await screen.findByRole("list", { name: "Commits" });
    expect(list.querySelectorAll("li").length).toBeLessThan(60);
    expect(list.style.height).toBe(`${60 * 28}px`);
    fireEvent.scroll(list.parentElement!, { target: { scrollTop: 50 * 28 } });
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ skip: 60, limit: 200 }));
    await waitFor(() => expect(screen.getByRole("list", { name: "Commits" }).style.height).toBe(`${70 * 28}px`));
    // The appended rows draw once scrolled to.
    fireEvent.scroll(list.parentElement!, { target: { scrollTop: 69 * 28 } });
    expect(await screen.findByText("commit 69")).toBeInTheDocument();
    expect(screen.queryByText("commit 0")).toBeNull();
    expect(screen.getByRole("list", { name: "Commits" }).querySelectorAll("li").length).toBeLessThan(70);
  });

  it("chooses a commit when its ref label is clicked", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    fireEvent.click(await screen.findByRole("button", { name: "v1" }));
    await waitFor(() => expect(lastCall("git_commit_detail")).toMatchObject({ hash: "3".repeat(40) }));
  });

  it("reads the status again on focus, and the history again when a ref moves", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("list", { name: "Commits" });
    expect(calls("git_status")).toHaveLength(1);
    expect(calls("git_log")).toHaveLength(1);

    // Focus with nothing moved: the status is read again, the history is not.
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => expect(calls("git_status")).toHaveLength(2));
    await waitFor(() => expect(calls("git_branches").length).toBeGreaterThanOrEqual(2));
    expect(calls("git_log")).toHaveLength(1);

    const moved = branchesReply();
    (moved.local as { head: string }[])[0]!.head = "9".repeat(40);
    routes({ git_branches: moved });
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    await waitFor(() => expect(calls("git_log")).toHaveLength(2));
    expect(lastCall("git_log")).toMatchObject({ skip: 0, limit: 200 });
  });
});

describe("Wrap text", () => {
  const hash = (i: number) => (i + 1).toString(16).padStart(40, "0");
  const VIEWPORT = 280;

  beforeEach(() => {
    localStorage.clear();
    resetTextWrapForTests();
    resetInvokeMock();
    routes({
      git_log: { commits: Array.from({ length: 200 }, (_, i) => commitReply(hash(i), [hash(i + 1)], `commit ${i}`)), hasMore: false, capped: false },
      git_commit_detail: (args: InvokeArgs) => ({ ...detailReply(String(args?.hash)), parents: [hash(120)] }),
    });
    // Layout for a page without one: a box 280 pixels high, where every third commit takes three lines.
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(VIEWPORT);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      const n = /^commit (\d+)/.exec(this.textContent ?? "");
      return this.dataset.cell === "text" && n !== null && Number(n[1]) % 3 === 0 ? 64 : 28;
    });
  });
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    resetTextWrapForTests();
  });

  const toggle = () => screen.getByRole("button", { name: "Wrap text" });
  const list = () => screen.getByRole("list", { name: "Commits" });
  const row = (i: number) => within(list()).getByText(`commit ${i}`).closest("li")!;
  const edges = (li: HTMLElement) => ({ top: parseFloat(li.style.top), bottom: parseFloat(li.style.top) + parseFloat(li.style.height) });
  const openHistory = async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    return (await screen.findByRole("list", { name: "Commits" })).parentElement!;
  };

  it("is a button beside the tabs, not one of them, and keeps its choice", async () => {
    const { unmount } = render(<GitArea projectKey="key-a" />);
    const tabs = await screen.findByRole("tablist", { name: "Git" });
    expect(toggle()).toHaveAttribute("aria-pressed", "false");
    expect(tabs).not.toContainElement(toggle());
    fireEvent.click(toggle());
    expect(toggle()).toHaveAttribute("aria-pressed", "true");
    unmount();
    render(<GitArea projectKey="another-project" />);
    await screen.findByRole("tablist", { name: "Git" });
    expect(toggle()).toHaveAttribute("aria-pressed", "true");
  });

  it("keeps rows one line high while off, and grows them to fit with no gaps while on", async () => {
    const box = await openHistory();
    expect(row(0).style.height).toBe("28px");
    expect(box).toHaveClass("overflow-x-auto");
    expect(within(list()).getByText("commit 0")).toHaveClass("whitespace-nowrap");

    fireEvent.click(toggle());
    expect(box).toHaveClass("overflow-x-hidden");
    expect(within(list()).getByText("commit 0")).toHaveClass("wrap-anywhere");
    expect(row(0).style.height).toBe("64px");
    expect(row(0).querySelector("svg")).toHaveAttribute("height", "64");
    expect(edges(row(1))).toEqual({ top: 64, bottom: 92 });
    expect(edges(row(3)).top).toBe(120);
    const drawn = [...list().querySelectorAll("li")];
    drawn.slice(1).forEach((li, i) => expect(edges(li).top).toBe(edges(drawn[i]!).bottom));
  });

  it("is as wide as the widest row drawn, once rows have a size", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const width = this.dataset.cell === "meta" ? 100 : /^commit 5/.test(this.textContent ?? "") ? 900 : 200;
      return new DOMRect(0, 0, width, 28);
    });
    await openHistory();
    // One lane is 20 pixels wide.
    expect(list().style.minWidth).toBe("1020px");
    fireEvent.click(toggle());
    expect(parseFloat(list().style.minWidth)).toBe(0);
  });

  it("jumps to a far commit while rows near it are not measured yet", async () => {
    const box = await openHistory();
    fireEvent.click(toggle());
    fireEvent.click(row(0));
    fireEvent.click(await screen.findByRole("button", { name: "0000000" }));
    expect(row(120)).toBeInTheDocument();
    expect(row(120).style.height).toBe("64px");
    expect(edges(row(120)).top - box.scrollTop).toBe(VIEWPORT / 2);
    // The scroll event the jump causes does not move it.
    fireEvent.scroll(box);
    expect(edges(row(120)).top - box.scrollTop).toBe(VIEWPORT / 2);
  });

  it("keeps the first visible commit in view when it is switched either way", async () => {
    const box = await openHistory();
    fireEvent.scroll(box, { target: { scrollTop: 90 * 28 + 10 } });
    const inView = () => edges(row(90)).top <= box.scrollTop && edges(row(90)).bottom > box.scrollTop;
    expect(inView()).toBe(true);
    fireEvent.click(toggle());
    expect(row(90).style.height).toBe("64px");
    expect(inView()).toBe(true);
    // Scroll on by hand to the last line of a tall row, then switch back.
    fireEvent.scroll(box, { target: { scrollTop: edges(row(93)).bottom - 4 } });
    fireEvent.click(toggle());
    expect(row(93).style.height).toBe("28px");
    expect(edges(row(93)).bottom - box.scrollTop).toBeGreaterThanOrEqual(14);
    expect(edges(row(93)).top).toBeLessThanOrEqual(box.scrollTop);
  });

  it("wraps the Changes diff", async () => {
    render(<GitArea projectKey="key-a" />);
    const line = await screen.findByText("new line");
    expect(line).toHaveClass("whitespace-pre");
    fireEvent.click(toggle());
    expect(line).toHaveClass("whitespace-pre-wrap", "wrap-anywhere");
  });

  it("wraps a commit's file diff in History", async () => {
    await openHistory();
    fireEvent.click(row(0));
    fireEvent.click(await screen.findByRole("button", { name: /src\/x\.rs/ }));
    const line = await screen.findByText("new line");
    expect(line).toHaveClass("whitespace-pre");
    fireEvent.click(toggle());
    expect(line).toHaveClass("whitespace-pre-wrap", "wrap-anywhere");
  });

  /** Makes `box` stop at the ends of its content when it is scrolled, as a browser does. */
  const clampScroll = (box: HTMLElement) => {
    let top = 0;
    Object.defineProperty(box, "scrollTop", {
      configurable: true,
      get: () => top,
      set: (value: number) => {
        top = Math.max(0, Math.min(value, parseFloat(list().style.height) - VIEWPORT));
      },
    });
  };
  const page = (from: number, count: number, hasMore = false) => ({
    commits: Array.from({ length: count }, (_, k) => commitReply(hash(from + k), [hash(from + k + 1)], `commit ${from + k}`)),
    hasMore,
    capped: false,
  });
  /** Reads the history again, as a branch moving does. */
  const moveBranch = (log: unknown) => {
    const moved = branchesReply();
    (moved.local as { head: string }[])[0]!.head = "9".repeat(40);
    routes({ git_branches: moved, git_log: log });
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
  };

  it("settles when a scrollbar that comes and goes would change the layout", async () => {
    routes({ git_log: page(0, 6) });
    // Beside the message, the time and hash make rows tall enough for a scrollbar. The scrollbar takes the
    // width they need there, and under the message the rows are short again.
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) {
      const content = this.querySelector<HTMLElement>("ul[aria-label=Commits]");
      const scrollbar = this.classList.contains("overflow-y-scroll") || parseFloat(content?.style.height ?? "0") > VIEWPORT;
      return scrollbar ? 441 : 451;
    });
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return new DOMRect(0, 0, this.dataset.cell === "details" ? 325 : 0, 0);
    });
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.querySelector("[data-cell=meta]") === null ? 64 : 28;
    });
    await openHistory();
    fireEvent.click(toggle());
    expect(row(5)).toBeInTheDocument();
    expect(list().style.height).toBe(`${6 * 28}px`);
  });

  it.each(["while the user scrolls", "before the first scroll event arrives"])("keeps the user's scrolling when rows grow %s", async (when) => {
    const scrolling = when === "while the user scrolls";
    const box = await openHistory();
    fireEvent.click(toggle());
    fireEvent.scroll(box, { target: { scrollTop: 90 * 28 } });
    const idle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 200)));
    if (!scrolling) await idle();
    // The box moves up, and a row above the view grows before a scroll event says so.
    box.scrollTop -= 100;
    const live = box.scrollTop;
    const items = [...list().querySelectorAll("li")];
    const top = items.findIndex((li) => edges(li).bottom > live);
    const held = items[top]!.dataset.hash;
    const grown = items[top - 1]!.querySelector("[data-cell=text]")!.textContent;
    const shown = () => edges(list().querySelector<HTMLElement>(`li[data-hash="${held}"]`)!).top - box.scrollTop;
    const before = shown();
    const height = list().style.height;
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      const text = this.textContent ?? "";
      return text === grown ? 200 : Number(text.replace("commit ", "")) % 3 === 0 ? 64 : 28;
    });
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(list().style.height).not.toBe(height);
    expect(shown()).toBe(before);
    // Writing the scroll position mid-scroll would drop part of the scroll in WebKit, so the rows move until it stops.
    if (scrolling) expect(box.scrollTop).toBe(live);
    await idle();
    expect(box.scrollTop).toBeGreaterThan(live);
    expect(shown()).toBe(before);
  });

  it.each(["top", "end"])("reaches the %s of the list over rows that grow, and stays there", async (end) => {
    const box = await openHistory();
    clampScroll(box);
    fireEvent.click(toggle());
    fireEvent.click(row(0));
    // A jump leaves the rows on both sides of its commit unmeasured.
    fireEvent.click(await screen.findByRole("button", { name: "0000000" }));
    const last = () => parseFloat(list().style.height) - VIEWPORT;
    if (end === "top") {
      while (box.scrollTop > 0) fireEvent.scroll(box, { target: { scrollTop: box.scrollTop - 400 } });
    } else {
      // The end moves away as its rows grow, and a scrollbar held there sends no more events.
      fireEvent.scroll(box, { target: { scrollTop: last() } });
    }
    const shown = () => (end === "top" ? edges(row(0)).top - box.scrollTop : edges(row(199)).bottom - box.scrollTop);
    expect(shown()).toBe(end === "top" ? 0 : VIEWPORT);
    await act(() => new Promise<void>((resolve) => setTimeout(resolve, 200)));
    expect(shown()).toBe(end === "top" ? 0 : VIEWPORT);
    expect(box.scrollTop).toBe(end === "top" ? 0 : last());
  });

  it("stays where a jump near the end stopped when the next page arrives", async () => {
    let arrive: (reply: unknown) => void = () => {};
    routes({
      git_log: (args: InvokeArgs) => (args?.skip === 0 ? page(0, 200, true) : new Promise((resolve) => (arrive = resolve))),
      git_commit_detail: (args: InvokeArgs) => ({ ...detailReply(String(args?.hash)), parents: [hash(197)] }),
    });
    const box = await openHistory();
    clampScroll(box);
    fireEvent.click(toggle());
    fireEvent.click(row(0));
    fireEvent.click(await screen.findByRole("button", { name: "0000000" }));
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ skip: 200 }));
    expect(box.scrollTop).toBe(parseFloat(list().style.height) - VIEWPORT);
    const reached = edges(row(197)).top - box.scrollTop;
    await act(async () => arrive(page(200, 100)));
    expect(row(200)).toBeInTheDocument();
    expect(edges(row(197)).top - box.scrollTop).toBe(reached);
  });

  it("shows new commits at the very top, also after a jump to the first one", async () => {
    const first = commitReply(hash(0), [hash(1)], "commit 0", [{ kind: "branch", name: "main", fullRef: "refs/heads/main", head: true }]);
    const log = page(0, 200);
    routes({ git_log: { ...log, commits: [first, ...log.commits.slice(1)] } });
    const box = await openHistory();
    fireEvent.click(toggle());
    fireEvent.click(screen.getByRole("button", { name: "HEAD → main" }));
    moveBranch({ ...log, commits: [commitReply("a".repeat(40), [hash(0)], "brand new"), ...log.commits] });
    expect(await screen.findByText("brand new")).toBeInTheDocument();
    expect(box.scrollTop).toBe(0);
  });

  it("holds the commits on screen when new ones arrive above", async () => {
    const box = await openHistory();
    fireEvent.click(toggle());
    fireEvent.scroll(box, { target: { scrollTop: 90 * 28 } });
    const shown = edges(row(92)).top - box.scrollTop;
    const count = parseFloat(list().style.height);
    const log = page(0, 200);
    moveBranch({ ...log, commits: [commitReply("a".repeat(40), [hash(0)], "brand new"), ...log.commits] });
    await waitFor(() => expect(parseFloat(list().style.height)).toBe(count + 28));
    expect(edges(row(92)).top - box.scrollTop).toBe(shown);
  });

  it("draws the rows on screen, and loads the next page, by the rows' real heights", async () => {
    routes({ git_log: (args: InvokeArgs) => (args?.skip === 0 ? page(0, 100, true) : page(100, 10)) });
    const box = await openHistory();
    fireEvent.click(toggle());
    const scrollOn = () => fireEvent.scroll(box, { target: { scrollTop: box.scrollTop + 100 } });
    while (box.scrollTop < 1800) scrollOn();
    const drawn = [...list().querySelectorAll("li")];
    expect(edges(drawn[0]!).top).toBeLessThanOrEqual(box.scrollTop);
    expect(edges(drawn[drawn.length - 1]!).bottom).toBeGreaterThanOrEqual(box.scrollTop + VIEWPORT);
    // Row 45 is at the top here. With one-line rows it would be row 64, close enough to the end to load more.
    expect(row(45)).toBeInTheDocument();
    expect(screen.queryByText("commit 70")).toBeNull();
    expect(calls("git_log")).toHaveLength(1);
    while (box.scrollTop < 3000) scrollOn();
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ skip: 100 }));
  });

  it("pins the tree and the author over an opaque row, and starts the width again in another view", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const width = this.dataset.cell === "meta" ? 100 : /^commit 5\d/.test(this.textContent ?? "") ? 900 : 200;
      return new DOMRect(0, 0, width, 28);
    });
    const box = await openHistory();
    fireEvent.click(row(1));
    expect(row(0)).toHaveClass("bg-bg-input");
    expect(row(1)).toHaveClass("bg-bg-sidebar");
    for (const li of [row(0), row(1)]) {
      expect(li.querySelector("svg")!.parentElement).toHaveClass("sticky", "left-0", "bg-inherit");
      expect(li.querySelector("[data-cell=meta]")).toHaveClass("sticky", "right-0", "bg-inherit");
    }

    fireEvent.scroll(box, { target: { scrollTop: 50 * 28 } });
    fireEvent.scroll(box, { target: { scrollTop: 0 } });
    expect(list().style.minWidth).toBe("1020px");
    fireEvent.click(screen.getByRole("button", { name: "List" }));
    expect(list().style.minWidth).toBe("300px");
  });

  it("keeps the time and hash pinned in a narrow list, without the author", async () => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(300);
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return new DOMRect(0, 0, this.dataset.cell === "details" ? 150 : 200, 28);
    });
    await openHistory();
    const meta = row(0).querySelector<HTMLElement>("[data-cell=meta]")!;
    expect(meta).toHaveClass("sticky", "right-0");
    expect(meta).toHaveTextContent("0000000");
    expect(meta).not.toHaveTextContent("Sam");
    expect(meta.title).toContain("Sam");
  });
});

describe("Wrap text in the other commit lists", () => {
  const commits = [{ hash: H1, subject: "a long incoming subject", author: "Sam" }];
  beforeEach(() => {
    localStorage.clear();
    resetTextWrapForTests();
    resetInvokeMock();
    routes({
      git_trust: trustReply({ trusted: true, folderTrusted: true }),
      git_integrate_preview: { action: "merge", branch: "session/1", branchHead: H1, current: "main", currentHead: H1, commits, total: 1, replayed: 0, fastForward: false, conflicts: [], blocked: null, stranded: [], strandedTotal: 0 },
      git_push: { kind: "rejected", remote: "origin", target: "main", expected: H1, commits, total: 1 },
    });
  });
  afterEach(() => {
    localStorage.clear();
    resetTextWrapForTests();
  });

  const openers: [string, string, () => Promise<void>][] = [
    ["Stashes", "WIP before rebase", async () => void fireEvent.click(await screen.findByRole("tab", { name: "Stashes" }))],
    ["Tags", "Release one", async () => void fireEvent.click(await screen.findByRole("tab", { name: "Tags" }))],
    [
      "Commits that come in",
      "a long incoming subject",
      async () => {
        fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
        fireEvent.click(await screen.findByRole("button", { name: "More for session/1" }));
        fireEvent.click(await screen.findByRole("menuitem", { name: "Merge into main" }));
      },
    ],
    [
      "Commits that would be removed",
      "a long incoming subject",
      async () => {
        await screen.findByRole("tablist", { name: "Git" });
        await waitFor(() => expect(screen.getByRole("button", { name: "Push 2" })).toBeEnabled());
        fireEvent.click(screen.getByRole("button", { name: "Push 2" }));
        fireEvent.click(await screen.findByRole("button", { name: "Push anyway…" }));
      },
    ],
  ];

  it.each(openers)("scrolls or wraps the text in %s", async (name, text, open) => {
    render(<GitArea projectKey="key-a" />);
    await open();
    const line = within(await screen.findByRole("list", { name })).getByText(text);
    expect(line).toHaveClass("overflow-x-auto", "whitespace-nowrap");
    expect(line).not.toHaveClass("truncate");
    fireEvent.click(screen.getByRole("button", { name: "Wrap text" }));
    expect(line).toHaveClass("wrap-anywhere");
    expect(line).not.toHaveClass("whitespace-nowrap");
  });
});

describe("useRefreshTick", () => {
  afterEach(() => vi.useRealTimers());

  it("ticks on an interval, on focus, and stops while the page is hidden", () => {
    vi.useFakeTimers();
    const { result, unmount } = renderHook(() => useRefreshTick(1000));
    expect(result.current).toBe(0);
    act(() => vi.advanceTimersByTime(1000));
    expect(result.current).toBe(1);
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(result.current).toBe(2);
    const visibility = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    act(() => vi.advanceTimersByTime(5000));
    expect(result.current).toBe(2);
    visibility.mockReturnValue("visible");
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(result.current).toBe(3);
    visibility.mockRestore();
    unmount();
  });
});
