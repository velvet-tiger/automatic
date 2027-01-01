import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import type { McpConnectionStatusEvent } from "../../components/McpConnectionBadge";
import type { Integration } from "../../lib/integrations";
import { resetSignIns } from "../../lib/integrationSignIns";
import { resetIntegrationChanges } from "../../lib/projectIntegrationChanges";
import { PROJECT_SWEEP_EVENT } from "../../lib/projectSweeps";
import { setUi2 } from "../../lib/ui2";
import { INTEGRATIONS_CHANGED_EVENT } from "../../lib/useIntegrations";
import { account, ATTEMPT_ID, connectionStatus, connectReply, deferred, integration as fixture } from "../../test/integrationFixtures";
import Integrations from "./Integrations";

/** The fixture with the id Linear has in the library, so the page's own Linear row stands aside. */
const integration = (overrides: Partial<Integration> = {}) => fixture({ id: "linear", ...overrides });

const SUMMARIES = [
  { local_key: "k-web", id: "1", name: "web", directory: "/work/web" },
  { local_key: "k-api", id: "2", name: "api", directory: "/work/api" },
  { local_key: "k-old", id: "3", name: "old", directory: "/work/old", archived: true },
  { local_key: "k-ro", id: "4", name: "vendor", directory: "/work/vendor", read_only: true },
];

const connected = (overrides: Partial<Integration> = {}) =>
  integration({
    connections: [account("acc-1", "Work")],
    projects: [{ name: "web", local_key: "k-web", connection_id: "acc-1" }],
    ...overrides,
  });

function show(items: Integration[] | InvokeRoute, routes: Record<string, InvokeRoute> = {}, openId?: string) {
  mockInvoke({
    list_integrations: items,
    get_project_summaries: SUMMARIES,
    list_linear_key_accounts: { accounts: [], damaged: [] },
    check_mcp_server_connections: { statuses: {}, checking: [], run_id: null },
    ...routes,
  });
  const onBrowseDiscover = vi.fn();
  render(<Integrations onBrowseDiscover={onBrowseDiscover} initialIntegration={openId} />);
  return { onBrowseDiscover };
}

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string | RegExp) => screen.getByRole("button", { name });

/** Sends a Tauri event to every listener the page has added. */
function send(event: string, payload: unknown) {
  for (const [name, listener] of vi.mocked(listen).mock.calls) {
    if (name === event) (listener as (message: { payload: unknown }) => void)({ payload });
  }
}

