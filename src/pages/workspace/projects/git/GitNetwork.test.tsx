import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
// tauriMock first: it replaces the Tauri modules before they load.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import GitArea from "./GitArea";
import { branchesReply, H1, H2, H3, logReply, statusReply, trustReply } from "./fixtures";

const ORIGIN = { name: "origin", fetchUrl: "git@github.com:o/r.git", pushUrl: null, github: { owner: "o", name: "r" }, pushBlock: null };

function routes(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({
    git_status: statusReply(),
    git_trust: trustReply({ trusted: true, folderTrusted: true }),
    git_branches: branchesReply(),
    git_log: logReply(),
    git_remotes: [ORIGIN],
    git_stashes: [],
    git_tags: [{ name: "v1", annotated: true, target: H1, date: "2026-12-01T10:00:00Z", subject: "Release one" }],
    agent_features_enabled: false,
    ...over,
  });
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args as InvokeArgs);
}

/** A reply that waits until the test lets it go. */
function held<T>(value: T): { route: () => Promise<T>; release: () => void } {
  let release = () => {};
  const promise = new Promise<T>((resolve) => {
    release = () => resolve(value);
  });
  return { route: () => promise, release };
}

type Handler = (event: { payload: unknown }) => void;

/** Send `payload` to the Git area's progress listener, as the backend does. */
function sendProgress(payload: unknown): void {
  const call = [...vi.mocked(listen).mock.calls].reverse().find((args) => args[0] === "git-progress");
  if (!call) throw new Error("no progress listener");
  (call[1] as unknown as Handler)({ payload });
}

async function header() {
  return screen.findByRole("button", { name: "Fetch" });
}

