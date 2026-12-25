import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import type { McpConnectionStatusEvent } from "../../components/McpConnectionBadge";
import type { Integration } from "../../lib/integrations";
import { setUi2 } from "../../lib/ui2";
import { account, connectionStatus, deferred, integration } from "../../test/integrationFixtures";
import Integrations from "./Integrations";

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
    check_mcp_server_connections: { statuses: {}, checking: [], run_id: null },
    ...routes,
  });
  const onBrowseDiscover = vi.fn();
  render(<Integrations onBrowseDiscover={onBrowseDiscover} initialIntegration={openId} />);
  return { onBrowseDiscover };
}

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string | RegExp) => screen.getByRole("button", { name });

describe.each([false, true])("Library > Integrations, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(ask).mockReset().mockResolvedValue(true);
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  it("says that none are installed, and offers nothing to browse", async () => {
    show([]);
    expect(await screen.findByRole("heading", { name: "No integrations yet" })).toBeInTheDocument();
    expect(screen.getByText(/arrive with an update to Automatic's library/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Browse integrations" })).toBeNull();
    expect(button("Check now")).toBeDisabled();
    expect(calls("check_mcp_server_connections")).toEqual([]);
  });

  it("sends the user to Discover when integrations exist but none is added", async () => {
    const { onBrowseDiscover } = show([integration()]);
    fireEvent.click(await screen.findByRole("button", { name: "Browse integrations" }));
    expect(onBrowseDiscover).toHaveBeenCalled();
    expect(screen.queryByText("Linear")).toBeNull();
  });

  it("shows a load in progress, then a failure that can be tried again", async () => {
    const first = deferred<Integration[]>();
    let reads = 0;
    show(() => (++reads === 1 ? first.promise : Promise.resolve([connected()])));
    expect(screen.getByText("Loading integrations…")).toBeInTheDocument();
    await act(async () => first.reject("disk error"));
    expect(screen.getByRole("alert")).toHaveTextContent("Integrations could not be loaded: disk error");
    expect(screen.queryByText("No integrations yet")).toBeNull();
    fireEvent.click(button("Try again"));
    expect(await screen.findByRole("button", { name: "Linear" })).toBeInTheDocument();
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
    expect(linear.getByText("Work, Side")).toBeInTheDocument();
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
    show([connected({ rules: ["linear-basics"] })], {}, "linear-id");
    const drawer = within(await screen.findByRole("dialog"));
    fireEvent.click(drawer.getByRole("tab", { name: "What's included" }));
    expect(drawer.getByText("How to move issues through their states")).toBeInTheDocument();
    expect(drawer.getByText("Linear basics")).toBeInTheDocument();
    expect(document.body.textContent).not.toContain("linear-id");
  });

  it("approves exactly the update that was shown", async () => {
    let update: Integration["update"] = { version: "1.1.0", changes: ["Adds a skill: triage."], digest: "sha-1" };
    show(() => [connected({ update })], { approve_integration_update: () => void (update = null) }, "linear-id");
    const review = within(await screen.findByRole("region", { name: "Update to review" }));
    expect(review.getByText("Review the update to Linear 1.1.0")).toBeInTheDocument();
    expect(review.getByText("Adds a skill: triage.")).toBeInTheDocument();
    expect(review.getByText("Version 1.0.0 stays in use until you approve this one.")).toBeInTheDocument();
    fireEvent.click(review.getByRole("button", { name: "Approve update" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Update to review" })).toBeNull());
    expect(calls("approve_integration_update")).toEqual([{ id: "linear-id", digest: "sha-1" }]);
  });

  it("keeps the update and says why when approving fails", async () => {
    show(
      [connected({ update: { version: "1.1.0", changes: [], digest: "sha-1" } })],
      { approve_integration_update: () => Promise.reject("The update changed.") },
      "linear-id",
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
          return connections[1];
        },
      },
      "linear-id",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Connect another account" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value: "Side" } });
    fireEvent.click(button("Connect"));
    expect(await screen.findByRole("button", { name: "Disconnect Side" })).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Account name" })).toBeNull();
    expect(calls("connect_integration")).toEqual([{ id: "linear-id", label: "Side" }]);
  });

  it("signs in again to an expired account, and can stop waiting", async () => {
    const signIn = deferred<void>();
    let state = connectionStatus("token_expired", "The sign-in has expired.");
    show(
      () => [connected({ connections: [account("acc-1", "Work", { status: state })] })],
      { sign_in_integration: () => signIn.promise },
      "linear-id",
    );
    expect(await screen.findByText("The sign-in has expired.")).toBeInTheDocument();
    fireEvent.click(button("Sign in again to Work"));
    expect(calls("sign_in_integration")).toEqual([{ connectionId: "acc-1" }]);
    expect(screen.getByRole("status")).toHaveTextContent("Waiting for the browser…");
    fireEvent.click(button("Cancel"));
    expect(button("Sign in again to Work")).toBeInTheDocument();
    // The user finished in the browser anyway, so the account works.
    state = connectionStatus("signed_in");
    await act(async () => signIn.resolve());
    await waitFor(() => expect(screen.queryByRole("button", { name: "Sign in again to Work" })).toBeNull());
  });

  it("shows why signing in again failed", async () => {
    show(
      [connected({ connections: [account("acc-1", "Work", { status: connectionStatus("sign_in_needed") })] })],
      { sign_in_integration: () => Promise.reject("denied") },
      "linear-id",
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
      "linear-id",
    );
    vi.mocked(ask).mockResolvedValue(false);
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect Work" }));
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain("web and api use this account.");
    expect(vi.mocked(ask).mock.calls[0]![0]).not.toContain("vendor");
    expect(calls("disconnect_integration")).toEqual([]);

    vi.mocked(ask).mockResolvedValue(true);
    fireEvent.click(button("Disconnect Side"));
    await waitFor(() => expect(calls("disconnect_integration")).toEqual([{ connectionId: "acc-2" }]));
    expect(vi.mocked(ask).mock.calls[1]![0]).toContain("vendor uses this account.");
    expect(vi.mocked(ask).mock.calls[1]![0]).toContain("The MCP server linear-vt stays, but it is signed out.");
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
      "linear-id",
    );
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect Work" }));
    await waitFor(() => expect(ask).toHaveBeenCalled());
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain("site · a/site and site · b/site use this account.");
  });

  it("renames an account, and Escape only closes the field", async () => {
    show([connected()], { rename_integration_connection: null }, "linear-id");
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
    show([connected()], { attach_integration_to_project: null }, "linear-id");
    fireEvent.click(await screen.findByRole("tab", { name: "Projects" }));
    await waitFor(() => expect(button("Project to add this integration to")).toBeEnabled());
    fireEvent.click(button("Project to add this integration to"));
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Add to project…", "api"]);
    fireEvent.click(screen.getByRole("option", { name: "api" }));
    fireEvent.click(button("Add"));
    await waitFor(() =>
      expect(calls("attach_integration_to_project")).toEqual([
        { projectName: "k-api", id: "linear-id", connectionId: null },
      ]),
    );
  });

  it("asks which account a project uses when there are several", async () => {
    show(
      [connected({ connections: [account("acc-1", "Work"), account("acc-2", "Side")] })],
      { attach_integration_to_project: null },
      "linear-id",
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
        { projectName: "k-api", id: "linear-id", connectionId: "acc-2" },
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
      "linear-id",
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
      expect(calls("detach_integration_from_project")).toEqual([{ projectName: "k-web", id: "linear-id" }]),
    );
  });
});
