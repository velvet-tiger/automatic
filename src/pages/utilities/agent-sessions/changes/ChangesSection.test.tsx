/**
 * The Changes section: it lists the session's files with their counts and
 * base, opens one file's diff at a time, reads again when a turn ends, and
 * says plainly when git cannot read the folder or a reply is malformed.
 */
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import ChangesSection from "./ChangesSection";
import {
  baseLine,
  BEFORE_SESSION_TITLE,
  groupFiles,
  parseFileDiff,
  parseSessionChanges,
  splitPath,
  type SessionChanges,
} from "./changes";

const changes: SessionChanges = {
  available: true,
  folder: "/work/app/.automatic/worktrees/fix",
  inWorktree: true,
  baseKind: "forkPoint",
  base: "50a2b9ea",
  mainBranch: "main",
  head: "f3975ab3",
  files: [
    { path: "src/app.ts", kind: "modified", insertions: 3, deletions: 1, committed: true, beforeSession: false },
    { path: "logo.png", kind: "added", insertions: null, deletions: null, committed: false, beforeSession: false },
    { path: "notes.md", kind: "untracked", insertions: 2, deletions: 0, committed: false, beforeSession: false },
  ],
  truncated: false,
  insertions: 5,
  deletions: 1,
};

const appDiff = {
  path: "src/app.ts",
  kind: "modified",
  body: {
    type: "text",
    hunks: [
      {
        header: "@@ -1,2 +1,2 @@",
        lines: [
          { kind: "context", text: "const a = 1;", oldLine: 1, newLine: 1 },
          { kind: "removed", text: "const b = 2;", oldLine: 2, newLine: null },
          { kind: "added", text: "const b = 3;", oldLine: null, newLine: 2 },
        ],
      },
    ],
  },
};

afterEach(() => resetInvokeMock());

describe("ChangesSection", () => {
  it("lists the files with their counts and what they are measured from", async () => {
    mockInvoke({ agent_session_changes: changes });
    render(<ChangesSection sessionId="s1" turnActive={false} />);
    await screen.findByText("app.ts");
    expect(invokeMock).toHaveBeenCalledWith("agent_session_changes", { sessionId: "s1" });
    expect(screen.getByText("Since the branch left main (50a2b9ea)")).toBeTruthy();
    expect(screen.getByText("src/")).toBeTruthy();
    expect(screen.getByText("logo.png")).toBeTruthy();
    expect(screen.getByText("bin")).toBeTruthy();
    expect(screen.getByText("+5")).toBeTruthy();
  });

  it("groups committed and uncommitted files, and tags files from before the session", async () => {
    const withEarlier: SessionChanges = {
      ...changes,
      files: [
        ...changes.files,
        { path: ".gitignore", kind: "modified", insertions: 1, deletions: 0, committed: false, beforeSession: true },
      ],
    };
    mockInvoke({ agent_session_changes: withEarlier });
    render(<ChangesSection sessionId="s1" turnActive={false} />);
    const committed = await screen.findByRole("region", { name: "Committed · f3975ab3" });
    const pending = screen.getByRole("region", { name: "Not committed" });
    expect(within(committed).getByText("app.ts")).toBeTruthy();
    expect(within(committed).queryByText("notes.md")).toBeNull();
    expect(within(pending).getByText("notes.md")).toBeTruthy();
    const tag = within(pending).getByText("before session");
    expect(tag.getAttribute("title")).toBe(BEFORE_SESSION_TITLE);
    expect(screen.getAllByText("before session")).toHaveLength(1);
  });

  it("leaves out an empty group", async () => {
    mockInvoke({ agent_session_changes: { ...changes, files: [changes.files[2]] } });
    render(<ChangesSection sessionId="s1" turnActive={false} />);
    await screen.findByRole("region", { name: "Not committed" });
    expect(screen.queryByText(/^Committed/)).toBeNull();
  });

  it("opens one file's diff and closes it again", async () => {
    mockInvoke({ agent_session_changes: changes, agent_session_file_diff: appDiff });
    render(<ChangesSection sessionId="s1" turnActive={false} />);
    fireEvent.click(await screen.findByTitle("Modified: src/app.ts"));
    const region = await screen.findByRole("region", { name: "Diff of src/app.ts" });
    expect(invokeMock).toHaveBeenCalledWith("agent_session_file_diff", { sessionId: "s1", path: "src/app.ts" });
    expect(within(region).getByText("const b = 3;")).toBeTruthy();
    expect(within(region).getByText("@@ -1,2 +1,2 @@")).toBeTruthy();
    fireEvent.click(screen.getByTitle("Modified: src/app.ts"));
    expect(screen.queryByRole("region", { name: "Diff of src/app.ts" })).toBeNull();
  });

  it("explains a binary file instead of showing a diff", async () => {
    mockInvoke({ agent_session_changes: changes, agent_session_file_diff: { path: "logo.png", kind: "added", body: { type: "binary" } } });
    render(<ChangesSection sessionId="s1" turnActive={false} />);
    fireEvent.click(await screen.findByTitle("Added: logo.png"));
    expect(await screen.findByText("This is a binary file, so no diff is shown.")).toBeTruthy();
  });

  it("reads again when a turn ends", async () => {
    mockInvoke({ agent_session_changes: changes });
    const { rerender } = render(<ChangesSection sessionId="s1" turnActive={true} />);
    await screen.findByText("app.ts");
    const before = invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_changes").length;
    mockInvoke({ agent_session_changes: { ...changes, files: [], insertions: 0, deletions: 0 } });
    rerender(<ChangesSection sessionId="s1" turnActive={false} />);
    await screen.findByText("No files changed.");
    const after = invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_changes").length;
    expect(after).toBe(before + 1);
  });

  it("says when git cannot read the folder, or the read fails", async () => {
    mockInvoke({ agent_session_changes: { ...changes, available: false, files: [] } });
    const { unmount } = render(<ChangesSection sessionId="s1" turnActive={false} />);
    await screen.findByText("This folder is not a git repository, or git is not installed.");
    unmount();

    invokeMock.mockImplementation(() => Promise.reject("git diff failed in /work/app: bad object"));
    render(<ChangesSection sessionId="s2" turnActive={false} />);
    await waitFor(() => expect(screen.getByText(/Could not read the changes: git diff failed/)).toBeTruthy());
  });

  it("notes a list cut short", async () => {
    mockInvoke({ agent_session_changes: { ...changes, truncated: true } });
    render(<ChangesSection sessionId="s1" turnActive={false} />);
    expect(await screen.findByText("Showing the first 3 files. The session changed more.")).toBeTruthy();
  });
});

