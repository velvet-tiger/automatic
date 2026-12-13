import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { SessionSummary } from "../../../../lib/agentSessions";
import SessionsStrip from "./SessionsStrip";

const summary = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
  id,
  agent: "claude",
  project: "key-a",
  folder: "/a",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
  ...over,
});

const NAMES: Record<string, string> = { "key-a": "alpha", "key-b": "beta" };
const projectName = (key: string) => NAMES[key] ?? key;

describe("SessionsStrip", () => {
  it("lists only sessions that need the user or are running, needs-you first", () => {
    render(
      <SessionsStrip
        sessions={[
          summary("Ended"),
          summary("Building", { running: true, activity: "working" }),
          summary("Held", { running: true, activity: "question", onHold: true }),
          summary("Asks", { project: "key-b", running: true, activity: "question" }),
        ]}
        projectName={projectName}
        onOpen={() => {}}
        onShowAll={() => {}}
      />,
    );
    const strip = screen.getByRole("region", { name: "Sessions that need you or are running" });
    const rows = within(strip).getAllByRole("button").filter((b) => !b.textContent?.startsWith("Show all"));
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent("Asks · Question");
    expect(rows[0]).toHaveTextContent("beta");
    expect(rows[1]).toHaveTextContent("Building");
    expect(rows[1]).toHaveTextContent("alpha");
    expect(strip).toHaveTextContent("Needs you · 1");
    expect(strip).toHaveTextContent("Running · 1");
    expect(screen.queryByText("Ended")).toBeNull();
    expect(screen.queryByText("Held")).toBeNull();
  });

  it("opens the session a row names", () => {
    const onOpen = vi.fn();
    const asks = summary("Asks", { running: true, activity: "needsApproval" });
    render(<SessionsStrip sessions={[asks]} projectName={projectName} onOpen={onOpen} onShowAll={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: /Asks/ }));
    expect(onOpen).toHaveBeenCalledWith(asks);
  });

  it("offers Show all with every saved session counted", () => {
    const onShowAll = vi.fn();
    render(
      <SessionsStrip
        sessions={[summary("Ended"), summary("Building", { running: true, activity: "working" })]}
        projectName={projectName}
        onOpen={() => {}}
        onShowAll={onShowAll}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Show all 2 sessions" }));
    expect(onShowAll).toHaveBeenCalled();
  });

  it("shows only the Show all link when sessions are saved but none runs", () => {
    render(<SessionsStrip sessions={[summary("Ended")]} projectName={projectName} onOpen={() => {}} onShowAll={() => {}} />);
    const strip = screen.getByRole("region", { name: "Sessions that need you or are running" });
    expect(strip).toHaveTextContent("No sessions need you or are running");
    expect(within(strip).getAllByRole("button").map((b) => b.textContent)).toEqual(["Show all 1 session"]);
    expect(screen.queryByText("Ended")).toBeNull();
  });

  it("shows nothing when no session is saved", () => {
    const { container } = render(<SessionsStrip sessions={[]} projectName={projectName} onOpen={() => {}} onShowAll={() => {}} />);
    expect(container).toBeEmptyDOMElement();
  });
});
