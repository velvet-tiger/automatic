/** Replies as the `git_*` commands send them, for the Git area's tests. */

export const H1 = "1".repeat(40);
export const H2 = "2".repeat(40);
export const H3 = "3".repeat(40);
export const H4 = "4".repeat(40);

export function statusReply(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    root: "/repo",
    branch: "main",
    head: H1,
    upstream: "origin/main",
    upstreamGone: false,
    ahead: 2,
    behind: 3,
    staged: [{ path: "src/new.rs", origPath: null, kind: "added" }],
    unstaged: [{ path: "src/lib.rs", origPath: null, kind: "modified" }],
    untracked: [{ path: "notes.txt", origPath: null, kind: "untracked" }],
    conflicted: [],
    truncated: false,
    operation: null,
    lastFetchSecs: null,
    upstreamSameName: true,
    pushRemote: "origin",
    pushBlock: null,
    ...over,
  };
}

export function branchesReply(): Record<string, unknown> {
  return {
    local: [
      {
        name: "main",
        fullRef: "refs/heads/main",
        head: H1,
        date: "2026-12-01T10:00:00Z",
        upstream: "origin/main",
        upstreamGone: false,
        ahead: 2,
        behind: 3,
        current: true,
        merged: true,
        worktree: null,
        sessionWorktree: false,
      },
      {
        name: "session/1",
        fullRef: "refs/heads/session/1",
        head: H2,
        date: "2026-12-01T09:00:00Z",
        upstream: null,
        upstreamGone: false,
        ahead: null,
        behind: null,
        current: false,
        merged: false,
        worktree: "/repo/.automatic/worktrees/session-1",
        sessionWorktree: true,
      },
    ],
    remote: [{ name: "origin/main", fullRef: "refs/remotes/origin/main", remote: "origin", head: H3, date: "2026-11-30T10:00:00Z" }],
    current: "main",
    mainBranch: "main",
    worktreesUnavailable: null,
  };
}

export function commitReply(hash: string, parents: string[], subject: string, refs: unknown[] = []): Record<string, unknown> {
  return { hash, parents, author: "Sam", timestamp: "2026-12-01T10:00:00Z", subject, refs };
}

export function logReply(): Record<string, unknown> {
  return {
    commits: [
      commitReply(H2, [H1], "feat: session work", [{ kind: "branch", name: "session/1", fullRef: "refs/heads/session/1", head: false }]),
      commitReply(H1, [H3, H4], "Merge branch 'x'", [{ kind: "branch", name: "main", fullRef: "refs/heads/main", head: true }]),
      commitReply(H4, [H3], "fix: x"),
      commitReply(H3, [], "first", [{ kind: "tag", name: "v1", fullRef: "refs/tags/v1", head: false }]),
    ],
    hasMore: false,
    capped: false,
  };
}

export function detailReply(hash: string): Record<string, unknown> {
  return {
    hash,
    parents: [H3, H4],
    author: "Sam",
    authorEmail: "sam@example.com",
    authorDate: "2026-12-01T10:00:00Z",
    committer: "Sam",
    commitDate: "2026-12-01T10:00:00Z",
    message: "Merge branch 'x'\n\nBrings in x.",
    files: [{ path: "src/x.rs", kind: "modified" }],
    filesTruncated: false,
  };
}

export const textDiff = {
  path: "src/lib.rs",
  body: { type: "text", hunks: [{ header: "@@ -1 +1 @@", lines: [{ kind: "added", text: "new line", oldLine: null, newLine: 1 }] }] },
};

/** A `git_trust` reply. Untrusted by default, with one risky setting and one hook. */
export function trustReply(
  over: { trusted?: boolean; changed?: boolean; checkChanged?: boolean; folderTrusted?: boolean; untrustable?: string | null; submoduleItem?: boolean; localRemote?: boolean } = {},
): Record<string, unknown> {
  return {
    trusted: over.trusted ?? false,
    changed: over.changed ?? false,
    checkChanged: over.checkChanged ?? false,
    folder: { folder: "/repo", trusted: over.folderTrusted ?? false, settings: [], fingerprint: "folder-fp" },
    git: {
      items: [
        { kind: "setting", name: "core.sshcommand", detail: "ssh -i key", submodule: null, risky: true },
        { kind: "hook", name: "pre-commit", detail: "/repo/.git/hooks/pre-commit", submodule: null, risky: true },
        ...(over.submoduleItem === true ? [{ kind: "setting", name: "core.fsmonitor", detail: "watch", submodule: "lib", risky: true }] : []),
        { kind: "setting", name: "pull.ff", detail: "only", submodule: null, risky: false },
      ],
      localRemotes: over.localRemote === true ? [{ name: "origin", path: "./.cache/up.git" }] : [],
      hooksTruncated: false,
      untrustable: over.untrustable ?? null,
      hooksPath: "/repo/.git/hooks",
      submodules: over.submoduleItem === true ? 1 : 0,
      fingerprint: "git-fp",
    },
  };
}
