import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
// The Tauri mocks load with this import, so it must come before any module that calls Tauri.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import type { SessionSummary } from "../../lib/agentSessions";
import { QUEUES_CHANGED_EVENT, type QueuesOverview } from "../../lib/queues";
import { setUi2 } from "../../lib/ui2";
import { choose, shownText } from "../../test/footerPickers";
import { sessionFixture } from "../../test/agentMapFixtures";
import { overviewFixture, queueFixture, requestFixture } from "../../test/queueFixtures";

const provider = vi.hoisted(() => ({ sessions: [] as SessionSummary[], open: vi.fn(async () => {}) }));

vi.mock("../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({
    ...provider,
    projects: [{ key: "key-app", name: "App", directory: "/app", readOnly: false, archived: false }],
  }),
}));

import AllQueues from "./AllQueues";

const LIMIT = "Heavy runs at once on this computer";

const busyQueue = queueFixture("tests", {
  settings: { name: "Tests and builds", useFor: "Full suites", scope: null, maxRunning: 3, heavy: true, alone: false },
  running: [requestFixture("r1", { sessionTitle: "Screens", title: "Full check", commands: "make check" })],
  waiting: [
    requestFixture("w1", { sessionTitle: "Hedge arch", reason: "This computer is at its limit." }),
    requestFixture("w2", { sessionTitle: "Fountain", reason: "It asked you a question.", blocked: true }),
  ],
});

/** Lets every pending promise finish, and renders what it changed. */
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

/** Serve `overview`, with any other command routes, and show the page. */
async function renderPage(overview: QueuesOverview, routes: Record<string, InvokeRoute> = {}) {
  mockInvoke({ queues_overview: overview, list_groups: [], ...routes });
  const onShowScopeSessions = vi.fn();
  const onShowScopeProjects = vi.fn();
  const view = render(
    <AllQueues onShowScopeSessions={onShowScopeSessions} onShowScopeProjects={onShowScopeProjects} onShowScopePulls={() => {}} />,
  );
  await settle();
  return { ...view, onShowScopeSessions, onShowScopeProjects };
}

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command);
const press = async (name: string | RegExp) => {
  fireEvent.click(screen.getByRole("button", { name }));
  await settle();
};

