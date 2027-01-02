// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { account, integration } from "../../test/integrationFixtures";
import { setUi2 } from "../../lib/ui2";
import { comment, detailOf, keyAccount, projectStatuses, statusUpdates, task, taskError, taskList, TRACKER } from "./fixtures";
import { LAYOUT_STORAGE_KEY } from "./layoutSetting";
import TasksArea from "./TasksArea";
import { clearTasks } from "./tasksStore";

const TASKS = [
  task("A-1", "started", { title: "Fix the cart", labels: ["Bug", "Web"] }),
  task("A-2", "to_do", { title: "Add a coupon", assignee: { id: "ana", name: "Ana", is_me: false } }),
  task("A-3", "backlog", { title: "Dark mode", cycle: null, priority: "none" }),
  task("A-4", "done", { title: "Old work" }),
];
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const fail = (error: unknown) => () => Promise.reject(error);

function show(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({
    read_project_task_tracker: TRACKER,
    list_project_tasks: taskList(TASKS),
    read_project_task: (args: InvokeArgs) => detailOf(TASKS.find((t) => t.id === args?.taskId)!),
    list_linear_key_accounts: { accounts: [keyAccount("acc-1")], damaged: [] },
    list_linear_projects: { projects: [TRACKER.project, { id: "p2", name: "Billing" }], more: false },
    save_project_task_tracker: null,
    project_task_statuses: projectStatuses(),
    read_task_status_settings: statusUpdates(),
    ...over,
  });
  const onOpenIntegrations = vi.fn();
  const view = render(<TasksArea projectKey="key-a" projectName="shop" onOpenIntegrations={onOpenIntegrations} />);
  return { onOpenIntegrations, ...view };
}

const showAll = () => {
  fireEvent.click(button("Show"));
  fireEvent.click(screen.getByRole("option", { name: "All open" }));
};

