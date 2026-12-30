/**
 * The Archive page: paging, search, and a bulk delete that only ever takes
 * the sessions the user confirmed.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs, type InvokeRoute } from "../../../test/tauriMock";
import { agentSetup } from "../../../test/agentSetup";
import type { SessionSummary } from "../../../lib/agentSessions";
import { AgentSessionsProvider } from "./AgentSessionsProvider";
import ArchivedSessions from "./ArchivedSessions";

const session = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
  id,
  agent: "claude",
  project: "key-app",
  folder: "/work/app",
  title: `Chat ${id}`,
  agentSessionId: null,
  startedAt: "2026-12-07T00:00:00Z",
  updatedAt: "2026-12-07T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
  archived: true,
  ...over,
});

let saved: SessionSummary[] = [];

function renderPage(list: SessionSummary[], over: Record<string, InvokeRoute> = {}, project: string | null = null) {
  saved = list;
  mockInvoke({
    agent_session_list_agents: [agentSetup()],
    get_project_summaries: [
      { name: "App", local_key: "key-app", directory: "/work/app" },
      { name: "Docs", local_key: "key-docs", directory: "/work/docs" },
    ],
    agent_session_list: () => saved,
    agent_session_delete_archived: (args: InvokeArgs) => {
      const found = saved.some((s) => s.id === args?.sessionId && s.archived);
      if (found) saved = saved.filter((s) => s.id !== args?.sessionId);
      return found;
    },
    ...over,
  });
  return render(
    <AgentSessionsProvider active project={project}>
      <ArchivedSessions />
    </AgentSessionsProvider>,
  );
}

const deleted = () =>
  invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_delete_archived").map(([, args]) => (args as { sessionId: string }).sessionId);
const search = (text: string) => fireEvent.change(screen.getByRole("searchbox"), { target: { value: text } });
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

describe("ArchivedSessions", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("draws fifty rows at a time", async () => {
    renderPage(Array.from({ length: 60 }, (_, i) => session(String(i))));
    await screen.findByText("Chat 0");
    expect(screen.getAllByText(/^Chat \d+$/)).toHaveLength(50);
    press("Show more");
    expect(screen.getAllByText(/^Chat \d+$/)).toHaveLength(60);
    expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
  });

  it("shows only the open project's sessions", async () => {
    renderPage([session("1"), session("2", { project: "key-docs" })], {}, "key-docs");
    await screen.findByText("Chat 2");
    expect(screen.queryByText("Chat 1")).toBeNull();
  });

  it("deletes every match after asking, including rows not drawn, and nothing else", async () => {
    renderPage([...Array.from({ length: 55 }, (_, i) => session(`old-${i}`)), session("keep"), session("open", { archived: false })]);
    await screen.findByText("Chat old-0");
    search("old");
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all 55" }));
    press("Delete 55 sessions");
    expect(deleted()).toHaveLength(0);
    press("Delete");
    await waitFor(() => expect(saved.map((s) => s.id)).toEqual(["keep", "open"]));
    expect(await screen.findByText("No archived sessions match.")).toBeTruthy();
  });

  it("leaves out a selected session that the search now hides", async () => {
    renderPage([session("red"), session("blue")]);
    await screen.findByText("Chat red");
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all 2" }));
    search("red");
    press("Delete 1 session");
    press("Delete");
    await waitFor(() => expect(deleted()).toEqual(["red"]));
  });

  it("asks before deleting one session, and Cancel keeps it", async () => {
    renderPage([session("red")]);
    await screen.findByText("Chat red");
    press("Delete Chat red");
    expect(screen.getByText('Delete "Chat red" for good?')).toBeTruthy();
    press("Cancel");
    expect(deleted()).toHaveLength(0);
  });

  it("carries on past a failed delete and says how many failed", async () => {
    renderPage([session("red"), session("blue")], {
      agent_session_delete_archived: (args: InvokeArgs) => {
        if (args?.sessionId === "red") throw new Error("disk busy");
        saved = saved.filter((s) => s.id !== args?.sessionId);
        return true;
      },
    });
    await screen.findByText("Chat red");
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all 2" }));
    press("Delete 2 sessions");
    press("Delete");
    expect(await screen.findByText(/Could not delete 1 of 2: .*disk busy/)).toBeTruthy();
    await waitFor(() => expect(screen.queryByText("Chat blue")).toBeNull());
    expect(screen.getByText("Chat red")).toBeTruthy();
  });

  it("skips a session unarchived while the others are being deleted", async () => {
    renderPage([session("red"), session("blue")], {
      agent_session_delete_archived: (args: InvokeArgs) => {
        if (args?.sessionId === "blue") return false;
        saved = [session("blue", { archived: false })];
        return true;
      },
    });
    await screen.findByText("Chat red");
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all 2" }));
    press("Delete 2 sessions");
    press("Delete");
    expect(await screen.findByText("Skipped 1 no longer archived, or in use.")).toBeTruthy();
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_delete")).toHaveLength(0);
  });

  it("drops a pending delete when the view changes to another group", async () => {
    const view = (scope: ReadonlySet<string>) => (
      <AgentSessionsProvider active scope={scope}>
        <ArchivedSessions />
      </AgentSessionsProvider>
    );
    const page = renderPage([session("1"), session("2", { project: "key-docs" })]);
    page.rerender(view(new Set(["key-app"])));
    await screen.findByText("Chat 1");
    await waitFor(() => expect(screen.queryByText("Chat 2")).toBeNull());
    press("Delete Chat 1");
    page.rerender(view(new Set(["key-docs"])));
    await screen.findByText("Chat 2");
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
  });

  it("tells projects with the same name apart", async () => {
    renderPage([session("1"), session("2", { project: "key-docs" })], {
      get_project_summaries: [
        { name: "Site", local_key: "key-app", directory: "/work/app" },
        { name: "Site", local_key: "key-docs", directory: "/work/docs" },
      ],
    });
    await screen.findByText("Chat 1");
    await waitFor(() => expect(screen.getAllByText("Site")).toHaveLength(2));
    press("Project");
    fireEvent.click(await screen.findByRole("option", { name: "Site (/work/docs)" }));
    expect(screen.queryByText("Chat 1")).toBeNull();
    expect(screen.getByText("Chat 2")).toBeTruthy();
  });
});
