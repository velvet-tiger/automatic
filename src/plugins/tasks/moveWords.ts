/**
 * The words for a change of a task's status: a tick box, what came of a
 * change, and why there was none. Pure. Status names come from the tracker,
 * so a screen shows every one of these as plain text.
 */

import type { TaskMoveTrigger } from "../../lib/agentSessions";
import type { MoveOffer, ShownMove } from "./types";

/** By the codes of `MoveReason` in `core/tasks/status_rules.rs`. Each one ends a sentence. */
const REASONS: Readonly<Record<string, string>> = {
  pluginOff: "the Tasks plugin is off",
  never: "this project never updates statuses",
  noChange: "no status is chosen for this step",
  settingsChanged: "the task settings or the link changed",
  targetGone: "the chosen status is not in this team any more",
  targetNotAllowed: "Automatic cannot move a task to the chosen status",
  alreadyThere: "it already has that status",
  notForward: "it is already at or past that status",
  taskClosed: "it is already done or canceled",
  taskArchived: "it is archived in Linear",
  unknownStatus: "this version does not know its current status",
  statusChanged: "its status changed in the meantime",
  otherSessionOpen: "another session has work that is not merged",
  ownWorkLeft: "this session still has work that is not committed or merged",
  nothingToMerge: "there were no commits to merge when you pressed the button",
  workUnread: "Automatic could not read the work in git",
  keyRefused: "Linear did not accept the API key",
  noAccess: "the API key may not change this task",
  accountUnusable: "the Linear account is missing or damaged",
  secretStore: "the API key could not be read from the system's secret store",
  rateLimited: "Linear is refusing requests for now",
  unreachable: "Linear could not be reached",
  timedOut: "Linear took too long to answer",
  notFound: "the task is gone, or the key cannot see it",
  badReply: "Linear's answer could not be read",
  failed: "Automatic could not check or save the change",
};

/** Why a status was not changed, for the end of a sentence. A code of a later version has words too. */
export function reasonWords(reason: unknown): string {
  const known = typeof reason === "string" && Object.prototype.hasOwnProperty.call(REASONS, reason) ? REASONS[reason] : undefined;
  return known ?? "the reason is from a newer version of Automatic";
}

/** What changes a status: one of the events, or the user by hand. */
export type ChangedBy = TaskMoveTrigger | "hand";

/** What is true of the event whatever came of the change. Empty for one that says nothing by itself. */
const HAPPENED: Readonly<Record<ChangedBy, string>> = {
  merge: "The work is merged",
  start: "The session started",
  pullRequest: "The pull request is open",
  hand: "",
  unknown: "",
};

/** A change that failed. `why` ends the sentence. */
export function failedWords(by: ChangedBy, key: string, why: string): string {
  const happened = HAPPENED[by];
  return happened === "" ? `${key} was not updated: ${why}.` : `${happened}, but ${key} was not updated: ${why}.`;
}

/** A change that was sent, where nothing says whether it arrived. */
export function unconfirmedWords(by: ChangedBy, key: string, to: string | undefined): string {
  const happened = HAPPENED[by];
  const doubt = `Automatic could not confirm that ${key} moved${to === undefined ? "" : ` to ${to}`}.`;
  return happened === "" ? doubt : `${happened}. ${doubt}`;
}

/** The status is not the one the user saw, so nothing was changed. */
export function changedMeanwhileWords(key: string, now: string): string {
  return `${key} is now ${now} in Linear, so it was not changed.`;
}

export function movedWords(key: string, from: string | undefined, to: string | undefined): string {
  return `${key} moved${from === undefined ? "" : ` from ${from}`}${to === undefined ? "" : ` to ${to}`}.`;
}

/** What came of a change: what to say, and whether it is good news. */
export interface MoveResult {
  text: string;
  tone: "done" | "busy" | "problem" | "info";
}

/** What a session says of a change of its task, or null for a step that says nothing. */
export function moveResult(move: ShownMove): MoveResult | null {
  const { key } = move.link;
  const [from, to] = [move.from?.name, move.to?.name];
  const problem = (text: string): MoveResult => ({ text, tone: "problem" });
  switch (move.step) {
    case "pressed":
      if (!move.isWaiting) return { text: `That merge request no longer counts, so ${key} was not moved.`, tone: "info" };
      return { text: `${key} moves${to === undefined ? "" : ` to ${to}`} once the agent has merged.`, tone: "busy" };
    case "sending":
      return move.canRetry ? problem(unconfirmedWords(move.trigger, key, to)) : { text: `Moving ${key}${to === undefined ? "" : ` to ${to}`}…`, tone: "busy" };
    case "done":
      return { text: movedWords(key, from, to), tone: "done" };
    case "alreadyThere":
      return { text: to === undefined ? `${key} already had that status.` : `${key} was already ${to}.`, tone: "info" };
    case "skipped":
      if (move.reason === "statusChanged" && from !== undefined) return { text: changedMeanwhileWords(key, from), tone: "info" };
      return { text: `${key} was not moved: ${reasonWords(move.reason)}.`, tone: "info" };
    case "failed":
      return problem(failedWords(move.trigger, key, reasonWords(move.reason)));
    case "unconfirmed":
      return problem(unconfirmedWords(move.trigger, key, to));
    case "undoing":
      return move.canUndo ? problem(`Automatic could not confirm that ${key} moved back${from === undefined ? "" : ` to ${from}`}.`) : { text: `Moving ${key} back…`, tone: "busy" };
    case "undone":
      return { text: `${key} is back in ${from ?? "its earlier status"}.`, tone: "done" };
    case "undoFailed":
      return problem(`${key} was not moved back: ${reasonWords(move.reason)}.`);
    case "offered":
    case "declined":
    case "withdrawn":
    case "unknown":
      return null;
  }
}

/** The label of a tick box. */
export function boxLabel(trigger: "start" | "merge", key: string, to: string): string {
  return trigger === "merge" ? `Also move ${key} to ${to} after the merge` : `Move to ${to} when the session starts`;
}

/** Why a box starts unticked, or null when it starts ticked. */
export function untickedWords(offer: MoveOffer): string | null {
  return offer.ticked || offer.reason === null ? null : `Not ticked: ${reasonWords(offer.reason)}`;
}

/** Reasons that need no words: the task is where it should be, or further. */
const SETTLED: ReadonlySet<string> = new Set(["alreadyThere", "notForward", "taskClosed"]);

/** What to say in place of a box: what the project always does, or what is wrong with its settings. Null says nothing. */
export function offerLine(offer: MoveOffer, trigger: "start" | "merge", key: string): string | null {
  const { mode, to, from, reason, show } = offer;
  if (show || mode === "never" || (reason !== null && SETTLED.has(reason))) return null;
  if (reason !== null) {
    // The merge itself can settle this, so it is no reason to say that the task stays.
    if (reason === "ownWorkLeft" && to !== null) return `${key} moves to ${to.name} once all of this session's work is merged`;
    return `${key} stays ${from.name}: ${reasonWords(reason)}`;
  }
  if (mode !== "always" || to === null) return null;
  return trigger === "merge" ? `${key} moves to ${to.name} after the merge` : `${key} moves to ${to.name} when the session starts`;
}
