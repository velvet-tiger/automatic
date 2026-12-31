import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import type { SessionCounts } from "../../../../lib/agentSessions";
import type { Project, ProjectSummary } from "../types";
import { ProjectsOverview } from "./ProjectsOverview";

const SUMMARIES = [
  { local_key: "key-a", id: "id-a", name: "alpha", directory: "/a" },
  { local_key: "key-b", id: "id-b", name: "beta", directory: "/b" },
] as ProjectSummary[];

const DETAILS = new Map<string, Project>([
  ["key-a", { name: "alpha", directory: "/a", agents: ["claude"] } as Project],
  ["key-b", { name: "beta", directory: "/b", agents: ["claude"] } as Project],
]);

function renderOverview(
  sessionCounts: Map<string, SessionCounts>,
  onShowSessions: ((key: string) => void) | undefined,
  onSelect = vi.fn(),
) {
  render(
    <ProjectsOverview
      projects={["key-a", "key-b"]}
      summaries={SUMMARIES}
      projectsLoading={false}
      projectDetails={DETAILS}
      driftByProject={{}}
      onSelect={onSelect}
      onCreate={() => {}}
      sessionCounts={sessionCounts}
      onShowSessions={onShowSessions}
    />,
  );
  return onSelect;
}

describe("ProjectsOverview session status on cards", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ list_groups: [] });
  });

  it("shows each running state with sessions, most urgent first", () => {
    renderOverview(new Map([["key-a", { needsYou: 1, working: 2, waiting: 0, onOthers: 0, total: 4 }]]), vi.fn());
    const status = screen.getByTestId("project-session-status");
    expect(status).toHaveTextContent("● 1 needs you · ● 2 working");
    expect(status).not.toHaveTextContent("waiting");
    expect(within(status).getAllByText("●").map((dot) => dot.dataset.sessionState)).toEqual(["needsYou", "working"]);
  });

  it("counts sessions that wait for the user apart from those that wait on others", () => {
    renderOverview(new Map([["key-a", { needsYou: 0, working: 0, waiting: 1, onOthers: 3, total: 4 }]]), vi.fn());
    expect(screen.getByTestId("project-session-status")).toHaveTextContent("● 1 waiting for you · ● 3 waiting on others");
  });

  it("says no sessions are running when a project only has ended ones", () => {
    renderOverview(new Map([["key-a", { needsYou: 0, working: 0, waiting: 0, onOthers: 0, total: 2 }]]), vi.fn());
    expect(screen.getByTestId("project-session-status")).toHaveTextContent("No sessions running");
  });

  it("opens the project's sessions without opening the project", () => {
    const onShow = vi.fn();
    const onSelect = renderOverview(new Map([["key-a", { needsYou: 0, working: 1, waiting: 0, onOthers: 0, total: 1 }]]), onShow);
    fireEvent.click(screen.getByRole("button", { name: "Show sessions for alpha" }));
    expect(onShow).toHaveBeenCalledWith("key-a");
    expect(onSelect).not.toHaveBeenCalled();
  });

  it("shows no session row on a project without sessions", () => {
    renderOverview(new Map([["key-a", { needsYou: 0, working: 1, waiting: 0, onOthers: 0, total: 1 }]]), vi.fn());
    expect(screen.queryByRole("button", { name: "Show sessions for beta" })).toBeNull();
    expect(screen.getAllByTestId("project-session-status")).toHaveLength(1);
  });

  it("shows nothing about sessions when agents are off", () => {
    renderOverview(new Map([["key-a", { needsYou: 1, working: 0, waiting: 0, onOthers: 0, total: 1 }]]), undefined);
    expect(screen.queryByTestId("project-session-status")).toBeNull();
    expect(screen.queryByRole("button", { name: /Show sessions/ })).toBeNull();
  });
});