describe.each([false, true])("Queues area, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockReset().mockResolvedValue(() => {});
    vi.mocked(ask).mockReset().mockResolvedValue(true);
    provider.sessions = [];
    provider.open.mockClear();
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  it("shows the switcher with Queues pressed, and its buttons leave for the other areas", async () => {
    provider.sessions = [sessionFixture("s", "key-app")];
    const { onShowScopeProjects } = await renderPage(overviewFixture([]));
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    const names = within(switcher).getAllByRole("button").map((b) => b.textContent);
    expect(names.map((name) => name?.replace(/[^\w ]|Working/g, ""))).toEqual(["Sessions", "Projects", "Queues", "Pull Requests"]);
    expect(within(switcher).getByRole("button", { name: "Queues" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(switcher).getByRole("button", { name: "Projects" }));
    expect(onShowScopeProjects).toHaveBeenCalledTimes(1);
  });

  it("says what a queue is for before there is one, without tickets or orchestrators", async () => {
    const { container } = await renderPage(overviewFixture([]));
    expect(screen.getByText(/agent sessions take turns/)).toBeInTheDocument();
    expect(container.textContent).not.toMatch(/ticket|orchestrator/i);
    expect(screen.queryByRole("button", { name: LIMIT })).toBeNull();
    await press("New queue");
    expect(screen.getByRole("form", { name: "New queue" })).toBeInTheDocument();
  });

  it("shows who runs and who waits, in order, and why each one waits", async () => {
    const { container } = await renderPage(overviewFixture([busyQueue]));
    expect(screen.getByText("1 of 3 running")).toBeInTheDocument();
    expect(screen.getByText("All projects · Heavy work")).toBeInTheDocument();
    const rows = [...container.querySelectorAll("[data-queue-request]")];
    expect(rows.map((row) => row.getAttribute("data-queue-request"))).toEqual(["r1", "w1", "w2"]);
    expect(rows[0]).toHaveTextContent("Running");
    expect(rows[0]).toHaveTextContent("make check");
    expect(rows[1]).toHaveTextContent("This computer is at its limit.");
    // The user is warned only about the one that the session itself holds back.
    expect(rows.map((row) => row.querySelector("[data-queue-blocked]")?.getAttribute("data-queue-blocked") ?? null)).toEqual([null, "false", "true"]);
  });

  it("opens a row's session in the Sessions area", async () => {
    const { onShowScopeSessions } = await renderPage(overviewFixture([busyQueue]));
    await press("Hedge arch");
    expect(provider.open).toHaveBeenCalledWith("w1");
    expect(onShowScopeSessions).toHaveBeenCalledTimes(1);
  });

  it("frees a slot only after saying that the command goes on", async () => {
    await renderPage(overviewFixture([busyQueue]));
    expect(screen.getByRole("button", { name: "Free slot: Screens" })).toHaveAttribute("title", expect.stringContaining("does not stop the command"));
    vi.mocked(ask).mockResolvedValueOnce(false);
    await press("Free slot: Screens");
    expect(ask).toHaveBeenCalledWith(expect.stringContaining("does not stop the command"), expect.objectContaining({ title: "Free this slot?" }));
    expect(calls("queue_free_slot")).toHaveLength(0);
    await press("Free slot: Screens");
    expect(calls("queue_free_slot")).toEqual([["queue_free_slot", { sessionId: "r1" }]]);
  });

  it("removes a waiting session, and pauses and resumes a queue", async () => {
    await renderPage(overviewFixture([busyQueue, queueFixture("p", { paused: true })]));
    await press("Remove: Hedge arch");
    expect(calls("queue_remove_request")).toEqual([["queue_remove_request", { sessionId: "w1" }]]);
    await press("Pause Tests and builds");
    await press("Resume Queue p");
    expect(calls("queue_set_paused").map(([, args]) => args)).toEqual([
      { queueId: "tests", paused: true },
      { queueId: "p", paused: false },
    ]);
  });

  it("asks before it deletes a queue in use, and not for an empty one", async () => {
    await renderPage(overviewFixture([busyQueue, queueFixture("e")]));
    vi.mocked(ask).mockResolvedValueOnce(false);
    await press("Delete Tests and builds");
    expect(ask).toHaveBeenCalledWith(expect.stringContaining("2 sessions wait"), expect.objectContaining({ title: 'Delete "Tests and builds"?' }));
    expect(ask).toHaveBeenCalledWith(expect.stringContaining("keeps its slot until it ends"), expect.anything());
    expect(calls("queue_delete")).toHaveLength(0);
    await press("Delete Queue e");
    expect(ask).toHaveBeenCalledTimes(1);
    expect(calls("queue_delete")).toEqual([["queue_delete", { queueId: "e" }]]);
  });

  it.each([
    ["no queue is left", []],
    ["other queues exist", [queueFixture("e")]],
  ])("shows a run from a deleted queue, with Free slot and the limit, when %s", async (_when, queues) => {
    const orphan = requestFixture("o1", { sessionTitle: "Start-up timing" });
    const { container } = await renderPage(overviewFixture(queues, { orphans: [orphan] }));
    const section = screen.getByRole("region", { name: "Runs from deleted queues" });
    expect(section.querySelector("[data-queue-request]")).toHaveTextContent("Running");
    expect(screen.queryAllByText(/agent sessions take turns/)).toHaveLength(queues.length === 0 ? 1 : 0);
    expect(shownText(LIMIT)).toBe("2");
    expect(container.querySelectorAll("[data-queue-request]")).toHaveLength(1);

    mockInvoke({ queues_overview: overviewFixture(queues) });
    await press("Free slot: Start-up timing");
    expect(calls("queue_free_slot")).toEqual([["queue_free_slot", { sessionId: "o1" }]]);
    expect(screen.queryByText("Runs from deleted queues")).toBeNull();
  });

  it("sets the limit for this computer from Automatic's own list", async () => {
    const { container } = await renderPage(overviewFixture([busyQueue]));
    expect(container.querySelector("select")).toBeNull();
    expect(shownText(LIMIT)).toBe("2");
    await choose(LIMIT, "4");
    await settle();
    expect(calls("queues_set_heavy_limit")).toEqual([["queues_set_heavy_limit", { limit: 4 }]]);
  });

  it("shows a failed action and keeps the queues", async () => {
    await renderPage(
      overviewFixture([busyQueue]),
      { queue_remove_request: () => Promise.reject(new Error("It has a turn now")) },
    );
    await press("Remove: Hedge arch");
    expect(screen.getByRole("alert")).toHaveTextContent("Could not remove the session from the queue: Error: It has a turn now");
    expect(screen.getByText("Tests and builds")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Remove: Hedge arch" })).toBeEnabled();
  });

  it("shows a failed read instead of the first-use text, and can try again", async () => {
    await renderPage(overviewFixture([]), { queues_overview: () => Promise.reject(new Error("queues.json is damaged")) });
    expect(screen.getByRole("alert")).toHaveTextContent("Could not read the queues: Error: queues.json is damaged");
    expect(screen.queryByText(/agent sessions take turns/)).toBeNull();
    mockInvoke({ queues_overview: overviewFixture([busyQueue]) });
    await press("Try again");
    expect(screen.getByText("Tests and builds")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("merges a burst of changes into one read and one follow-up", async () => {
    await renderPage(overviewFixture([]));
    const handler = vi.mocked(listen).mock.calls.find(([name]) => name === QUEUES_CHANGED_EVENT)![1] as () => void;
    const before = calls("queues_overview").length;
    mockInvoke({ queues_overview: overviewFixture([busyQueue]) });
    act(() => {
      for (let i = 0; i < 50; i += 1) handler();
    });
    await settle();
    expect(screen.getByText("Tests and builds")).toBeInTheDocument();
    expect(calls("queues_overview").length - before).toBe(2);
  });

  it("edits a queue with its saved settings, then shows the list again", async () => {
    await renderPage(overviewFixture([busyQueue]));
    await press("Edit Tests and builds");
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveValue("Tests and builds");
    await press("Save");
    expect(calls("queue_update")).toEqual([["queue_update", { queueId: "tests", settings: busyQueue.settings }]]);
    expect(screen.queryByRole("form")).toBeNull();
    expect(screen.getByText("1 of 3 running")).toBeInTheDocument();
  });
});
