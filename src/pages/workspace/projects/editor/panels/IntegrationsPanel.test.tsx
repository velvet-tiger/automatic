import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../../../../test/tauriMock";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps } from "react";
import { setUi2 } from "../../../../../lib/ui2";
import type { Integration } from "../../../../../lib/integrations";
import { resetSignIns } from "../../../../../lib/integrationSignIns";
import { resetIntegrationChanges } from "../../../../../lib/projectIntegrationChanges";
import { account, ATTEMPT_ID, connectionStatus, deferred, integration } from "../../../../../test/integrationFixtures";
import { emptyProject } from "../../helpers";
import type { Project } from "../../types";
import { IntegrationsPanel } from "./IntegrationsPanel";

const WORK = account("acc-1", "Work");
const SIDE = account("acc-2", "Side");
const USED: Partial<Project> = { integrations: ["linear-id"], local_integration_accounts: { "linear-id": "acc-1" } };
const usedBy = (connectionId: string | null) => [{ name: "web", local_key: "k-web", connection_id: connectionId }];
const ASKED: Partial<Project> = { integrations: ["linear-id"], pending_integrations: ["linear-id"] };

function show({
  items = [integration({ connections: [WORK] })],
  project = {},
  routes = {},
  error = null,
  ...props
}: {
  items?: Integration[] | null;
  project?: Partial<Project>;
  routes?: Record<string, InvokeRoute>;
  error?: string | null;
} & Partial<Omit<ComponentProps<typeof IntegrationsPanel>, "project" | "integrations">> = {}) {
  mockInvoke({ read_project: JSON.stringify({ name: "web" }), ...routes });
  const reload = vi.fn(async () => {});
  const onOpenInLibrary = vi.fn();
  const onOpenInDiscover = vi.fn();
  render(
    <IntegrationsPanel
      project={{ ...emptyProject("web"), ...project }}
      projectKey="k-web"
      integrations={{ items, error, reload }}
      readOnly={false}
      archived={false}
      dirty={false}
      onOpenInLibrary={onOpenInLibrary}
      onOpenInDiscover={onOpenInDiscover}
      {...props}
    />,
  );
  return { reload, onOpenInLibrary, onOpenInDiscover };
}

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string | RegExp) => screen.getByRole("button", { name });

