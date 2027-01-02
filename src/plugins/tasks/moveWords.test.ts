import { describe, expect, it } from "vitest";
import reasonsSource from "../../../src-tauri/src/core/tasks/status_rules.rs?raw";
import { link, moveOffer, shownMove, STATUS_NAMES } from "./fixtures";
import { boxLabel, failedWords, moveResult, offerLine, reasonWords, unconfirmedWords, untickedWords } from "./moveWords";

const LATER = "the reason is from a newer version of Automatic";

/** The codes the engine can send, from its own source. */
function engineReasons(): string[] {
  const body = reasonsSource.split("pub enum MoveReason {")[1]!.split("\n}")[0]!;
  return [...body.matchAll(/^ {4}([A-Z][A-Za-z]+),$/gm)].map(([, name]) => name![0]!.toLowerCase() + name!.slice(1));
}

describe("the words for a change", () => {
  it("has its own words for every reason of the engine", () => {
    const reasons = engineReasons();
    expect(reasons).toContain("nothingToMerge");
    expect(reasons.length).toBeGreaterThan(20);
    expect(reasons.filter((reason) => reason !== "unknown" && reasonWords(reason) === LATER)).toEqual([]);
    expect(reasonWords("nothingToMerge")).toBe("there were no commits to merge when you pressed the button");
    for (const other of ["unknown", "toString", undefined, 7]) expect(reasonWords(other)).toBe(LATER);
  });

  it("says for each kind of change what did happen before what did not", () => {
    const why = reasonWords("unreachable");
    expect(failedWords("merge", "A-1", why)).toBe("The work is merged, but A-1 was not updated: Linear could not be reached.");
    expect(failedWords("start", "A-1", why)).toBe("The session started, but A-1 was not updated: Linear could not be reached.");
    expect(failedWords("pullRequest", "A-1", why)).toBe("The pull request is open, but A-1 was not updated: Linear could not be reached.");
    expect(failedWords("hand", "A-1", why)).toBe("A-1 was not updated: Linear could not be reached.");
    expect(unconfirmedWords("merge", "A-1", "Done")).toBe("The work is merged. Automatic could not confirm that A-1 moved to Done.");
    expect(unconfirmedWords("start", "A-1", "Doing")).toBe("The session started. Automatic could not confirm that A-1 moved to Doing.");
    expect(unconfirmedWords("pullRequest", "A-1", "Review")).toBe("The pull request is open. Automatic could not confirm that A-1 moved to Review.");
    expect(unconfirmedWords("hand", "A-1", "Done")).toBe("Automatic could not confirm that A-1 moved to Done.");
  });

  it("calls a press waiting only while it counts", () => {
    expect(moveResult(shownMove({ step: "pressed", isWaiting: true }))).toMatchObject({ tone: "busy", text: `SHOP-142 moves to ${STATUS_NAMES.done} once the agent has merged.` });
    expect(moveResult(shownMove({ step: "pressed" }))?.text).toBe("That merge request no longer counts, so SHOP-142 was not moved.");
  });

  it("takes a change that was sent and can be tried again for an unconfirmed one", () => {
    expect(moveResult(shownMove({ step: "sending" }))?.tone).toBe("busy");
    expect(moveResult(shownMove({ step: "sending", canRetry: true }))?.text).toMatch(/could not confirm/);
    expect(moveResult(shownMove({ step: "skipped", reason: "nothingToMerge", link: link("A-1") }))?.text).toBe(
      "A-1 was not moved: there were no commits to merge when you pressed the button.",
    );
  });

  it("names the status in a box, and why it starts unticked", () => {
    expect(boxLabel("merge", "A-1", "Done")).toBe("Also move A-1 to Done after the merge");
    expect(boxLabel("start", "A-1", "Doing")).toBe("Move to Doing when the session starts");
    expect(untickedWords(moveOffer({ ticked: false, reason: "otherSessionOpen" }))).toBe("Not ticked: another session has work that is not merged");
    expect(untickedWords(moveOffer())).toBeNull();
  });

  it("says in place of a box what Always does, and nothing for Never or a task that is there", () => {
    const always = moveOffer({ show: false, mode: "always", moveTask: null });
    expect(offerLine(always, "merge", "A-1")).toBe(`A-1 moves to ${STATUS_NAMES.done} after the merge`);
    expect(offerLine(always, "start", "A-1")).toBe(`A-1 moves to ${STATUS_NAMES.done} when the session starts`);
    expect(offerLine({ ...always, reason: "ownWorkLeft" }, "merge", "A-1")).toMatch(/once all of this session's work is merged$/);
    expect(offerLine({ ...always, reason: "otherSessionOpen" }, "merge", "A-1")).toBe(`A-1 stays ${STATUS_NAMES.started}: another session has work that is not merged`);
    for (const reason of ["alreadyThere", "notForward", "taskClosed"]) expect(offerLine({ ...always, reason }, "merge", "A-1")).toBeNull();
    expect(offerLine({ ...always, mode: "never" }, "merge", "A-1")).toBeNull();
  });
});
