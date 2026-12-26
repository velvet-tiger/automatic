/**
 * Mirrors of the types in `src-tauri/src/core/github/types.rs`, and the
 * commands that return them.
 */
import { invoke } from "@tauri-apps/api/core";
import type { SessionWorktree } from "../../lib/agentSessions";

export type CredentialSource = "gh" | "token" | "none";

export interface GitHubStatus {
  source: CredentialSource;
  login: string | null;
  ghInstalled: boolean;
  /** Why the token in use does not work. */
  problem: string | null;
  /**
   * GitHub rejected the token (HTTP 401), so the sign-in is gone. False
   * when the check failed for another reason, such as no network.
   */
  rejected: boolean;
}

/**
 * Whether `status` shows the sign-in is gone: no credential at all, or a
 * token GitHub rejected. A check that failed for another reason, such as
 * no network, is not, so the stored list stays.
 */
export function signInGone(status: GitHubStatus): boolean {
  return status.source === "none" || status.rejected;
}

export type InboxReason = "reviewRequested" | "authored" | "assigned" | "mentioned";

export interface ProjectTag {
  /** local_key, or the name before a key exists. */
  key: string;
  name: string;
  /** The repository folder inside the project, when the project holds several. */
  repository: string | null;
  readOnly: boolean;
  /** The GitHub owner (organisation or user) of the repository. */
  owner: string;
}

export interface Actor {
  login: string;
  avatarUrl: string | null;
}

export interface Label {
  name: string;
  color: string;
}

export type ReviewDecision = "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | "UNKNOWN";
export type Mergeable = "MERGEABLE" | "CONFLICTING" | "UNKNOWN";
export type ChecksState = "SUCCESS" | "FAILURE" | "ERROR" | "PENDING" | "EXPECTED" | "UNKNOWN";
export type PullState = "OPEN" | "CLOSED" | "MERGED" | "UNKNOWN";
export type MergeMethod = "merge" | "squash" | "rebase";
export type ReviewEvent = "APPROVE" | "REQUEST_CHANGES" | "COMMENT";
export type CheckOutcome = "success" | "failure" | "pending" | "neutral" | "skipped";

export interface PullSummary {
  number: number;
  title: string;
  url: string;
  /** owner/name */
  repo: string;
  author: Actor | null;
  isDraft: boolean;
  createdAt: string;
  updatedAt: string;
  reviewDecision: ReviewDecision | null;
  mergeable: Mergeable;
  checks: ChecksState | null;
  additions: number;
  deletions: number;
  headRef: string;
  baseRef: string;
  /**
   * The head branch is in another repository, such as a fork. Its name is
   * then not one of this repository's branches, so it never identifies a session.
   */
  isCrossRepository: boolean;
  labels: Label[];
  reasons: InboxReason[];
  projects: ProjectTag[];
}

export interface Inbox {
  /** The GitHub login of the account the list was fetched as. */
  login: string;
  pulls: PullSummary[];
  truncated: boolean;
  projects: ProjectTag[];
}

/** Every open pull request in one project's github.com repositories. */
export interface ProjectPulls {
  /** The GitHub login of the account the list was fetched as. */
  login: string;
  /** Newest update first, with empty `reasons`. */
  pulls: PullSummary[];
  /** A repository has more open pull requests than were read. */
  truncated: boolean;
  /** The repositories GitHub could not read for the user, as `owner/name`. */
  unreadable: string[];
  /** Folder names of repositories whose `origin` could not be read, so which repository each is stays unknown. */
  unreadableFolders: string[];
  /** How many github.com repositories the project holds. */
  repositoryCount: number;
  /** How many of those were left out, as the project holds more than one load reads. */
  skippedCount: number;
}

export interface CheckItem {
  name: string;
  outcome: CheckOutcome;
  description: string | null;
  url: string | null;
}

export interface ReviewItem {
  author: Actor | null;
  state: string;
  body: string;
  submittedAt: string | null;
}

export interface PullDetail {
  number: number;
  title: string;
  url: string;
  repo: string;
  state: PullState;
  body: string;
  author: Actor | null;
  isDraft: boolean;
  createdAt: string;
  updatedAt: string;
  reviewDecision: ReviewDecision | null;
  mergeable: Mergeable;
  checksState: ChecksState | null;
  checks: CheckItem[];
  checksTruncated: boolean;
  reviews: ReviewItem[];
  additions: number;
  deletions: number;
  changedFiles: number;
  headRef: string;
  baseRef: string;
  headRefOid: string;
  /**
   * The head branch is in another repository, such as a fork. A push to
   * `origin` cannot update it, and its name is not one of this repository's
   * branches, so it never identifies a session.
   */
  isCrossRepository: boolean;
  labels: Label[];
  viewerCanUpdate: boolean;
  viewerDidAuthor: boolean;
  /** Write access or more, so GitHub lets the viewer merge. */
  viewerCanMerge: boolean;
  mergeMethods: MergeMethod[];
  projects: ProjectTag[];
}

export interface PullFile {
  filename: string;
  previousFilename: string | null;
  status: string;
  additions: number;
  deletions: number;
  patch: string | null;
}

export interface PullFiles {
  files: PullFile[];
  truncated: boolean;
}

export interface MergeOutcome {
  merged: boolean;
  message: string;
}

/** `owner` and `repo` from `owner/name`. */
export function splitRepo(repo: string): { owner: string; repo: string } {
  const [owner = "", name = ""] = repo.split("/");
  return { owner, repo: name };
}

export const getStatus = (recheck = false) => invoke<GitHubStatus>("github_status", { recheck });
export const saveToken = (token: string) => invoke<GitHubStatus>("github_save_token", { token });
export const clearToken = () => invoke<GitHubStatus>("github_clear_token");
export const loadInbox = () => invoke<Inbox>("github_inbox");
/** `project` is the project's key, as in [`ProjectTag`]. */
export const loadProjectPulls = (project: string) => invoke<ProjectPulls>("github_project_pulls", { project });

export const loadDetail = (repo: string, number: number) =>
  invoke<PullDetail>("github_pull_detail", { ...splitRepo(repo), number });

export const loadFiles = (repo: string, number: number) =>
  invoke<PullFiles>("github_pull_files", { ...splitRepo(repo), number });

export const submitReview = (repo: string, number: number, event: ReviewEvent, body: string, headOid: string) =>
  invoke<void>("github_submit_review", { ...splitRepo(repo), number, event, body, headOid });

export const mergePull = (repo: string, number: number, method: MergeMethod, headOid: string) =>
  invoke<MergeOutcome>("github_merge_pull", { ...splitRepo(repo), number, method, headOid });

/**
 * Why an agent works on a pull request: to review it, or to fix its
 * conflicts with the base branch. Each has its own worktree, branch and refs.
 */
export type PullPurpose = "review" | "fix";

/** A worktree holding the pull request's head, for an agent to review it or fix its conflicts. */
export const createReviewWorktree = (tag: ProjectTag, pull: PullDetail, purpose: PullPurpose) =>
  invoke<SessionWorktree>("agent_session_create_review_worktree", {
    project: tag.key,
    repository: tag.repository,
    ...splitRepo(pull.repo),
    number: pull.number,
    headOid: pull.headRefOid,
    baseRef: pull.baseRef,
    purpose,
  });
