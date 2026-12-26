import type { GitHubStatus, Inbox, ProjectPulls, PullDetail, PullSummary } from "./types";

export const SIGNED_IN: GitHubStatus = { source: "gh", login: "ana", ghInstalled: true, problem: null, rejected: false };

/** No credential at all. */
export const SIGNED_OUT: GitHubStatus = { source: "none", login: null, ghInstalled: true, problem: null, rejected: false };

/** A token is set, but GitHub could not be reached to check it. */
export const OFFLINE: GitHubStatus = {
  source: "gh",
  login: null,
  ghInstalled: true,
  problem: "Could not reach GitHub",
  rejected: false,
};

/** GitHub rejected the token. */
export const REJECTED: GitHubStatus = {
  source: "token",
  login: null,
  ghInstalled: true,
  problem: "GitHub did not accept the token.",
  rejected: true,
};

export const TAG = { key: "k-web", name: "Web", repository: null, readOnly: false, owner: "acme" };

export function summary(number: number, title: string): PullSummary {
  return {
    number,
    title,
    url: `https://github.com/acme/web/pull/${number}`,
    repo: "acme/web",
    author: null,
    isDraft: false,
    createdAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    reviewDecision: null,
    mergeable: "MERGEABLE",
    checks: null,
    additions: 1,
    deletions: 0,
    headRef: "feature",
    baseRef: "main",
    isCrossRepository: false,
    labels: [],
    reasons: ["reviewRequested"],
    projects: [TAG],
  };
}

export function inbox(...pulls: PullSummary[]): Inbox {
  return { login: "ana", pulls, truncated: false, projects: [TAG] };
}

/** A project's own list. Its rows carry no reasons, as GitHub's do. */
export function projectPulls(...pulls: PullSummary[]): ProjectPulls {
  return {
    login: "ana",
    pulls: pulls.map((pull) => ({ ...pull, reasons: [] })),
    truncated: false,
    unreadable: [],
    unreadableFolders: [],
    repositoryCount: 1,
    skippedCount: 0,
  };
}

export function detail(number: number, title: string): PullDetail {
  return {
    number,
    title,
    url: `https://github.com/acme/web/pull/${number}`,
    repo: "acme/web",
    state: "OPEN",
    body: "",
    author: null,
    isDraft: false,
    createdAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    reviewDecision: null,
    mergeable: "MERGEABLE",
    checksState: null,
    checks: [],
    checksTruncated: false,
    reviews: [],
    additions: 1,
    deletions: 0,
    changedFiles: 1,
    headRef: "feature",
    baseRef: "main",
    isCrossRepository: false,
    headRefOid: String(number).repeat(40).slice(0, 40),
    labels: [],
    viewerCanUpdate: true,
    viewerDidAuthor: false,
    viewerCanMerge: true,
    mergeMethods: ["squash"],
    projects: [TAG],
  };
}

/** A promise with its resolve function, for responses the test releases. */
export function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void; reject: (e: unknown) => void } {
  let resolve!: (value: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}
