import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { ProjectEditorTab } from "../../lib/contextRail";

vi.mock("../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({
    projects: [
      { key: "key-app", name: "App", directory: "/app", readOnly: false },
      { key: "key-docs", name: "Docs", directory: "/docs", readOnly: false },
    ],
  }),
}));
vi.mock("../utilities/agent-sessions/SessionList", () => ({ default: () => <div data-testid="session-list" /> }));
// The pane's Context Rail asks for a session's project as the session names it.
vi.mock("../utilities/AgentSessions", () => ({
  default: ({ onOpenSettings }: { onOpenSettings: (project: string, tab?: ProjectEditorTab) => void }) => (
    <>
      <button onClick={() => onOpenSettings("Docs", "memory")}>rail by name</button>
      <button onClick={() => onOpenSettings("key-app", "contexts")}>rail by key</button>
    </>
  ),
}));

import AllSessions from "./AllSessions";

describe("AllSessions", () => {
  it("opens the Settings of a session saved under a project name by that project's key", () => {
    const onOpenSettings = vi.fn();
    render(<AllSessions onBack={() => {}} onOpenSettings={onOpenSettings} />);
    fireEvent.click(screen.getByRole("button", { name: "rail by name" }));
    expect(onOpenSettings).toHaveBeenLastCalledWith("key-docs", "memory");
    fireEvent.click(screen.getByRole("button", { name: "rail by key" }));
    expect(onOpenSettings).toHaveBeenLastCalledWith("key-app", "contexts");
  });

  it("goes back to the front page", () => {
    const onBack = vi.fn();
    render(<AllSessions onBack={onBack} onOpenSettings={() => {}} />);
    fireEvent.click(screen.getByTitle("Back to all projects"));
    expect(onBack).toHaveBeenCalled();
  });
});
