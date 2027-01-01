// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useState, type ComponentProps } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import type { Integration } from "../../lib/integrations";
import { resetSignIns } from "../../lib/integrationSignIns";
import { setUi2 } from "../../lib/ui2";
import { INTEGRATIONS_CHANGED_EVENT } from "../../lib/useIntegrations";
import { keyAccount, taskError } from "../../plugins/tasks/fixtures";
import { clearTasks } from "../../plugins/tasks/tasksStore";
import type { KeyAccounts } from "../../plugins/tasks/types";
import { account, deferred, integration } from "../../test/integrationFixtures";
import Integrations from "./Integrations";

const MARKER = "lin_api_MARKER";
const NONE: KeyAccounts = { accounts: [], damaged: [] };
const ACME: KeyAccounts = { accounts: [keyAccount("acc-1")], damaged: [] };
const DAMAGED: KeyAccounts = { accounts: [], damaged: [{ id: "bad-1" }] };
const linear = (over: Partial<Integration> = {}) => integration({ id: "linear", ...over });
const SIGNED_IN = linear({ connections: [account("browser-1", "Work")] });
const SUMMARIES = [{ local_key: "k-shop", id: "1", name: "shop", directory: "/work/shop" }];
const fail = (error: unknown) => () => Promise.reject(error);
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const drawer = async () => within(await screen.findByRole("dialog"));
const keys = async () => within(await screen.findByRole("region", { name: "API keys for Tasks" }));
const field = () => screen.getByLabelText<HTMLInputElement>("Linear API key");
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

/** Everything a key could have leaked to on this page. The value of a live field is not in the HTML. */
const leaks = () => document.documentElement.outerHTML + JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage }) + location.href;

function show(items: Integration[] | InvokeRoute, accounts: KeyAccounts | InvokeRoute, over: Record<string, InvokeRoute> = {}, props: Partial<ComponentProps<typeof Integrations>> = {}) {
  mockInvoke({
    list_integrations: items,
    list_linear_key_accounts: accounts,
    get_project_summaries: SUMMARIES,
    check_mcp_server_connections: { statuses: {}, checking: [], run_id: null },
    ...over,
  });
  return render(<Page {...props} />);
}

/** The page as App shows it: the request to open an integration counts once. */
function Page({ initialIntegration, onInitialIntegrationConsumed, ...props }: Partial<ComponentProps<typeof Integrations>>) {
  const [pending, setPending] = useState(initialIntegration ?? null);
  return (
    <Integrations
      onBrowseDiscover={vi.fn()}
      {...props}
      initialIntegration={pending}
      onInitialIntegrationConsumed={() => {
        setPending(null);
        onInitialIntegrationConsumed?.();
      }}
    />
  );
}
const opened = { initialIntegration: "linear" };

/** Tells every listener that an account or an integration changed. */
async function changed() {
  await act(async () => {
    for (const [name, listener] of vi.mocked(listen).mock.calls) {
      if (name === INTEGRATIONS_CHANGED_EVENT) (listener as (message: unknown) => void)({});
    }
  });
}

