/** Starting a session from a tracker task. */
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../../test/tauriMock";
import { beforeEach, describe, expect, it } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { resetSessionDefaultsForTests } from "../../../lib/sessionDefaultsSetting";
import { EMPTY_DRAFT, saveDraft, savedDraft, type TaskLink } from "../../../lib/agentSessions";
import { comment, detailOf, link, moveOffer, STATUS_NAMES, task, taskError, taskList, TRACKER } from "../../../plugins/tasks/fixtures";
import { clearTasks, loadTracker, openTask, refreshTasks } from "../../../plugins/tasks/tasksStore";
import { refreshPlugins } from "../../../plugins/usePlugin";
import { agentSetup } from "../../../test/agentSetup";
import { untrustedFolder } from "../../../test/folderTrust";
import type { SessionDraft } from "./AgentSessionsProvider";
import NewSession from "./NewSession";

const PROJECTS = [
  { key: "key-app", name: "App", directory: "/tmp/app", readOnly: false },
  { key: "key-docs", name: "Docs", directory: "/tmp/docs", readOnly: false },
];
const LINK = link("SHOP-142");
const FIRST = "Work on SHOP-142. Read the task and its comments first, then make the change and test it.";
const SECRET = task("SHOP-142", "started", { title: "TITLEWORD" });
const DETAIL = detailOf(SECRET, { description: "DESCRIPTIONWORD", comments: [comment("c1", { body: "COMMENTWORD" })] });

const starts = () => invokeMock.mock.calls.filter(([name]) => name === "agent_session_start").map(([, args]) => args as { taskLink: TaskLink | null });
const message = () => screen.getByRole("textbox", { name: "Message" });
const strip = () => screen.queryByRole("group", { name: "Task for this session" });
const type = (value: string) => fireEvent.change(message(), { target: { value } });
const send = () => fireEvent.click(screen.getByRole("button", { name: "Send" }));

async function routes(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({
    list_app_plugins: [{ id: "tasks", enabled: true }],
    read_settings: {},
    agent_session_models: [],
    agent_session_default_choice: { model: null, effort: null },
    agent_session_folder_trust: { ...untrustedFolder("/tmp/app", "f1"), trusted: true },
    agent_session_start: "s-new",
    read_project_task_tracker: TRACKER,
    list_project_tasks: taskList([SECRET]),
    read_project_task: DETAIL,
    ...over,
  });
  await act(() => refreshPlugins());
}

const view = (draft: SessionDraft | null, preferred = "key-app") => (
  <NewSession
    agents={[agentSetup({ agent: "claude", label: "Claude", version: "2" })]}
    projects={PROJECTS}
    preferredProject={preferred}
    draft={draft}
    onRecheck={async () => {}}
    onStarted={() => {}}
  />
);
const draftOf = (id: number, over: Partial<SessionDraft> = {}): SessionDraft => ({ id, project: "key-app", text: "", taskLink: LINK, ...over });