describe("changes replies", () => {
  it("accepts a well-formed reply and refuses malformed ones", () => {
    expect(parseSessionChanges(changes)).toEqual(changes);
    expect(() => parseSessionChanges(undefined)).toThrow("not an object");
    expect(() => parseSessionChanges({ ...changes, baseKind: "elsewhere" })).toThrow("no known base");
    expect(() => parseSessionChanges({ ...changes, files: [{ path: "a", kind: "renamed" }] })).toThrow("change kind");
    expect(() => parseSessionChanges({ ...changes, insertions: -1 })).toThrow("not a count");
    const { committed: _committed, ...noFlag } = changes.files[0];
    expect(() => parseSessionChanges({ ...changes, files: [noFlag] })).toThrow("committed flag");
    expect(() => parseSessionChanges({ ...changes, files: [{ ...changes.files[0], beforeSession: "yes" }] })).toThrow(
      "before session flag",
    );
    expect(() => parseSessionChanges({ ...changes, head: 3 })).toThrow("head commit");
    expect(parseFileDiff(appDiff).body.type).toBe("text");
    expect(() => parseFileDiff({ ...appDiff, body: { type: "image" } })).toThrow("no known body type");
  });

  it("words each base", () => {
    expect(baseLine({ ...changes, baseKind: "sessionStart", base: "abc" })).toBe("Since the session started (abc)");
    expect(baseLine({ ...changes, baseKind: "head" })).toMatch(/^Uncommitted changes only/);
    expect(baseLine({ ...changes, baseKind: "noCommits", base: null })).toMatch(/^New files only/);
  });

  it("groups files by whether they are committed, in list order", () => {
    expect(groupFiles(changes).map((g) => [g.heading, g.files.map((f) => f.path)])).toEqual([
      ["Committed · f3975ab3", ["src/app.ts"]],
      ["Not committed", ["logo.png", "notes.md"]],
    ]);
    expect(groupFiles({ ...changes, files: [] })).toEqual([]);
  });

  it("splits a path into folder and name", () => {
    expect(splitPath("a/b/c.ts")).toEqual({ folder: "a/b/", name: "c.ts" });
    expect(splitPath("c.ts")).toEqual({ folder: "", name: "c.ts" });
  });
});