describe("Git area network actions", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    routes();
  });

  it("fetches every remote and pulls, and keeps Pull off without an upstream", async () => {
    routes({ git_pull: { kind: "updated", from: H1, to: H2, commits: 3 } });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await header());
    await waitFor(() => expect(calls("git_fetch")[0]).toEqual({ project: "key-a", remote: null }));
    fireEvent.click(screen.getByRole("button", { name: "Pull" }));
    await waitFor(() => expect(calls("git_pull")[0]).toEqual({ project: "key-a", mode: "fastForward", strandOk: false }));
    expect(await screen.findByText("Pulled 3 commits.")).toBeInTheDocument();
  });

  it("keeps Pull off without an upstream, with the reason", async () => {
    routes({ git_status: statusReply({ upstream: null, ahead: null, behind: null }) });
    render(<GitArea projectKey="key-a" />);
    await header();
    const pull = screen.getByRole("button", { name: "Pull" });
    expect(pull).toBeDisabled();
    expect(pull).toHaveAttribute("title", "This branch has no upstream. Push it first to set one.");
    expect(screen.getByRole("button", { name: "Push" })).toBeEnabled();
  });

  it("says plainly when a pull cannot fast-forward, and points to the Pull menu's merge and rebase", async () => {
    routes({ git_pull: { kind: "diverged", upstream: "origin/main", ahead: 2, behind: 3 } });
    render(<GitArea projectKey="key-a" />);
    await header();
    fireEvent.click(screen.getByRole("button", { name: "Pull" }));
    const notice = await screen.findByText(/Pull only fast-forwards/);
    expect(notice).toHaveTextContent("this branch has 2 commits that origin/main lacks, and origin/main has 3 commits this branch lacks. Nothing was changed.");
    expect(notice).toHaveTextContent("Use Pull with merge or Pull with rebase from the Pull menu.");
    expect(screen.getByRole("status")).toHaveClass("border-warning/40");
  });

  it("shows a push's progress with Cancel, and turns Fetch, Pull and Push off while it runs", async () => {
    const push = held({ kind: "pushed", remote: "origin", target: "main", setUpstream: false });
    routes({ git_push: push.route });
    render(<GitArea projectKey="key-a" />);
    await header();
    fireEvent.click(screen.getByRole("button", { name: "Push 2" }));
    const status = await screen.findByRole("status");
    expect(status).toHaveTextContent("Pushing 2 commits to origin/main");
    act(() => {
      sendProgress({ project: "other", phase: "Counting objects", percent: 10 });
      sendProgress({ project: "key-a", phase: "Writing objects", percent: 62 });
    });
    expect(status).toHaveTextContent("Writing objects 62%");
    expect(within(status).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
    for (const name of ["Fetch", "Pull", "Push 2"]) expect(screen.getByRole("button", { name })).toBeDisabled();
    fireEvent.click(within(status).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(calls("git_cancel")[0]).toEqual({ project: "key-a" }));
    expect(calls("git_push")[0]).toEqual({ project: "key-a", branch: "main", remote: null, track: false, expected: null });
    await act(async () => push.release());
    expect(await screen.findByText("Pushed to origin/main.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Fetch" })).toBeEnabled();
  });

  it("asks which remote a first push goes to when there are several and no default", async () => {
    let replies = 0;
    routes({
      git_status: statusReply({ upstream: null, ahead: null, behind: null }),
      git_remotes: [
        { ...ORIGIN, name: "fork", github: null },
        { ...ORIGIN, name: "team", github: null },
      ],
      git_push: () =>
        replies++ === 0 ? { kind: "chooseRemote", remotes: ["fork", "team"] } : { kind: "pushed", remote: "team", target: "main", setUpstream: true },
    });
    render(<GitArea projectKey="key-a" />);
    await header();
    fireEvent.click(screen.getByRole("button", { name: "Push" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Choose a remote" });
    // The remotes are read when the question opens, so the picker shows once they are in.
    fireEvent.click(await within(dialog).findByRole("button", { name: "Remote" }));
    fireEvent.click(await screen.findByRole("option", { name: "team" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Push" }));
    await waitFor(() => expect(calls("git_push")[1]).toEqual({ project: "key-a", branch: "main", remote: "team", track: true, expected: null }));
    expect(await screen.findByText("Pushed to team/main. main now tracks it.")).toBeInTheDocument();
    expect(screen.queryByRole("alertdialog", { name: "Choose a remote" })).toBeNull();
  });

  it("offers Push anyway after a refusal only behind a confirmation that names the commits", async () => {
    let replies = 0;
    routes({
      git_push: () =>
        replies++ === 0
          ? {
              kind: "rejected",
              remote: "origin",
              target: "main",
              expected: H3,
              commits: [{ hash: H3, subject: "fix: their work", author: "Robin" }],
              total: 4,
            }
          : { kind: "pushed", remote: "origin", target: "main", setUpstream: false },
    });
    render(<GitArea projectKey="key-a" />);
    await header();
    fireEvent.click(screen.getByRole("button", { name: "Push 2" }));
    const refused = await screen.findByRole("alertdialog", { name: "Push refused" });
    expect(refused).toHaveTextContent("origin/main has 4 commits that this branch does not have.");
    expect(within(refused).queryByRole("list")).toBeNull();
    fireEvent.click(within(refused).getByRole("button", { name: "Push anyway…" }));
    const list = within(refused).getByRole("list", { name: "Commits that would be removed" });
    expect(list).toHaveTextContent("fix: their work");
    expect(list).toHaveTextContent("Robin");
    expect(list).toHaveTextContent("and 3 commits more");
    expect(calls("git_push")).toHaveLength(1);
    fireEvent.click(within(refused).getByRole("button", { name: "Push anyway" }));
    await waitFor(() => expect(calls("git_push")[1]).toEqual({ project: "key-a", branch: "main", remote: "origin", track: false, expected: H3 }));
    expect(await screen.findByText("Pushed to origin/main.")).toBeInTheDocument();
  });

  it("pushes another branch and tracks it from the branch menu", async () => {
    routes({ git_push: { kind: "pushed", remote: "origin", target: "session/1", setUpstream: true } });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "More for session/1" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Push and track origin" }));
    await waitFor(() => expect(calls("git_push")[0]).toEqual({ project: "key-a", branch: "session/1", remote: "origin", track: true, expected: null }));
  });

  it("turns off every push to a remote that is a folder on this computer, with the reason", async () => {
    const reason = "This remote is a folder on this computer. Push to it from the Terminal.";
    routes({
      git_status: statusReply({ pushBlock: { kind: "localFolder" } }),
      git_remotes: [{ ...ORIGIN, fetchUrl: "./.cache/up.git", github: null, pushBlock: { kind: "localFolder" } }],
    });
    render(<GitArea projectKey="key-a" />);
    await header();
    const push = screen.getByRole("button", { name: "Push 2" });
    expect(push).toBeDisabled();
    expect(push).toHaveAttribute("title", reason);
    expect(screen.getByRole("button", { name: "Fetch" })).toBeEnabled();
    fireEvent.click(screen.getByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "More for session/1" }));
    const item = await screen.findByRole("menuitem", { name: "Push and track origin" });
    expect(item).toBeDisabled();
    expect(item).toHaveAttribute("title", reason);
    fireEvent.click(screen.getByRole("tab", { name: "Tags" }));
    const tag = await screen.findByRole("button", { name: "Push tag v1" });
    expect(tag).toBeDisabled();
    expect(tag).toHaveAttribute("title", reason);
    expect(calls("git_push")).toHaveLength(0);
  });

  it("shows the engine's refusal of a local-folder push, naming the Terminal button", async () => {
    routes({
      git_push: () =>
        Promise.reject(new Error("The remote origin is a folder on this computer, and pushing there runs that repository's own hooks. Automatic does not push to local folders. Use the Terminal button to push to origin there.")),
    });
    render(<GitArea projectKey="key-a" />);
    await header();
    fireEvent.click(screen.getByRole("button", { name: "Push 2" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Use the Terminal button to push to origin there.");
  });

  it("keeps every network control off in an untrusted folder, and names a remote that is a local folder", async () => {
    routes({ git_trust: trustReply({ localRemote: true }) });
    render(<GitArea projectKey="key-a" />);
    const notice = await screen.findByRole("region", { name: "Folder trust" });
    expect(notice).toHaveTextContent("origin (./.cache/up.git) is a folder on this computer. Automatic does not push there, because that repository's own hooks would run. Push to it from the Terminal.");
    expect(notice).toHaveTextContent("This repository sets core.sshCommand and has a pre-commit hook. 1 other setting is in the list too.");
    for (const name of ["Fetch", "Pull", "Push 2"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    fireEvent.click(screen.getByRole("tab", { name: "Remotes" }));
    for (const name of ["Add remote", "Fetch origin", "Edit origin", "Remove origin"]) {
      expect(await screen.findByRole("button", { name })).toBeDisabled();
    }
    expect(calls("git_fetch")).toHaveLength(0);
  });
});

describe("Git area Sync", () => {
  const PUSHED = { kind: "pushed", remote: "origin", target: "main", setUpstream: false };
  const MERGED = { kind: "merged", from: H1, to: H2 };

  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    routes();
  });

  async function clickSync() {
    render(<GitArea projectKey="key-a" />);
    await header();
    // Sync is off until the remotes are read.
    await waitFor(() => expect(screen.getByRole("button", { name: "Sync" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Sync" }));
  }

  it("pushes local commits when there is nothing to pull", async () => {
    routes({ git_pull: { kind: "upToDate" }, git_push: PUSHED });
    await clickSync();
    expect(await screen.findByText("Synced with origin/main. There was nothing to pull, and it now has every commit on this branch.")).toBeInTheDocument();
    expect(calls("git_push")).toHaveLength(1);
  });

  it("changes nothing when the checkout moved to another branch since it was last read", async () => {
    let branch = "main";
    routes({ git_status: () => statusReply({ branch, upstream: `origin/${branch}` }), git_pull: MERGED, git_push: PUSHED });
    render(<GitArea projectKey="key-a" />);
    await header();
    await waitFor(() => expect(screen.getByRole("button", { name: "Sync" })).toBeEnabled());
    branch = "feature";
    fireEvent.click(screen.getByRole("button", { name: "Sync" }));
    expect(await screen.findByText(/so nothing was synced/)).toBeInTheDocument();
    expect(calls("git_pull")).toHaveLength(0);
    expect(calls("git_push")).toHaveLength(0);
  });

  it("is off, with the error, when the remotes cannot be read", async () => {
    routes({ git_remotes: () => Promise.reject(new Error("bad config line 3")) });
    render(<GitArea projectKey="key-a" />);
    await header();
    await waitFor(() => expect(screen.getByRole("button", { name: "Sync" }).title).toBe("Automatic could not read this repository's remotes: bad config line 3"));
    expect(screen.getByRole("button", { name: "Sync" })).toBeDisabled();
  });

  it("is off when the remote pushes to another repository", async () => {
    routes({ git_remotes: [{ ...ORIGIN, pushUrl: "git@github.com:me/fork.git" }] });
    render(<GitArea projectKey="key-a" />);
    await header();
    await waitFor(() => expect(screen.getByRole("button", { name: "Sync" }).title).toMatch(/^origin has a separate push address/));
    expect(screen.getByRole("button", { name: "Sync" })).toBeDisabled();
  });

  it("pulls with a merge, then pushes the branch, and reports both once", async () => {
    const pull = held(MERGED);
    routes({ git_pull: pull.route, git_push: PUSHED });
    await clickSync();
    expect(await screen.findByText(/Syncing with origin\/main: pulling/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Sync" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Sync" })).toHaveAttribute("title", "Another git action is running. Wait for it to finish.");
    expect(calls("git_pull")).toEqual([{ project: "key-a", mode: "merge", strandOk: false }]);
    expect(calls("git_push")).toHaveLength(0);
    await act(async () => pull.release());
    expect(await screen.findByText("Synced with origin/main. Its commits were merged into this branch, and the result was pushed.")).toBeInTheDocument();
    expect(calls("git_push")).toEqual([{ project: "key-a", branch: "main", remote: null, track: false, expected: null }]);
  });

  it("skips the push when the branch was only behind", async () => {
    routes({ git_pull: { kind: "updated", from: H1, to: H2, commits: 3 }, git_push: PUSHED });
    await clickSync();
    expect(await screen.findByText("Synced with origin/main. Pulled 3 commits. This branch had no commits of its own to push.")).toBeInTheDocument();
    expect(calls("git_push")).toHaveLength(0);
  });

  it("pushes nothing when the merge stops on conflicts", async () => {
    routes({ git_pull: { kind: "stopped", operation: "merge", conflicts: ["a.txt"] }, git_push: PUSHED });
    await clickSync();
    expect(await screen.findByText(/Nothing was pushed\. Sync again when the merge is done\./)).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveClass("border-warning/40");
    expect(calls("git_push")).toHaveLength(0);
  });

  it("pushes nothing when the pull fails", async () => {
    routes({ git_pull: () => Promise.reject(new Error("Commit or stash your changes first.")), git_push: PUSHED });
    await clickSync();
    expect(await screen.findByRole("alert")).toHaveTextContent("Commit or stash your changes first.");
    expect(calls("git_push")).toHaveLength(0);
  });

  it("pushes nothing when Cancel is pressed but the pull finishes first", async () => {
    const pull = held(MERGED);
    routes({ git_pull: pull.route, git_push: PUSHED });
    await clickSync();
    await screen.findByText(/Syncing with origin\/main: pulling/);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => pull.release());
    expect(await screen.findByText(/Sync was cancelled, so nothing was pushed\./)).toBeInTheDocument();
    expect(calls("git_push")).toHaveLength(0);
  });

  it("says the pull worked when the push then fails", async () => {
    routes({ git_pull: MERGED, git_push: () => Promise.reject(new Error("pre-push hook said no")) });
    await clickSync();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Pulled and merged the upstream's commits into this branch. The push did not finish:");
    expect(alert).toHaveTextContent("pre-push hook said no");
  });

  it("opens the refused-push question when the remote moved after the pull", async () => {
    routes({
      git_pull: MERGED,
      git_push: { kind: "rejected", remote: "origin", target: "main", expected: H3, commits: [{ hash: H3, subject: "fix: theirs", author: "Robin" }], total: 1 },
    });
    await clickSync();
    expect(await screen.findByRole("alertdialog", { name: "Push refused" })).toHaveTextContent("origin/main has 1 commit that this branch does not have.");
    expect(screen.getByText("Pulled and merged the upstream's commits into this branch.")).toBeInTheDocument();
  });

  it("is off, with the reason, when the branch pushes somewhere else", async () => {
    routes({ git_status: statusReply({ pushRemote: "fork" }) });
    render(<GitArea projectKey="key-a" />);
    await header();
    const sync = screen.getByRole("button", { name: "Sync" });
    expect(sync).toBeDisabled();
    expect(sync).toHaveAttribute("title", "This branch pulls from origin/main but pushes to a different branch. Use Pull and Push instead.");
    expect(screen.getByRole("button", { name: "Push 2" })).toBeEnabled();
  });

  it("is off in an untrusted folder", async () => {
    routes({ git_trust: trustReply({}) });
    render(<GitArea projectKey="key-a" />);
    await screen.findByRole("region", { name: "Folder trust" });
    expect(screen.getByRole("button", { name: "Sync" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Sync" })).toHaveAttribute("title", "Trust this folder to use git actions");
  });
});

describe("Git area remotes and tags", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    routes();
  });

  it("adds a remote and refuses an address with a password in it", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Remotes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Add remote" }));
    const form = screen.getByRole("form", { name: "Add remote" });
    fireEvent.change(within(form).getByRole("textbox", { name: "Remote name" }), { target: { value: "fork" } });
    fireEvent.change(within(form).getByRole("textbox", { name: "Address" }), { target: { value: "https://me:secret@github.com/me/r.git" } });
    expect(form).toHaveTextContent("A credential helper keeps them safely.");
    expect(within(form).getByRole("button", { name: "Add remote" })).toBeDisabled();
    fireEvent.change(within(form).getByRole("textbox", { name: "Address" }), { target: { value: "ext::sh -c x" } });
    expect(within(form).getByRole("button", { name: "Add remote" })).toBeDisabled();
    fireEvent.change(within(form).getByRole("textbox", { name: "Address" }), { target: { value: "git@github.com:me/r.git" } });
    fireEvent.click(within(form).getByRole("button", { name: "Add remote" }));
    await waitFor(() => expect(calls("git_add_remote")[0]).toEqual({ project: "key-a", name: "fork", url: "git@github.com:me/r.git" }));
    await waitFor(() => expect(screen.queryByRole("form", { name: "Add remote" })).toBeNull());
  });

  it("edits a remote's name and addresses, and fetches it", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Remotes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Fetch origin" }));
    await waitFor(() => expect(calls("git_fetch")[0]).toEqual({ project: "key-a", remote: "origin" }));
    fireEvent.click(screen.getByRole("button", { name: "Edit origin" }));
    const form = screen.getByRole("form", { name: "Edit origin" });
    expect(within(form).getByRole("button", { name: "Save" })).toBeDisabled();
    fireEvent.change(within(form).getByRole("textbox", { name: "Remote name" }), { target: { value: "upstream" } });
    fireEvent.change(within(form).getByRole("textbox", { name: "Push address" }), { target: { value: "ssh://git@example.com/r.git" } });
    fireEvent.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(calls("git_rename_remote")[0]).toEqual({ project: "key-a", from: "origin", to: "upstream" }));
    await waitFor(() =>
      expect(calls("git_set_remote_urls")[0]).toEqual({ project: "key-a", name: "upstream", url: "git@github.com:o/r.git", pushUrl: "ssh://git@example.com/r.git" }),
    );
  });

  it("removes a remote only after asking", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Remotes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Remove origin" }));
    const ask = screen.getByRole("alertdialog", { name: "Remove origin" });
    expect(ask).toHaveTextContent("Nothing changes on the remote.");
    expect(calls("git_remove_remote")).toHaveLength(0);
    fireEvent.click(within(ask).getByRole("button", { name: "Remove remote" }));
    await waitFor(() => expect(calls("git_remove_remote")[0]).toEqual({ project: "key-a", name: "origin" }));
  });

  it("pushes one tag and deletes it on the remote only after asking", async () => {
    routes({
      git_push_tag: { kind: "pushed", remote: "origin", target: "v1", setUpstream: false },
      git_delete_remote_tag: { kind: "pushed", remote: "origin", target: "v1", setUpstream: false },
    });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Tags" }));
    fireEvent.click(await screen.findByRole("button", { name: "Push tag v1" }));
    await waitFor(() => expect(calls("git_push_tag")[0]).toEqual({ project: "key-a", name: "v1", remote: null }));
    expect(await screen.findByText("Pushed tag v1 to origin.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "More for tag v1" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Delete on remote…" }));
    const ask = screen.getByRole("alertdialog", { name: "Delete tag v1 on a remote" });
    expect(ask).toHaveTextContent("The tag here stays.");
    expect(calls("git_delete_remote_tag")).toHaveLength(0);
    fireEvent.click(within(ask).getByRole("button", { name: "Delete on origin" }));
    await waitFor(() => expect(calls("git_delete_remote_tag")[0]).toEqual({ project: "key-a", name: "v1", remote: "origin" }));
  });
});