describe("a session started from a task", () => {
  beforeEach(async () => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
    sessionStorage.clear();
    clearTasks();
    await routes();
  });

  it("links the session, and sends the key and none of the task's text", async () => {
    await loadTracker("key-app");
    await refreshTasks("key-app", { asked: true });
    openTask("key-app", SECRET.id);
    render(view(draftOf(1)));
    await waitFor(() => expect(message()).toHaveValue(FIRST));
    // The title is on screen, above the message box only.
    expect(within(strip()!).getByText("TITLEWORD")).toBeInTheDocument();
    expect(within(strip()!).getByText("SHOP-142")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    send();
    await waitFor(() => expect(invokeMock.mock.calls.some(([name]) => name === "agent_session_prompt")).toBe(true));
    expect(starts()).toHaveLength(1);
    expect(starts()[0]).toMatchObject({ project: "key-app", taskLink: LINK });
    const sent = invokeMock.mock.calls.filter(([name]) => String(name).startsWith("agent_session"));
    const saved = JSON.stringify([{ ...localStorage }, { ...sessionStorage }]);
    expect(JSON.stringify(sent)).toContain(FIRST);
    for (const word of ["TITLEWORD", "DESCRIPTIONWORD", "COMMENTWORD"]) {
      expect(JSON.stringify(sent)).not.toContain(word);
      expect(saved).not.toContain(word);
    }
  });

  it("gives the next session no link", async () => {
    render(view(draftOf(1)));
    await waitFor(() => expect(message()).toHaveValue(FIRST));
    send();
    await waitFor(() => expect(starts()).toHaveLength(1));
    await waitFor(() => expect(strip()).toBeNull());
    await waitFor(() => expect(message()).toBeEnabled());
    type("Something else");
    send();
    await waitFor(() => expect(starts()).toHaveLength(2));
    expect(starts().map((s) => s.taskLink)).toEqual([LINK, null]);
  });

  it("keeps the link through a trust review", async () => {
    await routes({ agent_session_folder_trust: untrustedFolder("/tmp/app", "f1") });
    render(view(draftOf(1)));
    await waitFor(() => expect(message()).toHaveValue(FIRST));
    send();
    fireEvent.click(await screen.findByRole("button", { name: /Trust/ }));
    await waitFor(() => expect(starts()).toHaveLength(1));
    expect(starts()[0]!.taskLink).toEqual(LINK);
  });

  it.each(["Earlier text", "Earlier text  \n\n", ""])("puts back the text from before when the task is removed: %j", async (before) => {
    saveDraft("key-app", { ...EMPTY_DRAFT, text: before });
    render(view(draftOf(1)));
    await waitFor(() => expect(message()).toHaveValue(before === "" ? FIRST : `Earlier text\n\n${FIRST}`));
    // Nothing about the task is saved while the user has not edited it.
    expect(savedDraft("key-app").text).toBe(before);
    fireEvent.click(screen.getByRole("button", { name: "Start without this task" }));
    expect(message()).toHaveValue(before);
    expect(strip()).toBeNull();
  });

  it("keeps all of an edited message, and drops only the link", async () => {
    saveDraft("key-app", { ...EMPTY_DRAFT, text: "Earlier" });
    render(view(draftOf(1)));
    await waitFor(() => expect(strip()).not.toBeNull());
    const edited = `Earlier\n\n${FIRST} Use the new API.`;
    type(edited);
    fireEvent.click(screen.getByRole("button", { name: "Start without this task" }));
    expect(message()).toHaveValue(edited);
    send();
    await waitFor(() => expect(starts()).toHaveLength(1));
    expect(starts()[0]!.taskLink).toBeNull();
  });

  it("drops the link when the user picks another project, and does not take the message along", async () => {
    const { rerender } = render(view(draftOf(1)));
    await waitFor(() => expect(message()).toHaveValue(FIRST));
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "Docs" } });
    fireEvent.click(within(screen.getByRole("listbox", { name: "Project" })).getByRole("option", { name: /Docs/ }));
    await waitFor(() => expect(strip()).toBeNull());
    expect(message()).toHaveValue("");
    rerender(view(draftOf(1), "key-docs"));
    rerender(view(draftOf(1), "key-app"));
    await waitFor(() => expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("App"));
    expect(strip()).toBeNull();
    expect(message()).toHaveValue("");
  });

  it("drops the link when another project opens", async () => {
    const { rerender } = render(view(draftOf(1)));
    await waitFor(() => expect(strip()).not.toBeNull());
    rerender(view(draftOf(1), "key-docs"));
    await waitFor(() => expect(strip()).toBeNull());
    rerender(view(draftOf(1), "key-app"));
    await waitFor(() => expect(message()).toHaveValue(""));
    expect(strip()).toBeNull();
  });

  it("drops the link and its message when the screen closes", async () => {
    saveDraft("key-app", { ...EMPTY_DRAFT, text: "Earlier" });
    const { unmount } = render(view(draftOf(1)));
    await waitFor(() => expect(strip()).not.toBeNull());
    unmount();
    render(view(null));
    await waitFor(() => expect(message()).toHaveValue("Earlier"));
    expect(strip()).toBeNull();
  });

  it("lets a newer draft take the place of the task", async () => {
    const { rerender } = render(view(draftOf(1)));
    await waitFor(() => expect(message()).toHaveValue(FIRST));
    rerender(view(draftOf(2, { taskLink: link("SHOP-7") })));
    await waitFor(() => expect(message()).toHaveValue(FIRST.replace("SHOP-142", "SHOP-7")));
    rerender(view(draftOf(3, { text: "Tidy up", taskLink: undefined })));
    await waitFor(() => expect(message()).toHaveValue("Tidy up"));
    send();
    await waitFor(() => expect(starts()).toHaveLength(1));
    expect(starts()[0]!.taskLink).toBeNull();
  });

  it("puts the first message after text that came with the task", async () => {
    saveDraft("key-app", { ...EMPTY_DRAFT, text: "Earlier" });
    render(view(draftOf(1, { text: "Given" })));
    await waitFor(() => expect(message()).toHaveValue(`Given\n\n${FIRST}`));
    fireEvent.click(screen.getByRole("button", { name: "Start without this task" }));
    expect(message()).toHaveValue("Given");
  });

  it("passes no link once the Tasks plugin is off", async () => {
    render(view(draftOf(1)));
    await waitFor(() => expect(strip()).not.toBeNull());
    await routes({ list_app_plugins: [] });
    await waitFor(() => expect(strip()).toBeNull());
    expect(message()).toHaveValue("");
  });
});

