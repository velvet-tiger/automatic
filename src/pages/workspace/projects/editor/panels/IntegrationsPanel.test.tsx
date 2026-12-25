import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps } from "react";
import { setUi2 } from "../../../../../lib/ui2";
import type { Integration } from "../../../../../lib/integrations";
import { account, connectionStatus, integration } from "../../../../../test/integrationFixtures";
import { emptyProject } from "../../helpers";
import type { Project } from "../../types";
import { IntegrationsPanel } from "./IntegrationsPanel";

const WORK = account("acc-1", "Work");
const SIDE = account("acc-2", "Side");
const USED: Partial<Project> = { integrations: ["linear-id"], local_integration_accounts: { "linear-id": "acc-1" } };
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
  mockInvoke(routes);
  const onChanged = vi.fn(async () => {});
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
      onChanged={onChanged}
      onOpenInLibrary={onOpenInLibrary}
      onOpenInDiscover={onOpenInDiscover}
      {...props}
    />,
  );
  return { onChanged, reload, onOpenInLibrary, onOpenInDiscover };
}

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string | RegExp) => screen.getByRole("button", { name });

describe.each([false, true])("Project > Integrations, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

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
    const { onChanged } = show({ items: [integration({ connections: [WORK] }), integration({ id: "x", name: "Notion" })] });
    fireEvent.click(button("Add from Library"));
    // Notion has no account and no project, so it is not in the library yet.
    expect(screen.queryByText("Notion")).toBeNull();
    fireEvent.click(screen.getByText("Linear"));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
    expect(calls("attach_integration_to_project")).toEqual([
      { projectName: "k-web", id: "linear-id", connectionId: null },
    ]);
  });

  it("asks which account to use when there are several", async () => {
    show({ items: [integration({ connections: [WORK, SIDE] })] });
    fireEvent.click(button("Add from Library"));
    fireEvent.click(screen.getByText("Linear"));
    expect(calls("attach_integration_to_project")).toEqual([]);
    expect(screen.getByText("Which Linear account should this project use?")).toBeInTheDocument();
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
    fireEvent.click(button("Browse integrations"));
    expect(onOpenInDiscover).toHaveBeenCalledWith(null);
  });

  it("changes the account, opens the library and removes the integration", async () => {
    const { onOpenInLibrary, onChanged } = show({ items: [integration({ connections: [WORK, SIDE] })], project: USED });
    expect(screen.getByText("Work · 1 MCP server, 1 skill")).toBeInTheDocument();
    expect(screen.getByText("Signed in")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Work ·/ }));
    expect(screen.getByText("Only on this computer. Teammates choose their own.")).toBeInTheDocument();
    expect(screen.getByText("linear-workflow")).toBeInTheDocument();
    fireEvent.click(button("Open in Library"));
    expect(onOpenInLibrary).toHaveBeenCalledWith("linear-id");

    fireEvent.click(button("Linear account"));
    fireEvent.click(screen.getByRole("option", { name: "Side" }));
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
    expect(calls("set_project_integration_account")).toEqual([
      { projectName: "k-web", id: "linear-id", connectionId: "acc-2" },
    ]);

    fireEvent.click(button("Remove Linear"));
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(2));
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
    const { reload } = show({ items: [integration({ connections: [expired] })], project: USED });
    expect(screen.getByText("Token expired")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { expanded: false, name: /Work ·/ }));
    fireEvent.click(button("Sign in again to Work"));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(calls("sign_in_integration")).toEqual([{ connectionId: "acc-1" }]);
  });

  it("accepts a request from the repository", async () => {
    const { onChanged } = show({ project: ASKED });
    expect(screen.getByText("This repository asks to use Linear.")).toBeInTheDocument();
    expect(screen.getByText("It adds 1 MCP server and 1 skill. Nothing is set up until you accept.")).toBeInTheDocument();
    expect(screen.getByText("This project uses no integrations.")).toBeInTheDocument();
    fireEvent.click(button("Use Linear"));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
    expect(calls("attach_integration_to_project")).toEqual([
      { projectName: "k-web", id: "linear-id", connectionId: null },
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
    const { onChanged } = show({ project: ASKED });
    fireEvent.click(button("Ignore"));
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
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
      items: [integration({ connections: [WORK] }), integration({ id: "s", name: "Sentry", connections: [SIDE] })],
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

  it("waits for unsaved edits before it changes anything", () => {
    show({ project: USED, dirty: true });
    expect(button("Add from Library")).toBeDisabled();
    expect(button("Remove Linear")).toBeDisabled();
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
