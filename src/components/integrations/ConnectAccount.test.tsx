import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { account, ATTEMPT_ID, connectReply, deferred, integration } from "../../test/integrationFixtures";
import type { Integration } from "../../lib/integrations";
import { onSignInSettled, resetSignIns } from "../../lib/integrationSignIns";
import { ConnectAccount } from "./ConnectAccount";
import { SignInNotices } from "./SignInNotices";

const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string) => screen.getByRole("button", { name });

function show(item: Integration = integration()) {
  const onConnected = vi.fn();
  const box = render(<ConnectAccount item={item} projectName={(_, name) => name} onConnected={onConnected} />);
  render(<SignInNotices />);
  return { onConnected, close: box.unmount };
}

/** A sign-in and its cancel, which the test settles by hand. */
function pending(routes: Record<string, InvokeRoute> = {}) {
  const signIn = deferred<ReturnType<typeof connectReply>>();
  const cancel = deferred<{ recorded_connection_id: string | null }>();
  mockInvoke({ connect_integration: () => signIn.promise, cancel_integration_sign_in: () => cancel.promise, ...routes });
  return { signIn, cancel };
}

const name = (value: string) => fireEvent.change(screen.getByRole("textbox", { name: "Account name" }), { target: { value } });
const NONE_ADDED = "The Linear sign-in was cancelled. No account was added.";

