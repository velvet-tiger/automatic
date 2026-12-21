/**
 * Shape checks for pull request data read back from localStorage.
 *
 * A stored value may come from an older build or a damaged file, and one
 * bad element would break a page on every start, so every field a page
 * reads is checked before the value is used.
 */

import type { CheckOutcome, Inbox, PullDetail } from "./types";

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isStringOrNull(value: unknown): boolean {
  return value === null || typeof value === "string";
}

function isActor(value: unknown): boolean {
  return isRecord(value) && typeof value.login === "string" && isStringOrNull(value.avatarUrl);
}

function isActorOrNull(value: unknown): boolean {
  return value === null || isActor(value);
}

function isLabel(value: unknown): boolean {
  return isRecord(value) && typeof value.name === "string" && typeof value.color === "string";
}

function isProjectTag(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.key === "string" &&
    typeof value.name === "string" &&
    isStringOrNull(value.repository) &&
    typeof value.readOnly === "boolean" &&
    typeof value.owner === "string"
  );
}

function isArrayOf(value: unknown, check: (item: unknown) => boolean): boolean {
  return Array.isArray(value) && value.every(check);
}

/** Whether `value` has every field the list reads from a pull request summary. */
function isPullSummary(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.number === "number" &&
    typeof value.title === "string" &&
    typeof value.url === "string" &&
    typeof value.repo === "string" &&
    typeof value.updatedAt === "string" &&
    typeof value.isDraft === "boolean" &&
    typeof value.headRef === "string" &&
    typeof value.isCrossRepository === "boolean" &&
    isActorOrNull(value.author) &&
    isStringOrNull(value.reviewDecision) &&
    isStringOrNull(value.checks) &&
    isArrayOf(value.reasons, (r) => typeof r === "string") &&
    isArrayOf(value.projects, isProjectTag) &&
    isArrayOf(value.labels, isLabel)
  );
}

/** Whether `value` is a stored pull request list. */
export function isInbox(value: unknown): value is Inbox {
  return (
    isRecord(value) &&
    typeof value.login === "string" &&
    isArrayOf(value.pulls, isPullSummary) &&
    isArrayOf(value.projects, isProjectTag) &&
    typeof value.truncated === "boolean"
  );
}

/** The outcomes the page has an icon for. Any other would break it. */
const CHECK_OUTCOMES: readonly unknown[] = ["success", "failure", "pending", "neutral", "skipped"] satisfies CheckOutcome[];

function isCheckItem(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.name === "string" &&
    CHECK_OUTCOMES.includes(value.outcome) &&
    isStringOrNull(value.description) &&
    isStringOrNull(value.url)
  );
}

function isReviewItem(value: unknown): boolean {
  return (
    isRecord(value) &&
    isActorOrNull(value.author) &&
    typeof value.state === "string" &&
    typeof value.body === "string" &&
    isStringOrNull(value.submittedAt)
  );
}

/** Whether `value` has every field the pull request page reads from a detail. */
export function isPullDetail(value: unknown): value is PullDetail {
  return (
    isRecord(value) &&
    typeof value.number === "number" &&
    typeof value.title === "string" &&
    typeof value.url === "string" &&
    typeof value.repo === "string" &&
    typeof value.state === "string" &&
    typeof value.body === "string" &&
    isActorOrNull(value.author) &&
    typeof value.isDraft === "boolean" &&
    typeof value.updatedAt === "string" &&
    isStringOrNull(value.reviewDecision) &&
    typeof value.mergeable === "string" &&
    isStringOrNull(value.checksState) &&
    isArrayOf(value.checks, isCheckItem) &&
    typeof value.checksTruncated === "boolean" &&
    isArrayOf(value.reviews, isReviewItem) &&
    typeof value.changedFiles === "number" &&
    typeof value.headRef === "string" &&
    typeof value.baseRef === "string" &&
    typeof value.headRefOid === "string" &&
    typeof value.isCrossRepository === "boolean" &&
    isArrayOf(value.labels, isLabel) &&
    typeof value.viewerDidAuthor === "boolean" &&
    typeof value.viewerCanMerge === "boolean" &&
    isArrayOf(value.mergeMethods, (m) => typeof m === "string") &&
    isArrayOf(value.projects, isProjectTag)
  );
}