describe.each([false, true])("Library > Integrations, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(ask).mockReset().mockResolvedValue(true);
    act(() => setUi2(ui2));
  });
  afterEach(() => {
    cleanup();
    vi.mocked(listen).mockClear();
    resetSignIns();
    resetIntegrationChanges();
    setUi2(false);
  });

  it("says that none are installed, and offers nothing to browse", async () => {
    show([]);
    expect(await screen.findByRole("button", { name: "Linear" })).toBeInTheDocument();
    expect(screen.getByText(/arrive with an update to Automatic's library/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Browse integrations" })).toBeNull();
    expect(button("Check now")).toBeDisabled();
    expect(calls("check_mcp_server_connections")).toEqual([]);
  });

  it("sends the user to Discover when integrations exist but none is added", async () => {
    const { onBrowseDiscover } = show([integration()]);
    fireEvent.click(await screen.findByRole("button", { name: "Browse integrations" }));
    expect(onBrowseDiscover).toHaveBeenCalled();
    // The page's own row, which holds the API keys of Tasks.
    expect(screen.getAllByText("Linear")).toHaveLength(1);
    expect(screen.getByText("No API key yet")).toBeInTheDocument();
  });

  it("shows a load in progress, then a failure that can be tried again", async () => {
    const first = deferred<Integration[]>();
    let reads = 0;
    show(() => (++reads === 1 ? first.promise : Promise.resolve([connected()])));
    expect(screen.getByText("Loading integrations…")).toBeInTheDocument();
    await act(async () => first.reject("disk error"));
    expect(screen.getByRole("alert")).toHaveTextContent("Integrations could not be loaded: disk error");
    expect(screen.queryByText(/arrive with an update/)).toBeNull();
    fireEvent.click(button("Try again"));
    expect(await screen.findByText(/^Browser sign-in: Work/)).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Linear" })).toHaveLength(1);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("lists accounts, contents, projects and what needs attention", async () => {
    show([
      connected({
        connections: [account("a", "Work"), account("b", "Side", { status: connectionStatus("token_expired") })],
        update: { version: "1.1.0", changes: [], digest: "d" },
      }),
      integration({ id: "n", name: "Notion", projects: [{ name: "web", local_key: "k-web", connection_id: null }] }),
    ]);
    const linear = within((await screen.findByRole("button", { name: "Linear" })).closest("tr")!);
    expect(linear.getByText("Browser sign-in: Work, Side · No API key yet")).toBeInTheDocument();
    expect(linear.getByText("Token expired")).toBeInTheDocument();
    expect(linear.getByText("Update to review")).toBeInTheDocument();
    expect(linear.getByText("1 MCP server, 1 skill")).toBeInTheDocument();
    expect(linear.getByRole("cell", { name: "1" })).toBeInTheDocument();
    const notion = within(button("Notion").closest("tr")!);
    expect(notion.getByText("Needs connecting")).toBeInTheDocument();
    expect(notion.getByText("No account")).toBeInTheDocument();

    fireEvent.change(screen.getByRole("textbox", { name: "Search integrations" }), { target: { value: "zzz" } });
    expect(screen.getByText('No integrations match "zzz".')).toBeInTheDocument();
  });

  it("checks every account on Check now, and shows a result when it arrives", async () => {
    show([connected()]);
    await screen.findByRole("button", { name: "Linear" });
    await waitFor(() => expect(calls("check_mcp_server_connections")).toEqual([{ force: false }]));
    fireEvent.click(button("Check now"));
    await waitFor(() => expect(calls("check_mcp_server_connections")).toEqual([{ force: false }, { force: true }]));

    const heard = vi.mocked(listen).mock.calls.filter(([event]) => event === "mcp-connection-status");
    const listener = heard[heard.length - 1]![1] as (event: { payload: McpConnectionStatusEvent }) => void;
    act(() => listener({ payload: { name: "server-acc-1", result: connectionStatus("token_rejected") } }));
    expect(screen.getByText("Token rejected")).toBeInTheDocument();
  });

  it("opens the integration it was asked for, and shows everything in it", async () => {
    show([connected({ id: "secret-id", rules: ["linear-basics"] })], {}, "secret-id");
    const drawer = within(await screen.findByRole("dialog"));
    fireEvent.click(drawer.getByRole("tab", { name: "What's included" }));
    expect(drawer.getByText("How to move issues through their states")).toBeInTheDocument();
    expect(drawer.getByText("Linear basics")).toBeInTheDocument();
    expect(document.body.textContent).not.toContain("secret-id");
  });

  it("approves exactly the update that was shown", async () => {
    let update: Integration["update"] = { version: "1.1.0", changes: ["Adds a skill: triage."], digest: "sha-1" };
    show(() => [connected({ update })], { approve_integration_update: () => void (update = null) }, "linear");
    const review = within(await screen.findByRole("region", { name: "Update to review" }));
    expect(review.getByText("Review the update to Linear 1.1.0")).toBeInTheDocument();
    expect(review.getByText("Adds a skill: triage.")).toBeInTheDocument();
    expect(review.getByText("Version 1.0.0 stays in use until you approve this one.")).toBeInTheDocument();
    fireEvent.click(review.getByRole("button", { name: "Approve update" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Update to review" })).toBeNull());
    expect(calls("approve_integration_update")).toEqual([{ id: "linear", digest: "sha-1" }]);
  });

  it("keeps the update and says why when approving fails", async () => {
    show(
      [connected({ update: { version: "1.1.0", changes: [], digest: "sha-1" } })],
      { approve_integration_update: () => Promise.reject("The update changed.") },
      "linear",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Approve update" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The update was not approved: The update changed.");
    expect(button("Approve update")).toBeEnabled();
  });

  it("connects another account from the drawer", async () => {
    const connections = [account("acc-1", "Work")];
    show(
      () => [connected({ connections: [...connections] })],
      {
        connect_integration: () => {
          connections.push(account("acc-2", "Side"));
          return connectReply(connections[1]!);
        },
      },
      "linear",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Connect another account" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value: "Side" } });
    fireEvent.click(button("Connect"));
    expect(await screen.findByRole("button", { name: "Disconnect Side" })).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Account name" })).toBeNull();
    expect(calls("connect_integration")).toEqual([
      { id: "linear", label: "Side", attemptId: expect.stringMatching(ATTEMPT_ID) },
    ]);
  });

  it.each([
    ["changes", INTEGRATIONS_CHANGED_EVENT, null],
    ["a project sweep ends", PROJECT_SWEEP_EVENT, { finished: true }],
  ])("reads accounts and projects again when %s", async (_, event, payload) => {
    let items = [connected()];
    show(() => items);
    await screen.findByText(/^Browser sign-in: Work ·/);
    items = [
      connected({
        connections: [account("acc-1", "Work"), account("acc-2", "Side")],
        projects: ["k-web", "k-api"].map((key) => ({ name: key, local_key: key, connection_id: "acc-1" })),
      }),
    ];
    act(() => send(event, payload));
    expect(await screen.findByText(/^Browser sign-in: Work, Side ·/)).toBeInTheDocument();
    expect(screen.getByRole("cell", { name: "2" })).toBeInTheDocument();
  });

  it.each(["finishes", "fails", "is cancelled"])("keeps a sign-in that %s after the drawer closed", async (end) => {
    const signIn = deferred<unknown>();
    let connections = [account("acc-1", "Work")];
    show(
      () => [connected({ connections })],
      {
        connect_integration: () => signIn.promise,
        cancel_integration_sign_in: { recorded_connection_id: null },
      },
      "linear",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Connect another account" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value: "Side" } });
    fireEvent.click(button("Connect"));
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const reopen = async () => {
      fireEvent.click(button("Linear"));
      return within(await screen.findByRole("dialog"));
    };

    if (end === "finishes") {
      connections = [...connections, account("acc-2", "Side")];
      await act(async () => signIn.resolve(connectReply(connections[1]!)));
      expect((await reopen()).getByRole("button", { name: "Disconnect Side" })).toBeInTheDocument();
      expect(screen.queryByRole("alert")).toBeNull();
      expect(button("Connect another account")).toBeInTheDocument();
    } else if (end === "fails") {
      await act(async () => signIn.reject("denied"));
      expect(screen.getByRole("alert")).toHaveTextContent("Your Linear account could not be connected: denied");
      expect((await reopen()).getByRole("alert")).toHaveTextContent("denied");
      expect(screen.getAllByRole("alert")).toHaveLength(1);
    } else {
      const drawer = await reopen();
      expect(drawer.getByRole("button", { name: "Waiting for the browser…" })).toBeDisabled();
      expect(drawer.getByRole("textbox", { name: "Account name" })).toHaveValue("Side");
      fireEvent.click(drawer.getByRole("button", { name: "Cancel" }));
      expect(await drawer.findByText(/No account was added\./)).toBeInTheDocument();
      expect(calls("cancel_integration_sign_in")).toHaveLength(1);
    }
  });

  it("does not disconnect or sign in twice while a sign-in waits for the account", async () => {
    const signIn = deferred<void>();
    show(
      [
        connected({
          connections: [
            account("acc-1", "Work", { status: connectionStatus("token_expired") }),
            account("acc-2", "Side"),
          ],
        }),
      ],
      { sign_in_integration: () => signIn.promise },
      "linear",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Sign in again to Work" }));
    expect(button("Disconnect Work")).toBeDisabled();
    expect(button("Disconnect Side")).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Sign in again to Work" })).toBeNull();
    await act(async () => signIn.reject("denied"));
    expect(button("Disconnect Work")).toBeEnabled();
  });

  it.each([
    [null, "Sign in again to Work"],
    ["acc-1", null],
  ])("stops signing in again when the engine recorded %s", async (recorded, offered) => {
    const signIn = deferred<void>();
    let state = connectionStatus("token_expired", "The sign-in has expired.");
    show(
      () => [connected({ connections: [account("acc-1", "Work", { status: state })] })],
      {
        sign_in_integration: () => signIn.promise,
        cancel_integration_sign_in: () => {
          if (recorded) state = connectionStatus("signed_in");
          return { recorded_connection_id: recorded };
        },
      },
      "linear",
    );
    expect(await screen.findByText("The sign-in has expired.")).toBeInTheDocument();
    fireEvent.click(button("Sign in again to Work"));
    const attemptId = expect.stringMatching(ATTEMPT_ID);
    expect(calls("sign_in_integration")).toEqual([{ connectionId: "acc-1", attemptId }]);
    expect(screen.getByRole("status")).toHaveTextContent("Waiting for the browser…");
    fireEvent.click(button("Cancel"));
    await waitFor(() => expect(screen.queryByText(/Waiting for the browser|Cancelling/)).toBeNull());
    expect(calls("cancel_integration_sign_in")).toEqual([{ attemptId }]);
    expect(calls("disconnect_integration")).toEqual([]);
    if (offered) {
      expect(button(offered)).toBeInTheDocument();
      return;
    }
    expect(screen.queryByRole("button", { name: "Sign in again to Work" })).toBeNull();
    expect(screen.getByRole("status")).toHaveTextContent("had already finished, so the Work account is signed in.");
  });

  it("shows why signing in again failed", async () => {
    show(
      [connected({ connections: [account("acc-1", "Work", { status: connectionStatus("sign_in_needed") })] })],
      { sign_in_integration: () => Promise.reject("denied") },
      "linear",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Sign in again to Work" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The Work account could not be signed in: denied");
    expect(button("Sign in again to Work")).toBeInTheDocument();
  });

  it("names the projects before disconnecting an account they use", async () => {
    show(
      [
        connected({
          connections: [account("acc-1", "Work"), account("acc-2", "Side", { adopted: true, server: "linear-vt" })],
          projects: [
            { name: "web", local_key: "k-web", connection_id: "acc-1" },
            { name: "api", local_key: "k-api", connection_id: "acc-1" },
            { name: "vendor", local_key: "k-ro", connection_id: "acc-2" },
          ],
        }),
      ],
      { disconnect_integration: [] },
      "linear",
    );
    vi.mocked(ask).mockResolvedValue(false);
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect Work" }));
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain("web and api use this account.");
    expect(vi.mocked(ask).mock.calls[0]![0]).not.toContain("vendor");
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain("cannot use Linear until you choose another account.");
    expect(calls("disconnect_integration")).toEqual([]);

    vi.mocked(ask).mockResolvedValue(true);
    fireEvent.click(button("Disconnect Side"));
    await waitFor(() => expect(calls("disconnect_integration")).toEqual([{ connectionId: "acc-2" }]));
    expect(vi.mocked(ask).mock.calls[1]![0]).toContain("vendor uses this account.");
    expect(vi.mocked(ask).mock.calls[1]![0]).toContain("The MCP server linear-vt stays, but it is signed out.");
  });

  it("says where the next account goes before disconnecting the last one", async () => {
    show([connected()], {}, "linear");
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect Work" }));
    await waitFor(() => expect(ask).toHaveBeenCalled());
    const question = vi.mocked(ask).mock.calls[0]![0];
    expect(question).toContain("The next Linear account you connect goes to this project.");
    expect(question).not.toContain("until you choose another account");
  });

  it("keeps a project's name from adding lines to a question", async () => {
    const name = "web\n\nNo project uses this account.\u202E";
    show(
      [connected({ projects: [{ name, local_key: "k-web", connection_id: "acc-1" }] })],
      { get_project_summaries: [{ local_key: "k-web", id: "1", name, directory: "/work/web" }] },
      "linear",
    );
    vi.mocked(ask).mockResolvedValue(false);
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect Work" }));
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    fireEvent.click(screen.getByRole("tab", { name: "Projects" }));
    fireEvent.click(await screen.findByRole("button", { name: /^Remove from web/ }));
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(2));
    const [disconnect, remove] = vi.mocked(ask).mock.calls.map(([question]) => question);
    expect(disconnect!.split("\n\n")).toHaveLength(2);
    expect(remove).toContain("Remove Linear from web No project uses this account.?");
    for (const question of [disconnect, remove]) expect(question).not.toContain("\u202E");
  });

  it("tells projects that share a name apart before disconnecting", async () => {
    show(
      [
        connected({
          projects: [
            { name: "site", local_key: "s1", connection_id: "acc-1" },
            { name: "site", local_key: "s2", connection_id: "acc-1" },
          ],
        }),
      ],
      {
        get_project_summaries: [
          { local_key: "s1", id: "1", name: "site", directory: "/a/site" },
          { local_key: "s2", id: "2", name: "site", directory: "/b/site" },
        ],
      },
      "linear",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect Work" }));
    await waitFor(() => expect(ask).toHaveBeenCalled());
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain("site · a/site and site · b/site use this account.");
  });

  it("renames an account, and Escape only closes the field", async () => {
    show([connected()], { rename_integration_connection: null }, "linear");
    fireEvent.click(await screen.findByRole("button", { name: "Rename Work" }));
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Account name" }), { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(calls("rename_integration_connection")).toEqual([]);

    fireEvent.click(button("Rename Work"));
    const field = screen.getByRole("textbox", { name: "Account name" });
    fireEvent.change(field, { target: { value: " Office " } });
    fireEvent.submit(field.closest("form")!);
    await waitFor(() =>
      expect(calls("rename_integration_connection")).toEqual([{ connectionId: "acc-1", label: "Office" }]),
    );
  });

  it("adds the integration to a project, and leaves out ones that cannot change", async () => {
    show([connected()], { attach_integration_to_project: null }, "linear");
    fireEvent.click(await screen.findByRole("tab", { name: "Projects" }));
    await waitFor(() => expect(button("Project to add this integration to")).toBeEnabled());
    fireEvent.click(button("Project to add this integration to"));
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Add to project…", "api"]);
    fireEvent.click(screen.getByRole("option", { name: "api" }));
    expect(screen.getByText("Uses the Work account", { selector: "span" })).toBeInTheDocument();
    fireEvent.click(button("Add"));
    await waitFor(() =>
      expect(calls("attach_integration_to_project")).toEqual([
        { projectName: "k-api", id: "linear", connectionId: "acc-1" },
      ]),
    );
  });

  it("shows on the Projects tab that the projects did not load, and loads them again", async () => {
    let reads = 0;
    show([connected()], { get_project_summaries: () => (++reads === 1 ? Promise.reject("disk error") : SUMMARIES) }, "linear");
    fireEvent.click(await screen.findByRole("tab", { name: "Projects" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Projects could not be loaded: disk error");
    expect(screen.queryByText("Loading projects…")).toBeNull();
    fireEvent.click(button("Try again"));
    await waitFor(() => expect(button("Project to add this integration to")).toBeEnabled());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("turns off only the project that changes, until its command ends", async () => {
    const running = deferred<void>();
    let reads = 0;
    const items = [
      connected({
        projects: [
          { name: "web", local_key: "k-web", connection_id: "acc-1" },
          { name: "api", local_key: "k-api", connection_id: "acc-1" },
        ],
      }),
    ];
    show(
      // The list never loads again after the first time.
      () => (reads++ === 0 ? items : new Promise(() => {})),
      { detach_integration_from_project: () => running.promise },
      "linear",
    );
    fireEvent.click(await screen.findByRole("tab", { name: /Projects/ }));
    fireEvent.click(await screen.findByRole("button", { name: /^Remove from web/ }));
    await waitFor(() => expect(button(/^Remove from web/)).toBeDisabled());
    expect(button(/^Remove from api/)).toBeEnabled();
    await act(async () => running.reject("The folder is missing."));
    expect(button(/^Remove from web/)).toBeEnabled();
    expect(screen.getByRole("alert")).toHaveTextContent("Linear could not be removed from the project: The folder is missing.");
  });

  it("asks which account a project uses when there are several", async () => {
    show(
      [connected({ connections: [account("acc-1", "Work"), account("acc-2", "Side")] })],
      { attach_integration_to_project: null },
      "linear",
    );
    fireEvent.click(await screen.findByRole("tab", { name: "Projects" }));
    await waitFor(() => expect(button("Project to add this integration to")).toBeEnabled());
    fireEvent.click(button("Project to add this integration to"));
    fireEvent.click(screen.getByRole("option", { name: "api" }));
    expect(button("Add")).toBeDisabled();
    fireEvent.click(button("Account the project uses"));
    fireEvent.click(screen.getByRole("option", { name: "Side" }));
    fireEvent.click(button("Add"));
    await waitFor(() =>
      expect(calls("attach_integration_to_project")).toEqual([
        { projectName: "k-api", id: "linear", connectionId: "acc-2" },
      ]),
    );
  });

  it("removes it from a project, but not from a read-only or archived one", async () => {
    show(
      [
        connected({
          projects: [
            { name: "web", local_key: "k-web", connection_id: "acc-1" },
            { name: "old", local_key: "k-old", connection_id: "acc-1" },
            { name: "vendor", local_key: "k-ro", connection_id: null },
          ],
        }),
      ],
      { detach_integration_from_project: null },
      "linear",
    );
    fireEvent.click(await screen.findByRole("tab", { name: "Projects" }));
    expect(await screen.findByText("Archived")).toBeInTheDocument();
    expect(screen.getByText("Read-only")).toBeInTheDocument();
    expect(screen.getByText("Needs connecting")).toBeInTheDocument();
    expect(screen.getAllByText("Uses the Work account")).toHaveLength(2);
    expect(screen.queryByRole("button", { name: "Remove from old" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Remove from vendor" })).toBeNull();
    fireEvent.click(button("Remove from web"));
    await waitFor(() =>
      expect(calls("detach_integration_from_project")).toEqual([{ projectName: "k-web", id: "linear" }]),
    );
  });
});
