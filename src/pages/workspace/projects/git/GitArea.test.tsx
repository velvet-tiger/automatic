import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../../test/tauriMock";
import GitArea from "./GitArea";
import { branchesReply, commitReply, detailReply, H1, logReply, statusReply, textDiff } from "./fixtures";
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

  it("puts the History filter's branches in folders, kept apart from the Branches list", async () => {
    localStorage.clear();
    const reply = branchesReply();
    const [main, session] = reply.local as Record<string, unknown>[];
    const agent = (name: string) => ({ ...session, name, fullRef: `refs/heads/${name}`, worktree: null, sessionWorktree: false });
    routes({ git_branches: { ...reply, local: [main, agent("claude/one"), agent("claude/two"), session] } });
    const { unmount } = render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("list", { name: "Commits" });

    const picker = screen.getByRole("button", { name: "Branches shown" });
    fireEvent.click(picker);
    const tree = screen.getByRole("tree", { name: "Branches shown" });
    const folder = within(tree).getByRole("treeitem", { name: "claude/, 2 branches" });
    expect(folder).toHaveAttribute("aria-expanded", "false");
    expect(within(tree).queryByRole("treeitem", { name: "one" })).toBeNull();

    // Arrow Right opens a folder; a branch inside it is a choice.
    fireEvent.keyDown(folder, { key: "ArrowRight" });
    expect(folder).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(within(tree).getByRole("treeitem", { name: "two" }));
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ scope: "branch", branch: "refs/heads/claude/two" }));
    expect(picker).toHaveTextContent("claude/two and main");

    // The Branches list keeps its own folders closed.
    fireEvent.click(screen.getByRole("tab", { name: "Branches" }));
    const local = await screen.findByRole("list", { name: "Local branches" });
    expect(within(local).getByRole("button", { name: /^claude\// })).toHaveAttribute("aria-expanded", "false");

    // Reopening the list opens the folder that holds the current choice.
    unmount();
    localStorage.clear();
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("list", { name: "Commits" });
    fireEvent.click(screen.getByRole("button", { name: "Branches shown" }));
    const closed = screen.getByRole("treeitem", { name: "claude/, 2 branches" });
    expect(closed).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(closed);
    const one = screen.getByRole("treeitem", { name: "one" });
    fireEvent.click(one);
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ branch: "refs/heads/claude/one" }));
    fireEvent.click(screen.getByRole("button", { name: "Branches shown" }));
    fireEvent.click(screen.getByRole("treeitem", { name: "claude/, 2 branches" }));
    fireEvent.click(screen.getByRole("button", { name: "Branches shown" }));
    fireEvent.click(screen.getByRole("button", { name: "Branches shown" }));
    expect(screen.getByRole("treeitem", { name: "claude/, 2 branches" })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("treeitem", { name: "one" })).toHaveAttribute("aria-selected", "true");

    // Arrow Left on a branch moves to its folder.
    fireEvent.keyDown(screen.getByRole("treeitem", { name: "one" }), { key: "ArrowLeft" });
    expect(screen.getByRole("treeitem", { name: "claude/, 2 branches" })).toHaveFocus();
    localStorage.clear();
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

    // The branch filter is Automatic's own list.
    fireEvent.click(screen.getByRole("button", { name: "Branches shown" }));
    fireEvent.click(screen.getByRole("treeitem", { name: "session/1" }));
    await waitFor(() => expect(lastCall("git_log")).toMatchObject({ scope: "branch", branch: "refs/heads/session/1" }));
    expect(screen.getByRole("button", { name: "Branches shown" })).toHaveTextContent("session/1 and main");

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

  it("wraps the area's diffs", async () => {
    render(<GitArea projectKey="key-a" />);
    const line = await screen.findByText("new line");
    expect(line).toHaveClass("whitespace-pre");
    fireEvent.click(toggle());
    expect(line).toHaveClass("whitespace-pre-wrap", "wrap-anywhere");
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
