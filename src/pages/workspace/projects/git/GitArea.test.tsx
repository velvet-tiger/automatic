import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../../test/tauriMock";
import GitArea from "./GitArea";
import { branchesReply, detailReply, H1, logReply, statusReply, textDiff } from "./fixtures";
import { useRefreshTick } from "./useRefreshTick";

function routes(over: Record<string, unknown> = {}) {
  mockInvoke({
    git_status: statusReply(),
    git_branches: branchesReply(),
    git_log: logReply(),
    git_commit_detail: (args: InvokeArgs) => detailReply(String(args?.hash)),
    git_file_diff: (args: InvokeArgs) => ({ ...textDiff, path: String(args?.path) }),
    git_remotes: [{ name: "origin", fetchUrl: "git@github.com:o/r.git", pushUrl: null, github: { owner: "o", name: "r" } }],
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

  it("shows the branch, upstream counts and last fetch, and no write controls", async () => {
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByText("2 to push")).toBeInTheDocument();
    expect(screen.getByText("3 to pull")).toBeInTheDocument();
    expect(screen.getByText("origin/main")).toBeInTheDocument();
    expect(screen.getByText("Never fetched")).toBeInTheDocument();
    expect(calls("git_status")[0]).toEqual({ project: "key-a" });
    for (const name of [/^fetch/i, /^pull/i, /^push/i, /commit/i, /stage/i, /discard/i, /switch/i]) {
      expect(screen.queryByRole("button", { name })).toBeNull();
    }
  });

  it("names an operation in progress", async () => {
    routes({ git_status: statusReply({ operation: "rebase" }) });
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByText("A rebase is in progress. Finish or stop it in a terminal or your editor.")).toBeInTheDocument();
  });

  it("lists changes and shows the diff of the chosen file", async () => {
    render(<GitArea projectKey="key-a" />);
    const staged = await screen.findByRole("list", { name: "Staged" });
    expect(within(staged).getByRole("button")).toHaveTextContent("src/new.rs");
    const notStaged = screen.getByRole("list", { name: "Not staged" });
    expect(within(notStaged).getAllByRole("button").map((b) => b.textContent)).toEqual(["Msrc/lib.rs", "?notes.txt"]);
    // The first file is chosen at first.
    await waitFor(() => expect(calls("git_file_diff")[0]).toEqual({ project: "key-a", path: "src/new.rs", source: "staged", hash: null }));
    fireEvent.click(within(notStaged).getAllByRole("button")[1]!);
    await waitFor(() => expect(lastCall("git_file_diff")).toMatchObject({ path: "notes.txt", source: "untracked" }));
    expect(await screen.findByRole("region", { name: "Diff of notes.txt" })).toHaveTextContent("new line");
  });

  it("says when there are no changes", async () => {
    routes({ git_status: statusReply({ staged: [], unstaged: [], untracked: [] }) });
    render(<GitArea projectKey="key-a" />);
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
    expect(within(list).getAllByRole("button")).toHaveLength(4);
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
    fireEvent.click(screen.getByRole("option", { name: "session/1" }));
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

    fireEvent.click(within(screen.getByRole("list", { name: "Commits" })).getAllByRole("button")[1]!);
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
