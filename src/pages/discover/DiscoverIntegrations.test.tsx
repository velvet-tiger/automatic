import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Integration, IntegrationConnection } from "../../lib/integrations";
import { setUi2 } from "../../lib/ui2";
import { account, deferred, integration } from "../../test/integrationFixtures";
import DiscoverIntegrations from "./DiscoverIntegrations";

const SENTRY = integration({ id: "sentry-id", name: "Sentry", category: "Monitoring", description: "Look into errors." });

function show(items: Integration[] | InvokeRoute, routes: Record<string, InvokeRoute> = {}, openId?: string) {
  mockInvoke({ list_integrations: items, ...routes });
  const onOpenInLibrary = vi.fn();
  render(<DiscoverIntegrations onOpenInLibrary={onOpenInLibrary} initialIntegration={openId} />);
  return { onOpenInLibrary };
}

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const card = (name: string) => screen.getByText(name).closest("button")!;

describe.each([false, true])("Discover > Integrations, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  it("says that no integration is installed", async () => {
    show([]);
    expect(await screen.findByText("No integrations yet")).toBeInTheDocument();
    expect(screen.getByText("The first ones arrive with an update to Automatic's library.")).toBeInTheDocument();
    expect(screen.queryByText("No integrations match your search.")).toBeNull();
    expect(screen.queryByRole("button", { name: /^All/ })).toBeNull();
  });

  it("shows a load in progress, then a failure that can be tried again", async () => {
    const first = deferred<Integration[]>();
    let reads = 0;
    show(() => (++reads === 1 ? first.promise : Promise.resolve([SENTRY])));
    expect(screen.getByText("Loading integrations…")).toBeInTheDocument();
    await act(async () => first.reject("disk error"));
    expect(screen.getByRole("alert")).toHaveTextContent("Integrations could not be loaded: disk error");
    expect(screen.queryByText("No integrations yet")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Sentry")).toBeInTheDocument();
  });

  it("filters by category and search, and marks the added ones", async () => {
    show([integration({ connections: [account("a", "Work")] }), SENTRY]);
    expect(await screen.findByText("Linear")).toBeInTheDocument();
    expect(card("Linear")).toHaveTextContent("Added");
    expect(card("Linear")).toHaveTextContent("1 MCP server");
    expect(card("Sentry")).not.toHaveTextContent("Added");

    fireEvent.click(screen.getByRole("button", { name: /^Monitoring/ }));
    expect(screen.queryByText("Linear")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^All/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "Search integrations" }), { target: { value: "zzz" } });
    expect(screen.getByText("No integrations match your search.")).toBeInTheDocument();
  });

  it("connects an account from the item page, then links to the library", async () => {
    const connections: IntegrationConnection[] = [];
    const { onOpenInLibrary } = show(() => [integration({ connections: [...connections] })], {
      connect_integration: () => {
        connections.push(account("a", "Work"));
        return connections[0];
      },
    });
    fireEvent.click((await screen.findByText("Linear")).closest("button")!);
    expect(screen.getByRole("heading", { name: "Linear" })).toBeInTheDocument();
    expect(screen.getByText("linear-workflow")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /View in library/ })).toBeNull();

    fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value: "Work" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    fireEvent.click(await screen.findByRole("button", { name: /View in library/ }));
    expect(calls("connect_integration")).toEqual([{ id: "linear-id", label: "Work" }]);
    expect(onOpenInLibrary).toHaveBeenCalledWith("linear-id");
    expect(screen.queryByText("Connect your Linear account")).toBeNull();
  });

  it("uses an existing server from the item page", async () => {
    show([integration({ adoptable: [{ server: "linear-vt" }] })], { adopt_integration_server: account("a", "Work") }, "linear-id");
    fireEvent.click(await screen.findByRole("tab", { name: "Use an existing server" }));
    fireEvent.click(screen.getByRole("button", { name: "MCP server to use" }));
    fireEvent.click(screen.getByRole("option", { name: "linear-vt" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value: "Work" } });
    fireEvent.click(screen.getByRole("button", { name: "Use this server" }));
    await waitFor(() =>
      expect(calls("adopt_integration_server")).toEqual([{ id: "linear-id", server: "linear-vt", label: "Work" }]),
    );
  });

  it("still asks for an account when a project waits for one", async () => {
    show([integration({ projects: [{ name: "web", local_key: "w", connection_id: null }] })], {}, "linear-id");
    expect(await screen.findByText("Connect your Linear account")).toBeInTheDocument();
  });

  it("asks for no account when the integration needs none, and goes back to the grid", async () => {
    show([integration({ sign_in: [{ method: "none", scopes: null }] })], {}, "linear-id");
    expect(await screen.findByRole("heading", { name: "Linear" })).toBeInTheDocument();
    expect(screen.queryByText("Connect your Linear account")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: ui2 ? "Integrations" : "Back to integrations" }));
    expect(screen.getByRole("textbox", { name: "Search integrations" })).toBeInTheDocument();
  });
});