describe.each([false, true])("Tasks area, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
    localStorage.removeItem(LAYOUT_STORAGE_KEY);
    vi.mocked(openUrl).mockClear();
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  it("opens on the table, grouped by status kind, then on the layout used last", async () => {
    const { unmount } = show();
    await screen.findByRole("table");
    showAll();
    const groups = screen.getAllByRole("columnheader").filter((cell) => cell.getAttribute("scope") === "colgroup");
    expect(groups.map((cell) => cell.textContent)).toEqual(["In progress1", "Up next1", "Backlog1"]);
    expect(screen.queryByText("Old work")).toBeNull();
    expect(button("Board")).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(button("List"));
    expect(screen.queryByRole("table")).toBeNull();
    const region = within(screen.getByRole("region", { name: "Up next" }));
    expect(region.getByRole("button", { name: /A-2/ })).toBeInTheDocument();
    unmount();
    show();
    await screen.findByRole("region", { name: "In progress" });
    expect(button("List")).toHaveAttribute("aria-pressed", "true");
  });

  it("sorts the table from its headings", async () => {
    show({ list_project_tasks: taskList([task("A-9", "started", { title: "Zebra" }), task("A-10", "started", { title: "Apple" })]) });
    const table = within(await screen.findByRole("table"));
    const order = () => table.getAllByRole("button", { name: /Zebra|Apple/ }).map((cell) => cell.textContent);
    expect(order()).toEqual(["Zebra", "Apple"]);
    fireEvent.click(table.getByRole("button", { name: "Task" }));
    expect(order()).toEqual(["Apple", "Zebra"]);
    expect(table.getByRole("columnheader", { name: "Task" })).toHaveAttribute("aria-sort", "ascending");
    fireEvent.click(table.getByRole("button", { name: "Key" }));
    expect(order()).toEqual(["Zebra", "Apple"]);
  });

  it("filters, searches finished tasks too, and says when more tasks exist", async () => {
    show({ list_project_tasks: taskList(TASKS, { more_open: true, more_closed: true }) });
    await screen.findByText("Fix the cart");
    expect(screen.queryByText("Add a coupon")).toBeNull();
    expect(screen.getByText("Linear has more open tasks than the 3 read here, so some may be missing.")).toBeInTheDocument();
    expect(screen.queryByText(/finished tasks are searched/)).toBeNull();

    const search = screen.getByRole("searchbox", { name: "Find a task" });
    fireEvent.change(search, { target: { value: "a-4" } });
    expect(screen.getByText("Old work")).toBeInTheDocument();
    expect(screen.getByText("Only the 1 most recently updated finished tasks are searched.")).toBeInTheDocument();
    fireEvent.change(search, { target: { value: "coupon" } });
    expect(screen.getByText("No task in My tasks matches.")).toBeInTheDocument();
    fireEvent.click(button("Show all open"));
    expect(screen.getByText("Add a coupon")).toBeInTheDocument();
  });

  it("opens a task in a drawer over the table, and Escape closes it", async () => {
    show({
      read_project_task: detailOf(TASKS[0]!, {
        description: "**Broken** cart",
        comments: [comment("c1", { author: null }), comment("c2", { parent_id: "c1", body: "A reply" })],
        more_comments: true,
      }),
    });
    fireEvent.click(await screen.findByText("Fix the cart"));
    const drawer = within(screen.getByRole("complementary", { name: "Fix the cart" }));
    expect(await drawer.findByText("Broken")).toBeInTheDocument();
    for (const text of ["Cooking", "Medium", "Sam", "Cycle 14", "Bug, Web", "Unknown author", "A reply"]) {
      expect(drawer.getByText(text)).toBeInTheDocument();
    }
    expect(drawer.getByText("This task has older comments. Open it in Linear to read them.")).toBeInTheDocument();
    // Only the status can be changed here.
    expect(drawer.getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual(["Open in Linear", "Status of A-1", "Close"]);
    for (const role of ["textbox", "combobox", "listbox", "checkbox"]) expect(drawer.queryByRole(role)).toBeNull();
    fireEvent.click(drawer.getByRole("button", { name: "Open in Linear" }));
    expect(openUrl).toHaveBeenCalledWith("https://linear.app/acme/issue/A-1");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("complementary")).toBeNull();
    expect(button("Fix the cart")).toHaveFocus();
  });

  it("still says why the list is not read after a task met a rate limit and its drawer closed", async () => {
    const until = new Date(Date.now() + 60 * 60_000).toISOString();
    show({ read_project_task: fail(taskError("rate_limited", "Linear asks Automatic to wait.", until)) });
    fireEvent.click(await screen.findByText("Fix the cart"));
    await waitFor(() => expect(button("Refresh")).toBeDisabled());
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("complementary")).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent(/Showing tasks from .*Linear asks Automatic to wait\./);
  });

  it("shows the first task beside the list, and does not read another for each letter typed", async () => {
    localStorage.setItem(LAYOUT_STORAGE_KEY, "list");
    show();
    expect(await screen.findByText("Description of A-1")).toBeInTheDocument();
    for (const value of ["d", "da", "dark"]) {
      fireEvent.change(screen.getByRole("searchbox"), { target: { value } });
    }
    expect(calls("read_project_task")).toEqual([{ project: "key-a", taskId: "id-A-1" }]);
    fireEvent.click(button(/Dark mode/));
    expect(await screen.findByText("Description of A-3")).toBeInTheDocument();
  });

  it("offers no link for a task whose address is not http or https", async () => {
    const odd = { ...TASKS[0]!, url: "javascript:alert(1)" };
    show({ list_project_tasks: taskList([odd]), read_project_task: detailOf(odd) });
    fireEvent.click(await screen.findByText("Fix the cart"));
    await screen.findByText("Description of A-1");
    expect(screen.queryByRole("button", { name: "Open in Linear" })).toBeNull();
  });

  it("gives the reason and a next step when the first read fails, and no empty list", async () => {
    const { onOpenIntegrations } = show({ list_project_tasks: fail(taskError("key_refused")) });
    expect(await screen.findByRole("alert")).toHaveTextContent("Reason for key_refused.");
    expect(screen.queryByText(/No open tasks/)).toBeNull();
    expect(screen.queryByRole("table")).toBeNull();
    fireEvent.click(button("Open Integrations"));
    expect(onOpenIntegrations).toHaveBeenCalled();
  });

  it("keeps the last list with its age and the reason when a later read fails", async () => {
    const old = taskList(TASKS, { fetched_at: new Date(Date.now() - 5 * 60_000).toISOString() });
    let reads = 0;
    show({ list_project_tasks: () => (++reads === 1 ? old : Promise.reject(taskError("unreachable"))) });
    await screen.findByText("Fix the cart");
    fireEvent.click(button("Refresh"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Showing tasks from 5 min ago. Reason for unreachable.");
    expect(screen.getByText("Fix the cart")).toBeInTheDocument();
    fireEvent.click(button("Try again"));
    await waitFor(() => expect(calls("list_project_tasks")).toHaveLength(3));
  });

  it("keeps the last list, its age and the reason when the tracker cannot be read on opening again", async () => {
    const old = { list_project_tasks: taskList(TASKS, { fetched_at: new Date(Date.now() - 5 * 60_000).toISOString() }) };
    const { unmount } = show(old);
    await screen.findByText("Fix the cart");
    unmount();
    let broken = true;
    show({
      ...old,
      read_project_task_tracker: () => (broken ? Promise.reject(taskError("failed", "The project's file is in use.")) : TRACKER),
    });
    const notice = await screen.findByRole("alert");
    expect(notice).toHaveTextContent("Showing tasks from 5 min ago. The project's file is in use.");
    expect(screen.getByText("Fix the cart")).toBeInTheDocument();

    broken = false;
    await waitFor(() => expect(button("Try again")).toBeEnabled());
    fireEvent.click(button("Try again"));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(screen.getByText("Fix the cart")).toBeInTheDocument();
  });

  it("keeps the list and turns Refresh off during a rate limit", async () => {
    const limit = taskError("rate_limited", "Try again later.", new Date(Date.now() + 60_000).toISOString());
    let reads = 0;
    show({ list_project_tasks: () => (++reads === 1 ? taskList(TASKS) : Promise.reject(limit)) });
    await screen.findByText("Fix the cart");
    fireEvent.click(button("Refresh"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Try again later.");
    expect(button("Refresh")).toBeDisabled();
    expect(within(screen.getByRole("alert")).queryByRole("button")).toBeNull();
    expect(screen.getByText("Fix the cart")).toBeInTheDocument();
  });

  it.each([
    [[keyAccount("acc-2")], "Choose account"],
    [[], "Open Integrations"],
  ])("offers what helps when the account is gone", async (accounts, label) => {
    show({ list_project_tasks: fail(taskError("account_missing")), list_linear_key_accounts: { accounts, damaged: [] } });
    expect(await screen.findByRole("button", { name: label })).toBeInTheDocument();
  });

  describe("setup", () => {
    it("sends the user to Integrations when no account is saved", async () => {
      const { onOpenIntegrations } = show({
        read_project_task_tracker: null,
        list_linear_key_accounts: { accounts: [], damaged: [] },
      });
      expect(await screen.findByText("Connect Linear first")).toBeInTheDocument();
      expect(document.querySelector('input[type="password"]')).toBeNull();
      fireEvent.click(button("Open Integrations"));
      expect(onOpenIntegrations).toHaveBeenCalled();
      expect(calls("list_project_tasks")).toEqual([]);
    });

    it("picks up a key added in Integrations, and never offers a browser sign-in as an account", async () => {
      const accounts = { accounts: [keyAccount("acc-1")], damaged: [] };
      const routes = {
        read_project_task_tracker: null,
        list_linear_key_accounts: { accounts: [], damaged: [] },
        list_integrations: [integration({ id: "linear", connections: [account("browser-1", "Browser account")] })],
      };
      const { unmount } = show(routes);
      expect(await screen.findByText("Connect Linear first")).toBeInTheDocument();
      expect(screen.queryByText("Browser account")).toBeNull();
      // Integrations takes the place of the project page, so this screen starts again on the way back.
      unmount();
      show({ ...routes, list_linear_key_accounts: accounts });
      expect(await screen.findByRole("button", { name: /Acme/ })).toHaveAttribute("aria-pressed", "true");
      expect(await screen.findByRole("button", { name: "Storefront" })).toBeInTheDocument();
      expect(screen.queryByText("Browser account")).toBeNull();
    });

    it("finds a project by search, then shows its tasks", async () => {
      show({
        read_project_task_tracker: null,
        list_linear_projects: (args: InvokeArgs) =>
          args?.search === "bil" ? { projects: [{ id: "p2", name: "Billing" }], more: false } : { projects: [TRACKER.project], more: true },
      });
      expect(await screen.findByRole("heading", { name: "Where are the tasks for shop?" })).toBeInTheDocument();
      await screen.findByRole("button", { name: "Storefront" });
      expect(screen.getByText("There are more projects. Type a name to find one.")).toBeInTheDocument();
      expect(button("Show tasks")).toBeDisabled();
      for (const value of ["b", "bi", "bil"]) {
        fireEvent.change(screen.getByRole("searchbox", { name: "Find a Linear project" }), { target: { value } });
      }
      fireEvent.click(await screen.findByRole("button", { name: "Billing" }));
      expect(calls("list_linear_projects")).toHaveLength(2);
      fireEvent.click(button("Show tasks"));
      expect(await screen.findByText("Fix the cart")).toBeInTheDocument();
      expect(calls("save_project_task_tracker")).toEqual([
        { project: "key-a", tracker: { tracker: "linear", account: "acc-1", project: { id: "p2", name: "Billing" } } },
      ]);
    });

    it("asks for a project again when the account changes, and clears the old tasks", async () => {
      show({ list_linear_key_accounts: { accounts: [keyAccount("acc-1"), keyAccount("acc-2", "Side")], damaged: [] } });
      await screen.findByText("Fix the cart");
      fireEvent.click(button("Task settings"));
      fireEvent.click(await screen.findByRole("button", { name: /Side/ }));
      expect(button("Save")).toBeDisabled();
      fireEvent.click(await screen.findByRole("button", { name: "Billing" }));
      mockInvoke({ list_project_tasks: () => new Promise(() => {}), save_project_task_tracker: null });
      fireEvent.click(button("Save"));
      expect(await screen.findByText("Linear, Billing")).toBeInTheDocument();
      expect(screen.queryByText("Fix the cart")).toBeNull();
    });

    it("says why the choice was not saved, and keeps the screen", async () => {
      show({ save_project_task_tracker: fail(taskError("account_damaged")) });
      await screen.findByText("Fix the cart");
      fireEvent.click(button("Task settings"));
      fireEvent.click(await screen.findByRole("button", { name: "Save" }));
      expect(await screen.findByText("Reason for account_damaged.")).toBeInTheDocument();
      fireEvent.click(button("Cancel"));
      expect(await screen.findByText("Fix the cart")).toBeInTheDocument();
    });

    it("stops showing tasks", async () => {
      show();
      await screen.findByText("Fix the cart");
      fireEvent.click(button("Task settings"));
      fireEvent.click(button("Stop showing tasks"));
      expect(await screen.findByRole("heading", { name: "Where are the tasks for shop?" })).toBeInTheDocument();
      expect(calls("save_project_task_tracker")).toEqual([{ project: "key-a", tracker: null }]);
    });

    it("asks for the tracker again when the saved settings cannot be read", async () => {
      show({ read_project_task_tracker: fail(taskError("unreadable_settings")) });
      expect(await screen.findByText("Reason for unreadable_settings.")).toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Task settings" })).toBeInTheDocument();
    });
  });
});