describe.each([false, true])("Project > Integrations, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    act(() => setUi2(ui2));
  });
  afterEach(() => {
    cleanup();
    resetSignIns();
    resetIntegrationChanges();
    setUi2(false);
  });

  it("says so when no integration is installed, while loading, and when loading failed", () => {
    show({ items: [] });
    expect(screen.getByText(/No integrations yet\. The first ones arrive/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add from Library" })).toBeNull();

    show({ items: null });
    expect(screen.getByText("Loading integrations…")).toBeInTheDocument();

    const { reload } = show({ items: null, error: "Integrations could not be loaded: disk error" });
    expect(screen.getByRole("alert")).toHaveTextContent("disk error");
    fireEvent.click(button("Try again"));
    expect(reload).toHaveBeenCalled();
  });

  it("adds an integration with one account", async () => {
    const { reload } = show({ items: [integration({ connections: [WORK] }), integration({ id: "x", name: "Notion" })] });
    fireEvent.click(button("Add from Library"));
    // Notion has no account and no project, so it is not in the library yet.
    expect(screen.queryByText("Notion")).toBeNull();
    expect(button(/^Linear/)).toHaveTextContent("Uses the Work account");
    fireEvent.click(button(/^Linear/));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    // Focus comes back once the menu button is on again.
    await waitFor(() => expect(button("Add from Library")).toHaveFocus());
    expect(calls("attach_integration_to_project")).toEqual([
      { projectName: "k-web", id: "linear-id", connectionId: "acc-1" },
    ]);
  });

  it("asks which account to use when there are several", async () => {
    show({ items: [integration({ connections: [WORK, SIDE] })] });
    fireEvent.click(button("Add from Library"));
    fireEvent.click(screen.getByText("Linear"));
    expect(calls("attach_integration_to_project")).toEqual([]);
    const accounts = screen.getByRole("group", { name: "Which Linear account should this project use?" });
    expect(accounts).toContainElement(document.activeElement as HTMLElement);
    expect(document.activeElement).toHaveTextContent("Work");
    fireEvent.click(screen.getByText("Side"));
    await waitFor(() =>
      expect(calls("attach_integration_to_project")).toEqual([
        { projectName: "k-web", id: "linear-id", connectionId: "acc-2" },
      ]),
    );
  });

  it("leads to Discover from the menu", () => {
    const { onOpenInDiscover } = show({ project: USED });
    fireEvent.click(button("Add from Library"));
    expect(screen.getByText("All integrations already added.")).toBeInTheDocument();
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    expect(screen.queryByText("All integrations already added.")).toBeNull();
    expect(button("Add from Library")).toHaveFocus();
    fireEvent.click(button("Add from Library"));
    fireEvent.click(button("Browse integrations"));
    expect(onOpenInDiscover).toHaveBeenCalledWith(null);
  });

  it("does not call everything added when nothing is connected yet", () => {
    show({ items: [integration()] });
    fireEvent.click(button("Add from Library"));
    expect(screen.getByText(/Some integrations are not connected yet/)).toBeInTheDocument();
    expect(screen.queryByText("All integrations already added.")).toBeNull();
    expect(button("Browse integrations")).toBeInTheDocument();
  });

  it("adds an integration that has no account without naming one", async () => {
    show({ items: [integration({ projects: [{ name: "api", local_key: "k-api", connection_id: null }] })] });
    fireEvent.click(button("Add from Library"));
    expect(button(/^Linear/)).toHaveTextContent("No account is connected yet");
    fireEvent.click(button(/^Linear/));
    await waitFor(() => expect(calls("attach_integration_to_project")).toHaveLength(1));
    expect(calls("attach_integration_to_project")[0]).toEqual({ projectName: "k-web", id: "linear-id", connectionId: null });
  });

  it("goes by the engine's account, not the one chosen here", () => {
    // The Work account's server points somewhere else now, so the engine gives the project nothing.
    show({ items: [integration({ connections: [WORK], projects: usedBy(null) })], project: USED });
    expect(screen.getByText("Needs connecting")).toBeInTheDocument();
    expect(screen.queryByText("Signed in")).toBeNull();
    expect(screen.getByText(/The Work account no longer connects to Linear/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /no longer connects/ }));
    expect(button("Linear account")).toHaveTextContent("Choose an account…");
  });

  it("changes the account, opens the library and removes the integration", async () => {
    const { onOpenInLibrary, reload } = show({
      items: [integration({ connections: [WORK, SIDE], projects: usedBy("acc-1") })],
      project: USED,
    });
    expect(screen.getByText("Work · 1 MCP server, 1 skill")).toBeInTheDocument();
    expect(screen.getByText("Signed in")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Work ·/ }));
    expect(screen.getByText("Only on this computer. Teammates choose their own.")).toBeInTheDocument();
    expect(screen.getByText("linear-workflow")).toBeInTheDocument();
    fireEvent.click(button("Open in Library"));
    expect(onOpenInLibrary).toHaveBeenCalledWith("linear-id");

    fireEvent.click(button("Linear account"));
    fireEvent.click(screen.getByRole("option", { name: "Side" }));
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(calls("set_project_integration_account")).toEqual([
      { projectName: "k-web", id: "linear-id", connectionId: "acc-2" },
    ]);

    await waitFor(() => expect(button("Remove Linear")).toBeEnabled());
    fireEvent.click(button("Remove Linear"));
    await waitFor(() => expect(reload).toHaveBeenCalledTimes(2));
    expect(calls("detach_integration_from_project")).toEqual([{ projectName: "k-web", id: "linear-id" }]);
  });

  it("asks for an account when none is connected", () => {
    const { onOpenInDiscover } = show({ items: [integration()], project: { integrations: ["linear-id"] } });
    expect(screen.getByText("Needs connecting")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Linear 1 MCP|Linear1 MCP/ }));
    fireEvent.click(button("Connect account"));
    expect(onOpenInDiscover).toHaveBeenCalledWith("linear-id");
  });

  it("offers a new sign-in for an expired account", async () => {
    const expired = { ...WORK, status: connectionStatus("token_expired") };
    show({
      items: [integration({ connections: [expired], projects: usedBy("acc-1") })],
      project: USED,
      routes: { sign_in_integration: () => Promise.reject("denied") },
    });
    expect(screen.getByText("Token expired")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Work ·/ }));
    fireEvent.click(button("Sign in again to Work"));
    expect(await screen.findByRole("alert")).toHaveTextContent("The Work account could not be signed in: denied");
    expect(calls("sign_in_integration")).toEqual([
      { connectionId: "acc-1", attemptId: expect.stringMatching(ATTEMPT_ID) },
    ]);
  });

  it("accepts a request from the repository", async () => {
    const { reload } = show({ project: ASKED });
    expect(screen.getByText("This repository asks to use Linear.")).toBeInTheDocument();
    expect(
      screen.getByText(
        "It adds 1 MCP server and 1 skill. Agents connect to mcp.linear.app. Nothing is set up until you accept.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Uses the Work account")).toBeInTheDocument();
    expect(screen.getByText("This project uses no integrations.")).toBeInTheDocument();
    fireEvent.click(button("Use Linear"));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(calls("attach_integration_to_project")).toEqual([
      { projectName: "k-web", id: "linear-id", connectionId: "acc-1" },
    ]);
  });

  it("accepts a request only once an account is chosen from several", async () => {
    show({ items: [integration({ connections: [WORK, SIDE] })], project: ASKED });
    expect(button("Use Linear")).toBeDisabled();
    fireEvent.click(button("Linear account to use"));
    fireEvent.click(screen.getByRole("option", { name: "Work" }));
    fireEvent.click(button("Use Linear"));
    await waitFor(() =>
      expect(calls("attach_integration_to_project")).toEqual([
        { projectName: "k-web", id: "linear-id", connectionId: "acc-1" },
      ]),
    );
  });

  it("ignores a request", async () => {
    const { reload } = show({ project: ASKED });
    fireEvent.click(button("Ignore"));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(calls("ignore_project_integration")).toEqual([{ projectName: "k-web", id: "linear-id" }]);
    expect(calls("attach_integration_to_project")).toEqual([]);
  });

  it("keeps an ignored request in reach", async () => {
    show({ project: { ...ASKED, local_ignored_integrations: ["linear-id"] } });
    expect(screen.queryByText("This repository asks to use Linear.")).toBeNull();
    expect(screen.getByText(/You ignored it on this computer/)).toBeInTheDocument();
    fireEvent.click(button("Use Linear"));
    await waitFor(() => expect(calls("attach_integration_to_project")).toHaveLength(1));
  });

  it.each([
    [{ readOnly: true }, "This project is read-only, so its integrations cannot be changed."],
    [{ archived: true }, "This project is archived. Unarchive it to change its integrations."],
  ])("changes nothing in a project with %o", (state, reason) => {
    show({
      items: [integration({ connections: [WORK], projects: usedBy("acc-1") }), integration({ id: "s", name: "Sentry", connections: [SIDE] })],
      project: { ...USED, integrations: ["linear-id", "s"], pending_integrations: ["s"] },
      ...state,
    });
    expect(screen.getByText(reason)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add from Library" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Remove Linear" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Use Sentry" })).toBeNull();
    expect(button("Ignore")).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Work ·/ }));
    expect(button("Linear account")).toBeDisabled();
  });

  it.each(["unsaved edits", "a change that runs"])("turns every action off during %s", async (reason) => {
    const running = deferred<void>();
    const other = (id: string, name: string) => integration({ id, name, connections: [account(`${id}-1`, "Main")] });
    const { reload } = show({
      items: [
        integration({ connections: [WORK, SIDE], projects: usedBy("acc-1") }),
        other("s", "Sentry"),
        other("n", "Notion"),
        other("g", "GitHub"),
      ],
      project: { ...USED, integrations: ["linear-id", "s", "n"], pending_integrations: ["s", "n"], local_ignored_integrations: ["n"] },
      dirty: reason === "unsaved edits",
      routes: { ignore_project_integration: () => running.promise },
    });
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Work ·/ }));
    const actions = ["Add from Library", "Remove Linear", "Linear account", "Use Sentry", "Use Notion", "Ignore"];
    if (reason !== "unsaved edits") {
      for (const name of actions) expect(button(name)).toBeEnabled();
      fireEvent.click(button("Ignore"));
    }
    for (const name of actions) expect(button(name)).toBeDisabled();
    await act(async () => running.resolve());
    if (reason === "unsaved edits") return;
    await waitFor(() => expect(button("Ignore")).toBeEnabled());
    expect(reload).toHaveBeenCalled();
  });

  it.each(["succeeds", "fails"])("turns the actions on again once a command %s, before the list has loaded", async (end) => {
    const running = deferred<void>();
    const { reload } = show({ project: ASKED, routes: { ignore_project_integration: () => running.promise } });
    reload.mockReturnValue(new Promise(() => {}));
    fireEvent.click(button("Ignore"));
    expect(button("Ignore")).toBeDisabled();
    await act(async () => (end === "fails" ? running.reject("No.") : running.resolve()));
    expect(reload).toHaveBeenCalled();
    expect(button("Ignore")).toBeEnabled();
  });

  it("shows a refusal, and says when the project needs something this computer lacks", async () => {
    show({
      project: { ...USED, integrations: ["linear-id", "newer-id"] },
      routes: { detach_integration_from_project: () => Promise.reject("The folder is missing.") },
    });
    expect(screen.getByText(/also asks for an integration this computer does not have/)).toBeInTheDocument();
    expect(document.body.textContent).not.toContain("newer-id");
    fireEvent.click(button("Remove Linear"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Linear could not be removed: The folder is missing.");
    expect(button("Remove Linear")).toBeEnabled();
  });
});
