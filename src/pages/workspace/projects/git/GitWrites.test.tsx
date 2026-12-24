import { beforeEach, describe, expect, it, vi } from "vitest";
import { act } from "@testing-library/react";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../../../test/tauriMock";
import GitArea from "./GitArea";
import type { GitLinks } from "./links";
import { branchesReply, detailReply, H1, logReply, statusReply, textDiff, trustReply } from "./fixtures";

function routes(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({
    git_status: statusReply(),
    git_trust: trustReply({ trusted: true, folderTrusted: true }),
    git_branches: branchesReply(),
    git_log: logReply(),
    git_commit_detail: (args: InvokeArgs) => detailReply(String(args?.hash)),
    git_file_diff: (args: InvokeArgs) => ({ ...textDiff, path: String(args?.path) }),
    git_remotes: [],
    git_stashes: [{ hash: H1, message: "WIP before rebase", branch: "main", timestamp: "2026-12-01T10:00:00Z", files: 3 }],
    git_tags: [{ name: "v1", annotated: true, target: H1, date: "2026-12-01T10:00:00Z", subject: "Release one" }],
    agent_features_enabled: false,
    ...over,
  });
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args as InvokeArgs);
}

const reject = (message: string) => () => Promise.reject(new Error(message));

describe("Git area trust", () => {
  beforeEach(() => {
    resetInvokeMock();
    routes({ git_trust: trustReply() });
  });

  it("names what git would run and turns every git action off until trusted", async () => {
    render(<GitArea projectKey="key-a" />);
    const notice = await screen.findByRole("region", { name: "Folder trust" });
    expect(notice).toHaveTextContent("This folder is not trusted, so the Git area is read-only.");
    expect(notice).toHaveTextContent("This repository sets core.sshCommand and has a pre-commit hook.");
    for (const name of ["Stage all", "Unstage all", "Stage src/lib.rs", "Discard src/lib.rs"]) {
      const button = screen.getByRole("button", { name });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute("title", "Trust this folder to use git actions");
    }
    expect(screen.getByRole("textbox", { name: "Commit message" })).toBeDisabled();
    fireEvent.click(screen.getByRole("tab", { name: "Branches" }));
    expect(await screen.findByRole("button", { name: "New branch" })).toBeDisabled();
    fireEvent.click(screen.getByRole("tab", { name: "Stashes" }));
    expect(await screen.findByRole("button", { name: "Apply WIP before rebase" })).toBeDisabled();
    expect(calls("git_stage")).toHaveLength(0);
  });

  it("reviews and trusts the folder with both fingerprints, then turns actions on", async () => {
    let trusted = false;
    routes({
      git_trust: () => trustReply({ trusted }),
      git_trust_folder: () => {
        trusted = true;
        return null;
      },
    });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Review and trust" }));
    const list = screen.getByRole("list", { name: "What git would run" });
    expect(list).toHaveTextContent("core.sshCommand");
    expect(list).toHaveTextContent("ssh -i key");
    expect(list).toHaveTextContent("pre-commit hook");
    // The folder is new to Automatic, so agent sessions are named too.
    expect(screen.getByText(/also lets agent sessions start here/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Trust this folder" }));
    await waitFor(() => expect(calls("git_trust_folder")[0]).toEqual({ project: "key-a", settingsFingerprint: "folder-fp", gitFingerprint: "git-fp" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Folder trust" })).toBeNull());
    expect(screen.getByRole("button", { name: "Stage all" })).toBeEnabled();
  });

  it("says when only Automatic's check changed, not the repository", async () => {
    routes({ git_trust: trustReply({ checkChanged: true, folderTrusted: true }) });
    render(<GitArea projectKey="key-a" />);
    const notice = await screen.findByRole("region", { name: "Folder trust" });
    expect(notice).toHaveTextContent("Automatic changed how it checks git settings. Review and trust this folder again.");
    expect(notice).not.toHaveTextContent("changed since you trusted it");
  });

  it("says when the git settings changed since the folder was trusted", async () => {
    routes({ git_trust: trustReply({ changed: true, folderTrusted: true }) });
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByRole("region", { name: "Folder trust" })).toHaveTextContent("changed since you trusted it");
    fireEvent.click(screen.getByRole("button", { name: "Review and trust" }));
    expect(screen.queryByText(/also lets agent sessions start here/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Trust this folder" }));
    await waitFor(() => expect(calls("git_trust_folder")[0]).toMatchObject({ settingsFingerprint: null }));
  });

  it("names submodule settings in the notice and the review", async () => {
    routes({ git_trust: trustReply({ submoduleItem: true }) });
    render(<GitArea projectKey="key-a" />);
    const notice = await screen.findByRole("region", { name: "Folder trust" });
    expect(notice).toHaveTextContent("and its submodules' too");
    expect(notice).toHaveTextContent("This repository and its submodules set core.sshCommand and core.fsmonitor and have a pre-commit hook.");
    fireEvent.click(screen.getByRole("button", { name: "Review and trust" }));
    expect(screen.getByRole("list", { name: "What git would run" })).toHaveTextContent("in submodule lib");
  });

  it("offers no trust for a repository too large to check", async () => {
    routes({ git_trust: trustReply({ untrustable: "The hooks folder holds 900 files." }) });
    render(<GitArea projectKey="key-a" />);
    expect(await screen.findByRole("region", { name: "Folder trust" })).toHaveTextContent("The hooks folder holds 900 files.");
    expect(screen.queryByRole("button", { name: "Review and trust" })).toBeNull();
  });
});

describe("Git area actions", () => {
  beforeEach(() => {
    resetInvokeMock();
    routes();
  });

  it("stages and unstages files and reads the status again", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Stage src/lib.rs" }));
    await waitFor(() => expect(calls("git_stage")[0]).toEqual({ project: "key-a", paths: ["src/lib.rs"] }));
    await waitFor(() => expect(calls("git_status").length).toBeGreaterThanOrEqual(2));
    fireEvent.click(screen.getByRole("button", { name: "Unstage all" }));
    await waitFor(() => expect(calls("git_unstage")[0]).toEqual({ project: "key-a", paths: null }));
  });

  it("commits the message and clears it", async () => {
    routes({ git_commit: { hash: "a".repeat(40) } });
    render(<GitArea projectKey="key-a" />);
    const message = await screen.findByRole("textbox", { name: "Commit message" });
    const button = screen.getByRole("button", { name: "Commit 1 file" });
    expect(button).toBeDisabled();
    fireEvent.change(message, { target: { value: "--feat: x\n\nbody" } });
    fireEvent.click(button);
    await waitFor(() => expect(calls("git_commit")[0]).toEqual({ project: "key-a", message: "--feat: x\n\nbody", amend: false }));
    await waitFor(() => expect(message).toHaveValue(""));
  });

  it("shows a failing hook's output in the commit box and keeps the message", async () => {
    routes({ git_commit: reject("git commit failed:\nlint: bad.rs line 3") });
    render(<GitArea projectKey="key-a" />);
    const message = await screen.findByRole("textbox", { name: "Commit message" });
    fireEvent.change(message, { target: { value: "feat: x" } });
    fireEvent.click(screen.getByRole("button", { name: "Commit 1 file" }));
    const failure = await screen.findByRole("alert", { name: "Commit failed" });
    expect(failure).toHaveTextContent("lint: bad.rs line 3");
    expect(message).toHaveValue("feat: x");
  });

  it("fills the last message to change the last commit and warns when it is pushed", async () => {
    routes({ git_amend_info: { message: "fix: old", onRemote: true, remotes: ["origin/main"] }, git_commit: { hash: "b".repeat(40) } });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("checkbox", { name: "Change the last commit" }));
    expect(await screen.findByRole("textbox", { name: "Commit message" })).toHaveValue("fix: old");
    expect(await screen.findByRole("note")).toHaveTextContent("already on origin/main");
    fireEvent.click(screen.getByRole("button", { name: "Change last commit" }));
    await waitFor(() => expect(calls("git_commit")[0]).toMatchObject({ message: "fix: old", amend: true }));
  });

  it("writes a message with AI when agent features are on", async () => {
    routes({ agent_features_enabled: true, git_ai_commit_message: "feat: from ai" });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Write message with AI" }));
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Commit message" })).toHaveValue("feat: from ai"));
  });

  it("asks before a discard, shows the lines that go, and discards on confirm", async () => {
    const diff = {
      path: "src/lib.rs",
      body: { type: "text", hunks: [{ header: "@@ -1 +1 @@", lines: [{ kind: "removed", text: "old", oldLine: 1, newLine: null }, { kind: "added", text: "my new work", oldLine: null, newLine: 1 }] }] },
    };
    routes({ git_file_diff: diff });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Discard src/lib.rs" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Discard src/lib.rs" });
    expect(await within(dialog).findByLabelText("Lines you will lose")).toHaveTextContent("my new work");
    expect(dialog).toHaveTextContent("1 line will be lost, and 1 removed lines come back");
    expect(calls("git_discard")).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Discard changes" }));
    await waitFor(() => expect(calls("git_discard")[0]).toEqual({ project: "key-a", path: "src/lib.rs", untracked: false }));
  });

  it("deletes a new file only after asking", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Discard notes.txt" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Discard notes.txt" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Discard notes.txt" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete file" }));
    await waitFor(() => expect(calls("git_discard")[0]).toMatchObject({ path: "notes.txt", untracked: true }));
  });

  it("shows the running action with Cancel, which stops it in this project", async () => {
    let finish: (value: unknown) => void = () => {};
    routes({ git_commit: () => new Promise((resolve) => (finish = resolve)) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.change(await screen.findByRole("textbox", { name: "Commit message" }), { target: { value: "feat: x" } });
    fireEvent.click(screen.getByRole("button", { name: "Commit 1 file" }));
    const running = await screen.findByRole("status");
    expect(running).toHaveTextContent("Committing…");
    // Every other action is off while one runs.
    expect(screen.getByRole("button", { name: "Stage all" })).toBeDisabled();
    fireEvent.click(within(running).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(calls("git_cancel")[0]).toEqual({ project: "key-a" }));
    await act(async () => finish({ hash: "c".repeat(40) }));
    await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  });

  it("turns Stage all off while files have conflicts", async () => {
    routes({ git_status: statusReply({ conflicted: [{ path: "c.rs", origPath: null, kind: "conflicted" }] }) });
    render(<GitArea projectKey="key-a" />);
    const button = await screen.findByRole("button", { name: "Stage all" });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute("title", "Resolve the conflicts first, or stage files one by one");
  });

  it("unstages both paths of a staged rename", async () => {
    routes({ git_status: statusReply({ staged: [{ path: "new.rs", origPath: "old.rs", kind: "renamed" }] }) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Unstage new.rs" }));
    await waitFor(() => expect(calls("git_unstage")[0]).toEqual({ project: "key-a", paths: ["new.rs", "old.rs"] }));
  });

  it("shows an action's failure in the area", async () => {
    routes({ git_stage: reject("Another git command is changing this repository") });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("button", { name: "Stage all" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Another git command is changing this repository");
  });
});

describe("Git area branches, stashes and tags", () => {
  const branches = () => {
    const reply = branchesReply();
    (reply.local as Record<string, unknown>[]).push({
      name: "feature/x",
      fullRef: "refs/heads/feature/x",
      head: H1,
      date: "2026-12-01T10:00:00Z",
      upstream: null,
      upstreamGone: false,
      ahead: null,
      behind: null,
      current: false,
      merged: false,
      worktree: null,
      sessionWorktree: false,
    });
    return reply;
  };

  beforeEach(() => {
    resetInvokeMock();
    routes({ git_branches: branches() });
  });

  it("asks what to do with changes before a switch", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switch to feature/x" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Switch to feature/x" });
    expect(calls("git_switch_branch")).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Stash them" }));
    await waitFor(() => expect(calls("git_switch_branch")[0]).toEqual({ project: "key-a", name: "feature/x", changes: "stash" }));
  });

  it("switches at once when there are no changes, and offers no switch for a worktree's branch", async () => {
    routes({ git_branches: branches(), git_status: statusReply({ staged: [], unstaged: [], untracked: [] }) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switch to feature/x" }));
    await waitFor(() => expect(calls("git_switch_branch")[0]).toMatchObject({ changes: "bring" }));
    expect(screen.queryByRole("button", { name: "Switch to session/1" })).toBeNull();
  });

  it("switches from the History panel, asking about changes first and keeping the history shown", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switch to feature/x" }));
    const row = screen.getByRole("treeitem", { name: "feature/x" });
    const first = await screen.findByRole("alertdialog", { name: "Switch to feature/x" });
    expect(first.parentElement).toHaveFocus();
    fireEvent.click(within(first).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(row).toHaveFocus();

    fireEvent.click(screen.getByRole("button", { name: "Switch to feature/x" }));
    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(calls("git_switch_branch")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Switch to feature/x" }));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Stash them" }));
    await waitFor(() => expect(calls("git_switch_branch")).toEqual([{ project: "key-a", name: "feature/x", changes: "stash" }]));
    await waitFor(() => expect(row).toHaveFocus());
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(screen.getByRole("treeitem", { name: "All branches" })).toHaveAttribute("aria-selected", "true");
  });

  it("leaves focus where the user moved it while a switch ran", async () => {
    let finish: (value: null) => void = () => {};
    routes({ git_branches: branches(), git_switch_branch: () => new Promise((resolve) => (finish = resolve)) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switch to feature/x" }));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Bring them" }));
    const find = screen.getByRole("searchbox", { name: "Find a commit, author or file" });
    act(() => find.focus());
    await act(async () => finish(null));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(find).toHaveFocus();
  });

  it("switches at once from the History panel when there are no changes, and shows a refusal", async () => {
    routes({ git_branches: branches(), git_status: statusReply({ staged: [], unstaged: [], untracked: [] }), git_switch_branch: reject("refused") });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    fireEvent.click(await screen.findByRole("button", { name: "Switch to feature/x" }));
    await waitFor(() => expect(calls("git_switch_branch")[0]).toMatchObject({ name: "feature/x", changes: "bring" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("refused");
    expect(screen.getByRole("treeitem", { name: "feature/x" })).toHaveFocus();
  });

  it("checks out a remote branch from the History panel and says why other rows cannot switch", async () => {
    const reply = branches();
    const remote = reply.remote as Record<string, unknown>[];
    remote.push({ name: "origin/release", fullRef: "refs/remotes/origin/release", remote: "origin", head: H1, date: "2026-11-30T10:00:00Z" });
    remote.push({ name: "origin/HEAD", fullRef: "refs/remotes/origin/HEAD", remote: "origin", head: H1, date: "2026-11-30T10:00:00Z" });
    routes({ git_branches: reply });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const elsewhere = await screen.findByRole("button", { name: "Switch to session/1" });
    expect(elsewhere).toBeDisabled();
    expect(elsewhere).toHaveAttribute("title", "session/1 is checked out in another worktree, so it cannot be switched to here.");
    expect(screen.getByRole("button", { name: "Check out origin/main" })).toHaveAttribute("title", "A local branch named main exists. Switch to it instead.");
    expect(screen.queryByRole("button", { name: "Switch to main" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Check out origin/HEAD" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Check out origin/release" }));
    fireEvent.click(within(await screen.findByRole("alertdialog", { name: "Switch to release" })).getByRole("button", { name: "Bring them" }));
    await waitFor(() => expect(calls("git_checkout_remote")[0]).toEqual({ project: "key-a", remoteRef: "refs/remotes/origin/release", local: "release", changes: "bring" }));
  });

  it("turns switching off in the History panel while the folder is not trusted", async () => {
    routes({ git_branches: branches(), git_trust: trustReply() });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const button = await screen.findByRole("button", { name: "Switch to feature/x" });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute("title", "Trust this folder to use git actions");
  });

  describe("the History panel's More menu", () => {
    const ORIGIN = { name: "origin", fetchUrl: "https://e/o.git", pushUrl: null, github: null, pushBlock: null };
    const row = (name: string | RegExp) => screen.getByRole("treeitem", { name });
    const itemNames = () => screen.getAllByRole("menuitem").map((item) => item.textContent);
    /** The branches reply with `feature/x` under another name, or left out for null. */
    const withX = (name: string | null) => {
      const reply = branches();
      const local = reply.local as Record<string, unknown>[];
      if (name === null) local.pop();
      else Object.assign(local[2]!, { name, fullRef: `refs/heads/${name}` });
      return reply;
    };

    async function openMenu(name: string, links: GitLinks = {}) {
      render(<GitArea projectKey="key-a" links={links} />);
      fireEvent.click(await screen.findByRole("tab", { name: "History" }));
      fireEvent.click(await screen.findByRole("button", { name: `More for ${name}` }));
    }
    const pick = (name: string) => fireEvent.click(screen.getByRole("menuitem", { name }));

    it("offers the same actions as the Branches tab", async () => {
      routes({ git_branches: branches(), git_remotes: [ORIGIN] });
      render(<GitArea projectKey="key-a" />);
      const listed: Record<string, (string | null)[][]> = {};
      for (const tab of ["Branches", "History"]) {
        fireEvent.click(await screen.findByRole("tab", { name: tab }));
        listed[tab] = [];
        for (const name of ["main", "session/1", "feature/x"]) {
          const more = await screen.findByRole("button", { name: `More for ${name}` });
          fireEvent.click(more);
          await screen.findByRole("menuitem", { name: "Push and track origin" });
          listed[tab]!.push(itemNames());
          fireEvent.click(more);
        }
      }
      expect(listed.History).toEqual(listed.Branches);
      expect(listed.History).toEqual([
        ["Push and track origin", "Rename…", "Copy name"],
        ["Merge into main", "Rebase onto main (switches to session/1)", "Push and track origin", "Copy name"],
        ["Switch to this branch", "Merge into main", "Rebase onto main (switches to feature/x)", "Push and track origin", "Rename…", "Copy name", "Delete…"],
      ]);
      expect(screen.queryByRole("button", { name: "More for origin/main" })).toBeNull();
    });

    it("limits a branch in another worktree, and pushes with the exact arguments", async () => {
      routes({ git_branches: branches(), git_remotes: [ORIGIN], git_push: { kind: "pushed", remote: "origin", target: "session/1", upstreamSet: true } });
      await openMenu("session/1");
      expect(screen.getByRole("menuitem", { name: "Rebase onto main (switches to session/1)" })).toBeDisabled();
      fireEvent.click(await screen.findByRole("menuitem", { name: "Push and track origin" }));
      await waitFor(() => expect(calls("git_push")[0]).toMatchObject({ project: "key-a", branch: "session/1", remote: "origin" }));
      expect(row("session/1")).toHaveFocus();
    });

    it("keeps the row's buttons shown while the menu is open", async () => {
      await openMenu("feature/x");
      const more = screen.getByRole("button", { name: "More for feature/x" });
      expect(more).toHaveAttribute("aria-expanded", "true");
      expect(more.closest("span")).toHaveClass("hidden", "group-hover:flex", "group-focus-within:flex", "has-[[aria-expanded=true]]:flex");
    });

    it("switches through the panel's question", async () => {
      await openMenu("feature/x");
      pick("Switch to this branch");
      const question = await screen.findByRole("alertdialog", { name: "Switch to feature/x" });
      expect(question.parentElement).toHaveFocus();
      expect(calls("git_switch_branch")).toHaveLength(0);
      fireEvent.click(within(question).getByRole("button", { name: "Bring them" }));
      await waitFor(() => expect(calls("git_switch_branch")).toEqual([{ project: "key-a", name: "feature/x", changes: "bring" }]));
    });

    it("renames, moving the filter and focus to the new name without reading the old one again", async () => {
      let name = "feature/x";
      routes({
        git_branches: () => withX(name),
        git_rename_branch: () => {
          name = "topic";
          return null;
        },
      });
      await openMenu("feature/x");
      fireEvent.click(row("feature/x"));
      await waitFor(() => expect(calls("git_log").slice(-1)[0]).toMatchObject({ scope: "branch", branch: "refs/heads/feature/x" }));
      const before = calls("git_log").length;
      pick("Rename…");
      const input = screen.getByRole("textbox", { name: "Rename feature/x: name" });
      expect(input).toHaveFocus();
      fireEvent.change(input, { target: { value: "topic" } });
      fireEvent.click(screen.getByRole("button", { name: "Rename" }));
      await waitFor(() => expect(calls("git_rename_branch")).toEqual([{ project: "key-a", from: "feature/x", to: "topic" }]));
      await waitFor(() => expect(screen.getByRole("treeitem", { name: "topic" })).toHaveAttribute("aria-selected", "true"));
      await waitFor(() => expect(row("topic")).toHaveFocus());
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
      const after = calls("git_log").slice(before);
      expect(after.length).toBeGreaterThan(0);
      for (const args of after) expect(args).toMatchObject({ scope: "branch", branch: "refs/heads/topic" });
    });

    it("leaves another filter alone when a branch is renamed", async () => {
      await openMenu("feature/x");
      fireEvent.click(row(/^main/));
      pick("Rename…");
      fireEvent.change(screen.getByRole("textbox", { name: "Rename feature/x: name" }), { target: { value: "topic" } });
      fireEvent.click(screen.getByRole("button", { name: "Rename" }));
      await waitFor(() => expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull());
      expect(row(/^main/)).toHaveAttribute("aria-selected", "true");
    });

    it("asks before deleting an unmerged branch, forces, and shows all branches again", async () => {
      let there = true;
      routes({
        git_branches: () => withX(there ? "feature/x" : null),
        git_delete_branch: () => {
          there = false;
          return "deleted";
        },
      });
      await openMenu("feature/x");
      fireEvent.click(row("feature/x"));
      await waitFor(() => expect(calls("git_log").slice(-1)[0]).toMatchObject({ branch: "refs/heads/feature/x" }));
      const before = calls("git_log").length;
      pick("Delete…");
      const question = await screen.findByRole("alertdialog", { name: "Delete feature/x" });
      expect(question.parentElement).toHaveFocus();
      expect(calls("git_delete_branch")).toHaveLength(0);
      fireEvent.click(within(question).getByRole("button", { name: "Delete anyway" }));
      await waitFor(() => expect(calls("git_delete_branch")).toEqual([{ project: "key-a", name: "feature/x", force: true }]));
      await waitFor(() => expect(screen.queryByRole("treeitem", { name: "feature/x" })).toBeNull());
      expect(row("All branches")).toHaveAttribute("aria-selected", "true");
      await waitFor(() => expect(row("All branches")).toHaveFocus());
      expect(screen.queryByRole("alertdialog")).toBeNull();
      const after = calls("git_log").slice(before);
      expect(after.length).toBeGreaterThan(0);
      for (const args of after) expect(args).toMatchObject({ scope: "all", branch: null });
    });

    it("deletes a merged branch at once and resets the filter, asking only when git says it is not merged", async () => {
      let there = true;
      let answer = "notMerged";
      routes({
        git_branches: () => {
          const reply = withX(there ? "feature/x" : null);
          if (there) (reply.local as Record<string, unknown>[])[2]!.merged = true;
          return reply;
        },
        git_delete_branch: () => {
          there = answer !== "deleted";
          return answer;
        },
      });
      await openMenu("feature/x");
      fireEvent.click(row("feature/x"));
      pick("Delete");
      const question = await screen.findByRole("alertdialog", { name: "Delete feature/x" });
      expect(question.parentElement).toHaveFocus();
      expect(row("feature/x")).toHaveAttribute("aria-selected", "true");
      fireEvent.click(within(question).getByRole("button", { name: "Cancel" }));
      answer = "deleted";
      fireEvent.click(screen.getByRole("button", { name: "More for feature/x" }));
      pick("Delete");
      await waitFor(() => expect(screen.queryByRole("treeitem", { name: "feature/x" })).toBeNull());
      expect(calls("git_delete_branch").map((args) => args?.force)).toEqual([false, false]);
      expect(row("All branches")).toHaveAttribute("aria-selected", "true");
    });

    it("gives focus back to the row on Cancel and Escape, and not when the user moved it", async () => {
      await openMenu("feature/x");
      pick("Delete…");
      const more = () => screen.getByRole("button", { name: "More for feature/x" });
      fireEvent.click(within(screen.getByRole("alertdialog", { name: "Delete feature/x" })).getByRole("button", { name: "Cancel" }));
      expect(screen.queryByRole("alertdialog")).toBeNull();
      expect(row("feature/x")).toHaveFocus();

      fireEvent.click(more());
      pick("Delete…");
      fireEvent.keyDown(screen.getByRole("alertdialog", { name: "Delete feature/x" }), { key: "Escape" });
      expect(screen.queryByRole("alertdialog")).toBeNull();
      expect(row("feature/x")).toHaveFocus();

      fireEvent.click(more());
      pick("Rename…");
      fireEvent.keyDown(screen.getByRole("textbox", { name: "Rename feature/x: name" }), { key: "Escape" });
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
      expect(row("feature/x")).toHaveFocus();

      fireEvent.click(more());
      pick("Rename…");
      const find = screen.getByRole("searchbox", { name: "Find a commit, author or file" });
      act(() => find.focus());
      fireEvent.click(within(screen.getByRole("form", { name: "Rename feature/x" })).getByRole("button", { name: "Cancel" }));
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
      expect(find).toHaveFocus();
      expect(calls("git_rename_branch")).toHaveLength(0);
      expect(calls("git_delete_branch")).toHaveLength(0);
    });

    it("keeps one form open at a time, the New branch form included", async () => {
      await openMenu("feature/x");
      pick("Rename…");
      fireEvent.click(screen.getByRole("button", { name: "New branch" }));
      expect(screen.getByRole("form", { name: "New branch" })).toBeInTheDocument();
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "More for main" }));
      pick("Rename…");
      expect(screen.queryByRole("form", { name: "New branch" })).toBeNull();
      expect(screen.getByRole("textbox", { name: "Rename main: name" })).toHaveValue("main");
      fireEvent.click(screen.getByRole("button", { name: "More for feature/x" }));
      pick("Rename…");
      expect(screen.queryByRole("form", { name: "Rename main" })).toBeNull();
      expect(screen.getByRole("textbox", { name: "Rename feature/x: name" })).toHaveValue("feature/x");
    });

    it("closes the form when a refresh no longer has the branch", async () => {
      let there = true;
      routes({ git_branches: () => withX(there ? "feature/x" : null) });
      await openMenu("feature/x");
      pick("Rename…");
      there = false;
      fireEvent.focus(window);
      await waitFor(() => expect(screen.queryByRole("treeitem", { name: "feature/x" })).toBeNull());
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
      await waitFor(() => expect(row("All branches")).toHaveFocus());
      // The form does not come back with the branch.
      there = true;
      fireEvent.focus(window);
      await screen.findByRole("treeitem", { name: "feature/x" });
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
    });

    it("focuses the name field again when Rename is picked while its form is open", async () => {
      await openMenu("feature/x");
      pick("Rename…");
      fireEvent.click(screen.getByRole("button", { name: "More for feature/x" }));
      pick("Rename…");
      expect(screen.getByRole("textbox", { name: "Rename feature/x: name" })).toHaveFocus();
    });

    /** Renames feature/x to topic and holds the reply, while a refresh already shows the branches with `seen`. */
    async function heldRename(seen: string | null) {
      let name: string | null = "feature/x";
      let settle: { resolve: (value: null) => void; reject: (error: Error) => void } | null = null;
      routes({
        git_branches: () => withX(name),
        git_rename_branch: () => new Promise((resolve, reject) => (settle = { resolve, reject })),
      });
      await openMenu("feature/x");
      fireEvent.click(row("feature/x"));
      pick("Rename…");
      fireEvent.change(screen.getByRole("textbox", { name: "Rename feature/x: name" }), { target: { value: "topic" } });
      fireEvent.click(screen.getByRole("button", { name: "Rename" }));
      await waitFor(() => expect(settle).not.toBeNull());
      name = seen;
      fireEvent.focus(window);
      await waitFor(() => expect(screen.queryByRole("treeitem", { name: "feature/x" })).toBeNull());
      return settle!;
    }

    it("follows a rename that a refresh shows before its reply arrives", async () => {
      const reply = await heldRename("topic");
      await act(async () => reply.resolve(null));
      await waitFor(() => expect(row("topic")).toHaveFocus());
      expect(row("topic")).toHaveAttribute("aria-selected", "true");
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
    });

    it("closes the form of a branch that went away while its rename ran and failed", async () => {
      const reply = await heldRename(null);
      await act(async () => reply.reject(new Error("no such branch")));
      expect(await screen.findByRole("alert")).toHaveTextContent("no such branch");
      await waitFor(() => expect(row("All branches")).toHaveFocus());
      // Closed for good, not only hidden: it stays away when the branch comes back.
      routes({ git_branches: branches() });
      fireEvent.focus(window);
      await screen.findByRole("treeitem", { name: "feature/x" });
      expect(screen.queryByRole("form", { name: "Rename feature/x" })).toBeNull();
    });

    it("opens a branch's session, and offers that only where one works", async () => {
      const openSession = vi.fn();
      const sessions = [{ id: "s1", folder: "/elsewhere", worktreeBranch: "session/1", updatedAt: "2026-12-01T00:00:00Z" }];
      await openMenu("feature/x", { sessions, openSession });
      expect(screen.queryByRole("menuitem", { name: "Open session" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "More for feature/x" }));
      fireEvent.click(screen.getByRole("button", { name: "More for session/1" }));
      pick("Open session");
      expect(openSession).toHaveBeenCalledWith("s1");
    });

    it("turns its git actions off while the folder is not trusted, but not Copy name", async () => {
      routes({ git_branches: branches(), git_remotes: [ORIGIN], git_trust: trustReply() });
      await openMenu("feature/x");
      await screen.findByRole("menuitem", { name: "Push and track origin" });
      for (const item of screen.getAllByRole("menuitem")) {
        if (item.textContent === "Copy name") {
          expect(item).toBeEnabled();
          continue;
        }
        expect(item).toBeDisabled();
        expect(item).toHaveAttribute("title", "Trust this folder to use git actions");
      }
    });
  });

  it("confirms before deleting a branch that is not merged, then forces", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "More for feature/x" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Delete feature/x" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete anyway" }));
    await waitFor(() => expect(calls("git_delete_branch")[0]).toEqual({ project: "key-a", name: "feature/x", force: true }));
  });

  it("asks before forcing only when the engine says the branch is not merged, and shows other errors", async () => {
    const reply = branches();
    (reply.local as Record<string, unknown>[])[2]!.merged = true;
    routes({ git_branches: reply, git_delete_branch: (args: InvokeArgs) => (args?.force === true ? "deleted" : "notMerged") });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "More for feature/x" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete" }));
    await waitFor(() => expect(calls("git_delete_branch")[0]).toMatchObject({ force: false }));
    fireEvent.click(within(await screen.findByRole("alertdialog", { name: "Delete feature/x" })).getByRole("button", { name: "Delete anyway" }));
    await waitFor(() => expect(calls("git_delete_branch")[1]).toMatchObject({ force: true }));
  });

  it("shows a delete that failed for another reason, with no force offer", async () => {
    const reply = branches();
    (reply.local as Record<string, unknown>[])[2]!.merged = true;
    routes({ git_branches: reply, git_delete_branch: reject("Another git command is changing this repository") });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "More for feature/x" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Another git command is changing this repository");
    expect(screen.queryByRole("alertdialog", { name: "Delete feature/x" })).toBeNull();
  });

  it("makes a new branch and refuses a name that looks like an option", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    fireEvent.click(await screen.findByRole("button", { name: "New branch" }));
    const name = screen.getByRole("textbox", { name: "New branch: name" });
    fireEvent.change(name, { target: { value: "--force" } });
    expect(screen.getByRole("button", { name: "Create branch" })).toBeDisabled();
    fireEvent.change(name, { target: { value: "feature/y" } });
    fireEvent.click(screen.getByRole("button", { name: "Create branch" }));
    // The tree has changes, so the switch asks first.
    const question = await screen.findByRole("alertdialog", { name: "Switch to feature/y" });
    expect(calls("git_create_branch")).toHaveLength(0);
    fireEvent.click(within(question).getByRole("button", { name: "Bring them" }));
    await waitFor(() => expect(calls("git_create_branch")[0]).toEqual({ project: "key-a", name: "feature/y", start: null, switch: true, changes: "bring" }));
  });

  it("checks out a remote branch as a tracking branch", async () => {
    const reply = branches();
    (reply.remote as Record<string, unknown>[]).push({ name: "origin/release", fullRef: "refs/remotes/origin/release", remote: "origin", head: H1, date: "2026-11-30T10:00:00Z" });
    routes({ git_branches: reply });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Branches" }));
    // origin/main has a local main already.
    expect(await screen.findByRole("button", { name: "Check out origin/main" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Check out origin/release" }));
    const question = await screen.findByRole("alertdialog", { name: "Switch to release" });
    expect(calls("git_checkout_remote")).toHaveLength(0);
    fireEvent.click(within(question).getByRole("button", { name: "Stash them" }));
    await waitFor(() => expect(calls("git_checkout_remote")[0]).toEqual({ project: "key-a", remoteRef: "refs/remotes/origin/release", local: "release", changes: "stash" }));
  });

  it("stashes changes, applies by hash and asks before a drop", async () => {
    routes({ git_branches: branches(), git_stash_push: "c".repeat(40) });
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Stashes" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stash changes…" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Stash message" }), { target: { value: "half done" } });
    fireEvent.click(within(screen.getByRole("form", { name: "Stash changes" })).getByRole("button", { name: "Stash" }));
    await waitFor(() => expect(calls("git_stash_push")[0]).toEqual({ project: "key-a", message: "half done", includeUntracked: true }));

    fireEvent.click(await screen.findByRole("button", { name: "Apply WIP before rebase" }));
    await waitFor(() => expect(calls("git_stash_apply")[0]).toEqual({ project: "key-a", hash: H1 }));
    fireEvent.click(screen.getByRole("button", { name: "Drop WIP before rebase" }));
    expect(calls("git_stash_drop")).toHaveLength(0);
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Drop stash" }));
    await waitFor(() => expect(calls("git_stash_drop")[0]).toEqual({ project: "key-a", hash: H1 }));
  });

  it("makes an annotated tag and asks before deleting one", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "Tags" }));
    fireEvent.click(await screen.findByRole("button", { name: "New tag" }));
    fireEvent.change(screen.getByRole("textbox", { name: "New tag: name" }), { target: { value: "v2" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Annotated, with a message" }));
    expect(screen.getByText("An annotated tag needs a message.")).toBeInTheDocument();
    fireEvent.change(screen.getByRole("textbox", { name: "Tag message" }), { target: { value: "Release two" } });
    fireEvent.click(screen.getByRole("button", { name: "Create tag" }));
    await waitFor(() => expect(calls("git_create_tag")[0]).toEqual({ project: "key-a", name: "v2", target: null, message: "Release two" }));

    fireEvent.click(await screen.findByRole("button", { name: "Delete tag v1" }));
    expect(calls("git_delete_tag")).toHaveLength(0);
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete tag" }));
    await waitFor(() => expect(calls("git_delete_tag")[0]).toEqual({ project: "key-a", name: "v1" }));
  });

  it("makes a branch from the History toolbar, starting where the user picks", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    await screen.findByRole("list", { name: "Commits" });
    fireEvent.click(screen.getByRole("button", { name: "New branch" }));
    fireEvent.change(screen.getByRole("textbox", { name: "New branch: name" }), { target: { value: "topic" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Switch to it" }));
    fireEvent.click(screen.getByRole("button", { name: "Create branch" }));
    await waitFor(() => expect(calls("git_create_branch")[0]).toEqual({ project: "key-a", name: "topic", start: null, switch: false, changes: null }));
  });

  it("makes a branch and a tag at a commit from the history", async () => {
    render(<GitArea projectKey="key-a" />);
    fireEvent.click(await screen.findByRole("tab", { name: "History" }));
    const list = await screen.findByRole("list", { name: "Commits" });
    fireEvent.click(within(list).getAllByRole("button")[0]!);
    fireEvent.click(await screen.findByRole("button", { name: "New branch here" }));
    fireEvent.change(screen.getByRole("textbox", { name: "New branch: name" }), { target: { value: "here" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Switch to it" }));
    fireEvent.click(screen.getByRole("button", { name: "Create branch" }));
    await waitFor(() => expect(calls("git_create_branch")[0]).toMatchObject({ name: "here", switch: false, changes: null }));
    expect(String(calls("git_create_branch")[0]?.start)).toMatch(/^[0-9a-f]{40}$/);
  });
});