describe("the box that moves the task when the session starts", () => {
  const TO = task("X-1", "started").status;
  const OFFER = moveOffer({ from: task("X-1", "to_do").status, to: TO, moveTask: { taskId: SECRET.id, statusId: TO.id } });
  const box = () => screen.findByRole("checkbox", { name: `Move to ${STATUS_NAMES.started} when the session starts` });
  const sent = () => (starts()[0] as unknown as Record<string, unknown>).moveTask;
  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
    localStorage.clear();
    sessionStorage.clear();
    clearTasks();
  });
  const start = async () => {
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    send();
    await waitFor(() => expect(starts()).toHaveLength(1));
  };

  it.each([true, false])("goes with the start only when ticked: %s", async (ticked) => {
    await routes({ task_move_offer: OFFER });
    render(view(draftOf(1)));
    if (!ticked) fireEvent.click(await box());
    else expect(await box()).toBeChecked();
    await start();
    expect(sent()).toEqual(ticked ? OFFER.moveTask : undefined);
    expect(invokeMock.mock.calls.find(([name]) => name === "task_move_offer")![1]).toEqual({ project: "key-app", sessionId: null, taskLink: LINK, trigger: "start" });
  });

  it("keeps the tick through a trust review", async () => {
    await routes({ task_move_offer: OFFER, agent_session_folder_trust: untrustedFolder("/tmp/app", "f1") });
    render(view(draftOf(1)));
    await box();
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    send();
    fireEvent.click(await screen.findByRole("button", { name: /Trust/ }));
    await waitFor(() => expect(starts()).toHaveLength(1));
    expect(sent()).toEqual(OFFER.moveTask);
  });

  it("starts unticked while another session has work, and says so", async () => {
    await routes({ task_move_offer: { ...OFFER, ticked: false, reason: "otherSessionOpen" } });
    render(view(draftOf(1)));
    expect(await box()).not.toBeChecked();
    expect(screen.getByText("Not ticked: another session has work that is not merged.")).toBeInTheDocument();
    await start();
    expect(sent()).toBeUndefined();
  });

  it("starts the session without waiting for Linear, and when Linear fails", async () => {
    let answer: (offer: unknown) => void = () => {};
    await routes({ task_move_offer: () => new Promise((resolve) => (answer = resolve)) });
    const { unmount } = render(view(draftOf(1)));
    await start();
    expect(sent()).toBeUndefined();
    unmount();
    // Reads with one account wait for each other, so this one must end.
    await act(async () => answer(OFFER));
    resetInvokeMock();
    clearTasks();
    await routes({ task_move_offer: () => Promise.reject(taskError("unreachable", "Linear cannot be reached.")) });
    render(view(draftOf(2)));
    expect(await screen.findByText(/Linear cannot be reached/)).toBeInTheDocument();
    await start();
    expect(sent()).toBeUndefined();
  });
});