describe("ConnectAccount", () => {
  beforeEach(() => resetInvokeMock());
  afterEach(() => {
    cleanup();
    resetSignIns();
  });

  it("tells Linear's sign-in from the API key that Tasks needs, and says it for no other app", () => {
    const { close } = show(integration({ id: "linear" }));
    expect(screen.getByText(/It does not work for Tasks/)).toBeInTheDocument();
    close();
    show(integration({ id: "notion", name: "Notion" }));
    expect(screen.queryByText(/It does not work for Tasks/)).toBeNull();
  });

  it("signs in with the typed name, waits for the browser, and lets the screens read again", async () => {
    const { signIn } = pending();
    const { onConnected } = show();
    const settled = vi.fn();
    const forget = onSignInSettled(settled);
    name("  Work ");
    fireEvent.click(button("Connect"));

    expect(calls("connect_integration")).toEqual([
      { id: "linear-id", label: "Work", attemptId: expect.stringMatching(ATTEMPT_ID) },
    ]);
    expect(button("Waiting for the browser…")).toBeDisabled();
    expect(settled).not.toHaveBeenCalled();

    await act(async () => signIn.resolve(connectReply(account("a", "Work"))));
    expect(settled).toHaveBeenCalledTimes(1);
    expect(onConnected).toHaveBeenCalledWith(account("a", "Work"));
    expect(calls("disconnect_integration")).toEqual([]);
    expect(screen.queryByRole("alert")).toBeNull();
    forget();
  });

  it("gives an unnamed account a free name", async () => {
    mockInvoke({ connect_integration: connectReply(account("b", "My account 2")) });
    const { onConnected } = show(integration({ connections: [account("a", "My account")] }));
    fireEvent.click(button("Connect"));
    await waitFor(() => expect(onConnected).toHaveBeenCalled());
    expect(calls("connect_integration")).toEqual([expect.objectContaining({ label: "My account 2" })]);
  });

  it("says that no account was added only once the engine has stopped the sign-in", async () => {
    const { signIn, cancel } = pending();
    const { onConnected } = show();
    fireEvent.click(button("Connect"));
    fireEvent.click(button("Cancel"));

    const [{ attemptId }] = calls("connect_integration") as [{ attemptId: string }];
    expect(calls("cancel_integration_sign_in")).toEqual([{ attemptId }]);
    expect(button("Cancelling…")).toBeDisabled();
    expect(button("Cancel")).toBeDisabled();
    await act(async () => signIn.reject("cancelled"));
    expect(screen.queryByText(NONE_ADDED)).toBeNull();

    await act(async () => cancel.resolve({ recorded_connection_id: null }));
    expect(screen.getByRole("status")).toHaveTextContent(NONE_ADDED);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(button("Connect")).toBeEnabled();
    expect(calls("disconnect_integration")).toEqual([]);
    expect(onConnected).not.toHaveBeenCalled();
  });

  it("removes an account that was stored before the cancel", async () => {
    const { signIn, cancel } = pending();
    show();
    fireEvent.click(button("Connect"));
    fireEvent.click(button("Cancel"));
    await act(async () => cancel.resolve({ recorded_connection_id: "late" }));
    await act(async () => signIn.resolve(connectReply(account("late", "My account"))));
    expect(calls("disconnect_integration")).toEqual([{ connectionId: "late" }]);
    expect(screen.getByRole("status")).toHaveTextContent("the account it had added was removed");
    expect(screen.queryByText(NONE_ADDED)).toBeNull();
  });

  it.each(["before", "after"])("removes an account whose sign-in ended %s an empty cancel reply", async (order) => {
    const { signIn, cancel } = pending();
    const { onConnected } = show();
    fireEvent.click(button("Connect"));
    fireEvent.click(button("Cancel"));
    const steps = [
      () => signIn.resolve(connectReply(account("late", "My account"))),
      () => cancel.resolve({ recorded_connection_id: null }),
    ];
    for (const step of order === "before" ? steps : steps.reverse()) await act(async () => step());
    expect(calls("disconnect_integration")).toEqual([{ connectionId: "late" }]);
    expect(screen.queryByText(NONE_ADDED)).toBeNull();
    expect(onConnected).not.toHaveBeenCalled();
  });

  it("reports an account it could not remove, although the box has closed", async () => {
    const { cancel } = pending({ disconnect_integration: () => Promise.reject("keychain locked") });
    const { close } = show();
    fireEvent.click(button("Connect"));
    fireEvent.click(button("Cancel"));
    close();
    await act(async () => cancel.resolve({ recorded_connection_id: "late" }));
    expect(screen.getByRole("alert")).toHaveTextContent("the account could not be removed: keychain locked");
    expect(screen.getByRole("alert")).toHaveTextContent("The account is still connected.");
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("keeps waiting when the cancel itself fails", async () => {
    const { cancel } = pending();
    show();
    fireEvent.click(button("Connect"));
    fireEvent.click(button("Cancel"));
    await act(async () => cancel.reject("busy"));
    expect(screen.getByRole("alert")).toHaveTextContent("The Linear sign-in could not be cancelled: busy");
    expect(button("Waiting for the browser…")).toBeInTheDocument();
    expect(button("Cancel")).toBeEnabled();
  });

  it("reports a sign-in that ended while its cancel failed", async () => {
    const { signIn, cancel } = pending();
    show();
    fireEvent.click(button("Connect"));
    fireEvent.click(button("Cancel"));
    await act(async () => signIn.reject("denied"));
    await act(async () => cancel.reject("busy"));
    expect(screen.getByRole("alert")).toHaveTextContent("Your Linear account could not be connected: denied");
    expect(button("Connect")).toBeEnabled();
  });

  it("shows why a sign-in failed, after the box closed too, and keeps the name", async () => {
    const { signIn } = pending();
    const { onConnected } = show();
    name("Work");
    fireEvent.click(button("Connect"));
    await act(async () => signIn.reject("The browser window was closed."));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Your Linear account could not be connected: The browser window was closed.",
    );
    expect(screen.getByRole("textbox", { name: "Account name" })).toHaveValue("Work");
    expect(button("Connect")).toBeEnabled();
    expect(onConnected).not.toHaveBeenCalled();

    fireEvent.click(button("Dismiss"));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("reports what went wrong after the account was added", async () => {
    const { signIn } = pending();
    const { onConnected, close } = show();
    fireEvent.click(button("Connect"));
    // The new account closes the box before the command ends.
    close();
    await act(async () => signIn.resolve(connectReply(account("a", "Work"), "web could not be updated")));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Your Linear account was added, but a later step failed: web could not be updated",
    );
    expect(onConnected).toHaveBeenCalled();
  });

  it("uses a server the user already has", async () => {
    const adopted = account("a", "linear-vt", { adopted: true, server: "linear-vt" });
    mockInvoke({ adopt_integration_server: connectReply(adopted, "web could not be updated") });
    const { onConnected } = show(integration({ adoptable: [{ server: "linear-vt" }, { server: "linear-aurabox" }] }));
    fireEvent.click(screen.getByRole("tab", { name: "Use an existing server" }));
    expect(button("Use this server")).toBeDisabled();
    fireEvent.click(button("MCP server to use"));
    fireEvent.click(screen.getByRole("option", { name: "linear-vt" }));
    fireEvent.click(button("Use this server"));
    await waitFor(() => expect(onConnected).toHaveBeenCalled());
    expect(calls("adopt_integration_server")).toEqual([{ id: "linear-id", server: "linear-vt", label: "linear-vt" }]);
    expect(calls("connect_integration")).toEqual([]);
    expect(onConnected.mock.calls[0][0]).toEqual(adopted);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Your MCP server is now used as a Linear account, but a later step failed: web could not be updated",
    );
  });

  it("offers no server choice when none fits", () => {
    mockInvoke({});
    show();
    expect(screen.queryByRole("tab")).toBeNull();
  });

  it("names the host and every permission before the sign-in", () => {
    mockInvoke({});
    show();
    expect(screen.getByText("mcp.linear.app")).toBeInTheDocument();
    expect(screen.getByText("It asks for every permission the server offers.")).toBeInTheDocument();
    cleanup();

    show(integration({ sign_in: [{ method: "mcp_oauth", scopes: ["user-details.read", "account-settings.read"] }] }));
    expect(screen.getAllByRole("listitem").map((entry) => entry.textContent)).toEqual([
      "Read user details",
      "Read account settings",
    ]);
    expect(screen.queryByText("It asks for every permission the server offers.")).toBeNull();
  });

  it("names the projects that will get a first account, for both ways to connect", () => {
    mockInvoke({});
    const projects = [
      { name: "web", local_key: "w", connection_id: null },
      { name: "api", local_key: "a", connection_id: null },
    ];
    show(integration({ projects, adoptable: [{ server: "linear-vt" }] }));
    const line = "web and api wait for an account and will use this one.";
    expect(screen.getByText(line)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: "Use an existing server" }));
    expect(screen.getByText(line)).toBeInTheDocument();
    cleanup();

    // A second account goes to no project by itself.
    show(integration({ projects, connections: [account("a", "Work")] }));
    expect(screen.queryByText(line)).toBeNull();
  });
});