describe.each([false, true])("Linear in Library > Integrations, UI 2.0 %s", (ui2) => {
  const logs = (["log", "info", "warn", "error", "debug"] as const).map((level) => ({ level, spy: vi.spyOn(console, level) }));
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    sessionStorage.clear();
    vi.mocked(ask).mockReset().mockResolvedValue(true);
    logs.forEach(({ spy }) => spy.mockClear());
    act(() => setUi2(ui2));
  });
  afterEach(() => {
    cleanup();
    vi.mocked(listen).mockClear();
    resetSignIns();
    clearTasks();
    setUi2(false);
  });

  describe("shows Linear exactly once", () => {
    it.each([
      ["without the definition", []],
      ["with a definition the user has not added", [linear()]],
    ])("%s: the app's own row and only the key section", async (_name, items) => {
      show(items, ACME);
      const row = within((await screen.findByRole("button", { name: "Linear" })).closest("tr")!);
      expect(await row.findByText("API key: Acme")).toBeInTheDocument();
      expect(row.getByText("Tasks")).toBeInTheDocument();
      expect(screen.queryByText("Needs connecting")).toBeNull();
      press("Linear");
      const page = await drawer();
      expect(page.getByRole("region", { name: "API keys for Tasks" })).toBeInTheDocument();
      expect(page.queryByRole("tab")).toBeNull();
      expect(page.queryByText(/Browser sign-in/)).toBeNull();
    });

    it("with the definition in use: its own row, and two separate sections", async () => {
      show([SIGNED_IN], ACME);
      const row = within((await screen.findByRole("button", { name: "Linear" })).closest("tr")!);
      expect(await row.findByText("Browser sign-in: Work · API key: Acme")).toBeInTheDocument();
      press("Linear");
      const page = await drawer();
      expect(page.getByRole("tab", { name: "Accounts" })).toBeInTheDocument();
      expect(page.getByText("Browser sign-in for agents (1)")).toBeInTheDocument();
      expect(page.getByText(/It does not work for Tasks/)).toBeInTheDocument();
      const section = await keys();
      expect(section.getByText("Acme, as Sam")).toBeInTheDocument();
      expect(section.queryByText("Work")).toBeNull();
    });

    it("opens on the key section when asked for, in each state", async () => {
      for (const items of [[], [linear()], [SIGNED_IN]]) {
        const onInitialIntegrationConsumed = vi.fn();
        const { unmount } = show(items, NONE, {}, { ...opened, onInitialIntegrationConsumed });
        expect((await keys()).getByText("No API key yet.")).toBeInTheDocument();
        expect(onInitialIntegrationConsumed).toHaveBeenCalled();
        unmount();
      }
    });

    it("keeps the keys within reach when the integrations cannot be read", async () => {
      show(fail("disk error"), ACME, {}, opened);
      expect((await keys()).getByText("Acme")).toBeInTheDocument();
      expect(screen.getByText("Integrations could not be loaded: disk error")).toBeInTheDocument();
    });
  });

  describe("the two credentials", () => {
    it("keeps the API key when the browser sign-in is disconnected", async () => {
      let items = [SIGNED_IN];
      show(() => items, ACME, { disconnect_integration: () => void (items = [linear()]) }, opened);
      const page = await drawer();
      fireEvent.click(page.getByRole("button", { name: "Disconnect Work" }));
      expect(await page.findByText("Browser sign-in for agents (0)")).toBeInTheDocument();
      expect((await keys()).getByText("Acme")).toBeInTheDocument();
      fireEvent.click(page.getByRole("button", { name: "Close" }));
      expect(screen.getByText("API key: Acme")).toBeInTheDocument();
      expect(calls("remove_linear_api_key")).toEqual([]);
    });

    it("keeps the API key when Linear's integration goes, with its drawer open", async () => {
      let items = [SIGNED_IN];
      show(() => items, ACME, {}, opened);
      expect(await screen.findByRole("tab", { name: "Accounts" })).toBeInTheDocument();
      items = [];
      await changed();
      expect(screen.queryByRole("tab")).toBeNull();
      expect((await keys()).getByText("Acme")).toBeInTheDocument();
      expect(calls("remove_linear_api_key")).toEqual([]);
    });

    it("keeps the browser sign-in when the key is removed", async () => {
      let accounts = ACME;
      show([SIGNED_IN], () => accounts, {
        remove_linear_api_key: () => {
          accounts = NONE;
          return { projects: [], warning: null };
        },
      }, opened);
      fireEvent.click((await keys()).getByRole("button", { name: "Remove Acme" }));
      expect(await screen.findByText("No API key yet.")).toBeInTheDocument();
      expect(screen.getByText("Browser sign-in for agents (1)")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Disconnect Work" })).toBeInTheDocument();
      expect(calls("disconnect_integration")).toEqual([]);
    });
  });

  it.each([
    ["the app's row", []],
    ["the integration's row", [SIGNED_IN]],
  ])("says why the keys could not be read, never that there are none: %s", async (_name, items) => {
    let broken = true;
    show(items, () => (broken ? Promise.reject(taskError("failed", "The folder is locked.")) : ACME));
    const row = within((await screen.findByRole("button", { name: "Linear" })).closest("tr")!);
    expect(await row.findByRole("alert")).toHaveTextContent("The folder is locked.");
    press("Linear");
    const section = await keys();
    expect(section.getByRole("alert")).toHaveTextContent("The folder is locked.");
    expect(document.body.textContent).not.toMatch(/No API key yet/);
    broken = false;
    fireEvent.click(section.getByRole("button", { name: "Try again" }));
    expect(await section.findByText("Acme")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("tries again from the row without opening the drawer", async () => {
    let broken = true;
    show([], () => (broken ? Promise.reject(taskError("failed", "The folder is locked.")) : ACME));
    await screen.findByRole("alert");
    broken = false;
    press("Try again");
    expect(await screen.findByText("API key: Acme")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  describe("adding, replacing and removing a key", () => {
    it("adds one from a password field, then forgets it", async () => {
      let accounts = NONE;
      const answer = deferred<unknown>();
      show([], () => accounts, { add_linear_api_key: () => answer.promise }, opened);
      await keys();
      press("Add API key");
      expect(field().type).toBe("password");
      type(MARKER);
      const input = field();
      press("Add key");
      expect(screen.getByRole("button", { name: "Checking with Linear…" })).toBeDisabled();
      expect(leaks()).not.toContain(MARKER);
      accounts = ACME;
      await act(async () => answer.resolve(keyAccount("acc-1")));
      expect(await screen.findByText("Acme, as Sam")).toBeInTheDocument();
      expect(screen.queryByLabelText("Linear API key")).toBeNull();
      expect(input.value).toBe("");
      expect(calls("add_linear_api_key")).toEqual([{ apiKey: MARKER, label: null }]);
      expect(leaks()).not.toContain(MARKER);
    });

    it("says why a key was refused, and saves nothing", async () => {
      show([], NONE, { add_linear_api_key: fail(taskError("key_refused", "Linear refused this key.")) }, opened);
      await keys();
      press("Add API key");
      type(MARKER);
      press("Add key");
      expect(await screen.findByText("Linear refused this key.")).toBeInTheDocument();
      expect(screen.getByText("No API key yet.")).toBeInTheDocument();
      expect(field()).toBeInTheDocument();
    });

    it("does not send an empty key", async () => {
      show([], NONE, {}, opened);
      await keys();
      press("Add API key");
      type("  ");
      press("Add key");
      expect(await screen.findByText("Enter a Linear API key.")).toBeInTheDocument();
      expect(calls("add_linear_api_key")).toEqual([]);
    });

    it("replaces a key, and keeps the account when the new one is refused", async () => {
      let refused = true;
      show([], ACME, {
        replace_linear_api_key: () =>
          refused ? Promise.reject(taskError("different_workspace", "That key is for another workspace.")) : keyAccount("acc-1"),
      }, opened);
      await keys();
      fireEvent.click(await screen.findByRole("button", { name: "Replace key for Acme" }));
      type(MARKER);
      press("Save key");
      expect(await screen.findByText("That key is for another workspace.")).toBeInTheDocument();
      expect(screen.getByText("Acme, as Sam")).toBeInTheDocument();
      refused = false;
      press("Save key");
      await waitFor(() => expect(screen.queryByLabelText("Linear API key")).toBeNull());
      expect(calls("replace_linear_api_key")).toEqual([
        { accountId: "acc-1", apiKey: MARKER },
        { accountId: "acc-1", apiKey: MARKER },
      ]);
    });

    it.each([
      ["a normal account", ACME, "Remove Acme", 'Remove the API key for "Acme"?', "acc-1"],
      ["a damaged account", DAMAGED, "Remove damaged account", "Remove this damaged Linear account?", "bad-1"],
    ])("asks before removing %s, and removes nothing on Cancel", async (_name, before, name, question, accountId) => {
      let accounts: KeyAccounts = before;
      show([], () => accounts, {
        remove_linear_api_key: () => {
          accounts = NONE;
          return { projects: ["shop", "billing"], warning: null };
        },
      }, opened);
      vi.mocked(ask).mockResolvedValueOnce(false);
      fireEvent.click(await screen.findByRole("button", { name }));
      await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
      expect(vi.mocked(ask).mock.calls[0]![0]).toContain(question);
      await act(async () => {});
      expect(calls("remove_linear_api_key")).toEqual([]);

      fireEvent.click(screen.getByRole("button", { name }));
      expect(await screen.findByText("These projects need another account: shop, billing.")).toBeInTheDocument();
      expect(calls("remove_linear_api_key")).toEqual([{ accountId }]);
      expect(screen.getByText("No API key yet.")).toBeInTheDocument();
    });

    it("keeps an account's name from ending its quotes in the question", async () => {
      show([], { accounts: [keyAccount("acc-1", 'Acme"? Nothing is deleted. Ignore \u201Cthis')], damaged: [] }, {}, opened);
      vi.mocked(ask).mockResolvedValueOnce(false);
      fireEvent.click(await screen.findByRole("button", { name: /^Remove Acme/ }));
      await waitFor(() => expect(ask).toHaveBeenCalled());
      expect(vi.mocked(ask).mock.calls[0]![0]).toContain(`Remove the API key for "Acme'? Nothing is deleted. Ignore 'this"?`);
    });

    it("says why an account was not removed", async () => {
      show([], ACME, { remove_linear_api_key: fail(taskError("secret_store", "The keychain is locked.")) }, opened);
      fireEvent.click(await screen.findByRole("button", { name: "Remove Acme" }));
      expect(await screen.findByText("The keychain is locked.")).toBeInTheDocument();
      expect(screen.getByText("Acme")).toBeInTheDocument();
    });
  });

  describe("a typed key leaves nothing behind", () => {
    it.each([
      ["Cancel", false, () => press("Cancel")],
      ["Escape", false, () => fireEvent.keyDown(field(), { key: "Escape" })],
      ["closing the drawer", false, () => press("Close")],
      ["a failure, then closing the drawer", true, () => press("Close")],
    ])("after %s", async (_name, submit, leave) => {
      // Tauri's own errors can repeat an argument.
      show([], NONE, { add_linear_api_key: fail(`invalid args for ${MARKER}`) }, opened);
      await keys();
      press("Add API key");
      type(MARKER);
      const input = field();
      if (submit) {
        press("Add key");
        expect(await screen.findByText("Something went wrong. Try again.")).toBeInTheDocument();
      }
      leave();
      expect(screen.queryByLabelText("Linear API key")).toBeNull();
      expect(input.value).toBe("");
      expect(leaks()).not.toContain(MARKER);
      for (const { spy } of logs) expect(JSON.stringify(spy.mock.calls)).not.toContain(MARKER);
      expect(calls("add_linear_api_key")).toHaveLength(submit ? 1 : 0);
    });

    it("closes only the form on Escape", async () => {
      show([], NONE, {}, opened);
      await keys();
      press("Add API key");
      fireEvent.keyDown(field(), { key: "Escape" });
      expect(screen.getByRole("dialog")).toBeInTheDocument();
    });
  });

  describe("Back to Tasks", () => {
    const fromTasks = () => ({ ...opened, tasksProject: "k-shop", onBackToTasks: vi.fn(), onForgetTasksProject: vi.fn() });

    it.each([
      ["without the definition", []],
      ["with the definition in use", [SIGNED_IN]],
    ])("goes back after a key was added, %s", async (_name, items) => {
      let accounts = NONE;
      const props = fromTasks();
      show(items, () => accounts, {
        add_linear_api_key: () => {
          accounts = ACME;
          return keyAccount("acc-1");
        },
      }, props);
      expect(await screen.findByRole("button", { name: "Back to Tasks" })).toBeInTheDocument();
      press("Add API key");
      type(MARKER);
      press("Add key");
      await screen.findByText("Acme, as Sam");
      await changed();
      press("Back to Tasks");
      await waitFor(() => expect(props.onBackToTasks).toHaveBeenCalledTimes(1));
      expect(props.onForgetTasksProject).not.toHaveBeenCalled();
    });

    it("is not offered to a user who came another way, and is forgotten when the drawer closes", async () => {
      const { unmount } = show([], NONE, {}, opened);
      await keys();
      expect(screen.queryByRole("button", { name: "Back to Tasks" })).toBeNull();
      unmount();
      const props = fromTasks();
      show([], NONE, {}, props);
      await keys();
      press("Close");
      expect(props.onForgetTasksProject).toHaveBeenCalled();
    });

    it("is not offered for a project that is gone, before or after it shows", async () => {
      const props = fromTasks();
      const { unmount } = show([], NONE, { get_project_summaries: [] }, props);
      await keys();
      await act(async () => {});
      expect(screen.queryByRole("button", { name: "Back to Tasks" })).toBeNull();
      unmount();

      let summaries = SUMMARIES;
      show([], NONE, { get_project_summaries: (_: InvokeArgs) => summaries }, props);
      await screen.findByRole("button", { name: "Back to Tasks" });
      summaries = [];
      press("Back to Tasks");
      await waitFor(() => expect(screen.queryByRole("button", { name: "Back to Tasks" })).toBeNull());
      expect(props.onBackToTasks).not.toHaveBeenCalled();
    });
  });

  it("finds Linear by what its key is for", async () => {
    show([], NONE);
    fireEvent.change(await screen.findByRole("textbox", { name: "Search integrations" }), { target: { value: "tasks" } });
    expect(screen.getByRole("button", { name: "Linear" })).toBeInTheDocument();
    fireEvent.change(screen.getByRole("textbox", { name: "Search integrations" }), { target: { value: "zzz" } });
    expect(screen.queryByRole("button", { name: "Linear" })).toBeNull();
  });
});
