import { beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { account, deferred, integration } from "../../test/integrationFixtures";
import type { Integration, IntegrationConnection } from "../../lib/integrations";
import { ConnectAccount } from "./ConnectAccount";

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

function show(item: Integration = integration()) {
  const onChanged = vi.fn();
  const onConnected = vi.fn();
  render(<ConnectAccount item={item} onChanged={onChanged} onConnected={onConnected} />);
  return { onChanged, onConnected };
}

const name = (value: string) => fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value } });

describe("ConnectAccount", () => {
  beforeEach(() => resetInvokeMock());

  it("signs in with the typed name and waits for the browser", async () => {
    const signIn = deferred<IntegrationConnection>();
    mockInvoke({ connect_integration: () => signIn.promise });
    const { onChanged, onConnected } = show();
    name("  Work ");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));

    expect(calls("connect_integration")).toEqual([{ id: "linear-id", label: "Work" }]);
    expect(screen.getByRole("button", { name: "Waiting for the browser…" })).toBeDisabled();
    expect(onChanged).not.toHaveBeenCalled();

    await act(async () => signIn.resolve(account("a", "Work")));
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(onConnected).toHaveBeenCalledWith(account("a", "Work"));
    expect(calls("disconnect_integration")).toEqual([]);
  });

  it("gives an unnamed account a free name", async () => {
    mockInvoke({ connect_integration: account("b", "My account 2") });
    const { onConnected } = show(integration({ connections: [account("a", "My account")] }));
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(onConnected).toHaveBeenCalled());
    expect(calls("connect_integration")).toEqual([{ id: "linear-id", label: "My account 2" }]);
  });

  it("removes the account when a cancelled sign-in still completes", async () => {
    const signIn = deferred<IntegrationConnection>();
    mockInvoke({ connect_integration: () => signIn.promise });
    const { onChanged, onConnected } = show();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.getByRole("status")).toHaveTextContent("Sign-in cancelled. No account was added.");
    expect(screen.getByRole("button", { name: "Connect" })).toBeEnabled();

    await act(async () => signIn.resolve(account("late", "My account")));
    expect(calls("disconnect_integration")).toEqual([{ connectionId: "late" }]);
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(onConnected).not.toHaveBeenCalled();
  });

  it("says nothing when a cancelled sign-in fails", async () => {
    const signIn = deferred<IntegrationConnection>();
    mockInvoke({ connect_integration: () => signIn.promise });
    show();
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => signIn.reject("timed out"));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows why a sign-in failed, keeps the name and reads the list again", async () => {
    mockInvoke({ connect_integration: () => Promise.reject("The browser window was closed.") });
    const { onChanged, onConnected } = show();
    name("Work");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Your Linear account could not be connected: The browser window was closed.",
    );
    expect(screen.getByRole("textbox", { name: "Account name" })).toHaveValue("Work");
    expect(screen.getByRole("button", { name: "Connect" })).toBeEnabled();
    // The account can exist even though the command failed.
    expect(onChanged).toHaveBeenCalledTimes(1);
    expect(onConnected).not.toHaveBeenCalled();
  });

  it("uses a server the user already has", async () => {
    mockInvoke({ adopt_integration_server: account("a", "linear-vt", { adopted: true, server: "linear-vt" }) });
    const { onConnected } = show(integration({ adoptable: [{ server: "linear-vt" }, { server: "linear-aurabox" }] }));
    fireEvent.click(screen.getByRole("tab", { name: "Use an existing server" }));
    expect(screen.getByRole("button", { name: "Use this server" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "MCP server to use" }));
    fireEvent.click(screen.getByRole("option", { name: "linear-vt" }));
    fireEvent.click(screen.getByRole("button", { name: "Use this server" }));
    await waitFor(() => expect(onConnected).toHaveBeenCalled());
    expect(calls("adopt_integration_server")).toEqual([{ id: "linear-id", server: "linear-vt", label: "linear-vt" }]);
    expect(calls("connect_integration")).toEqual([]);
  });

  it("offers no server choice when none fits", () => {
    mockInvoke({});
    show();
    expect(screen.queryByRole("tab")).toBeNull();
  });
});
