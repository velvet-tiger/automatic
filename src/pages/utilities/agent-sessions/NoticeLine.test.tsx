import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import NoticeLine from "./NoticeLine";
import { applyEvent, EMPTY_SESSION, noticeLayout, type NoticeEntry, type NoticeTopic } from "../../../lib/agentSessions";

function lastNotice(event: Parameters<typeof applyEvent>[1]): NoticeEntry {
  const entries = applyEvent(EMPTY_SESSION, event).entries;
  const entry = entries[entries.length - 1];
  if (entry?.kind !== "notice") throw new Error("expected a notice");
  return entry;
}

describe("noticeLayout", () => {
  it("draws results of the work and problems as cards, and changes to the session as dividers", () => {
    const cards: NoticeTopic[] = ["git", "gitStopped", "worktree", "problem", "sessionStarted"];
    const dividers: NoticeTopic[] = [
      "permission",
      "model",
      "agent",
      "project",
      "workType",
      "server",
      "stopped",
      "resumed",
      "ended",
      "compacted",
      "retry",
      "orchestrator",
      "sessionDeclined",
    ];
    expect(cards.map(noticeLayout)).toEqual(cards.map(() => "card"));
    expect(dividers.map(noticeLayout)).toEqual(dividers.map(() => "divider"));
  });
});

describe("NoticeLine", () => {
  it("shows a merge as a card with the branches and hash as chips", () => {
    render(
      <NoticeLine entry={lastNotice({ type: "gitActed", action: "merge", branch: "session/x", into: "main", commit: "c13f579a00000000" })} />,
    );
    const card = screen.getByRole("note", { name: "Merged session/x into main · c13f579" });
    expect(card).toHaveTextContent("Merged");
    expect(screen.getByText("session/x")).toBeInTheDocument();
    expect(screen.getByText("main")).toBeInTheDocument();
    expect(screen.getByText("c13f579")).toBeInTheDocument();
  });

  it("names the branch of a commit, and says when the last commit changed", () => {
    const { unmount } = render(
      <NoticeLine entry={lastNotice({ type: "gitActed", action: "commit", branch: "session/x", commit: "0123456789abcdef" })} />,
    );
    expect(screen.getByRole("note", { name: "Committed on session/x · 0123456" })).toHaveTextContent("Committedon session/x0123456");
    unmount();
    render(<NoticeLine entry={lastNotice({ type: "gitActed", action: "amend", branch: null, commit: "fedcba9876543210" })} />);
    expect(screen.getByRole("note", { name: "Changed the last commit · fedcba9" })).toHaveTextContent("AmendedChanged the last commitfedcba9");
  });

  it("shows a push with its remote and no hash, and a merge's note", () => {
    const { unmount } = render(
      <NoticeLine entry={lastNotice({ type: "gitActed", action: "push", branch: "session/x", into: "origin", commit: null })} />,
    );
    expect(screen.getByRole("note", { name: "Pushed session/x to origin" })).toHaveTextContent("Pushedsession/x to origin");
    unmount();
    render(
      <NoticeLine
        entry={lastNotice({ type: "gitActed", action: "merge", branch: "session/x", into: "main", commit: "c13f579a00000000", note: "Undo cannot reverse it." })}
      />,
    );
    expect(screen.getByText("Undo cannot reverse it.")).toBeInTheDocument();
  });

  it("shows a git action that did not finish as a card with its result", () => {
    render(<NoticeLine entry={lastNotice({ type: "gitStopped", action: "merge", reason: "nothingToDo", branch: "session/x", into: "main" })} />);
    expect(screen.getByRole("note")).toHaveTextContent("Not mergedThe merge of session/x into main had nothing to bring in. Nothing changed.");
  });

  it("shows a problem as a card with its whole text", () => {
    render(<NoticeLine entry={lastNotice({ type: "error", message: "API Error: overloaded" })} />);
    expect(screen.getByRole("note")).toHaveTextContent("ErrorAPI Error: overloaded");
  });

  it("shows a note about the launch as a card that is not an error", () => {
    render(<NoticeLine entry={lastNotice({ type: "launchNotice", message: "No session tools." })} />);
    expect(screen.getByRole("note")).toHaveTextContent("NoteNo session tools.");
  });

  it("shows a change to the session as a divider with its text", () => {
    render(<NoticeLine entry={lastNotice({ type: "resumed" })} />);
    expect(screen.getByRole("note")).toHaveTextContent("Resumed this session.");
    expect(screen.getByText("Resumed this session.")).toBeInTheDocument();
  });
});
