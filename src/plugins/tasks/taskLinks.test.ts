// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { beforeEach, describe, expect, it } from "vitest";
import { deferred } from "../../test/integrationFixtures";
import { link } from "./fixtures";
import { changeLink, forgetLastLink, undoLastLink } from "./taskLinks";

const SESSION = { id: "s1", title: "One" };
const [A, B, C] = [link("A-1"), link("B-1"), link("C-1")];
const sent = () => invokeMock.mock.calls.map(([, args]) => (args as { taskLink: unknown }).taskLink);

describe("changing links in quick succession", () => {
  beforeEach(() => {
    resetInvokeMock();
    forgetLastLink();
    mockInvoke({ agent_session_set_task: null });
  });

  it("lets a newer change of the session stand when Undo was pressed while it ran", async () => {
    await changeLink(SESSION, A, B);
    const slow = deferred<null>();
    mockInvoke({ agent_session_set_task: () => slow.promise });
    const newer = changeLink(SESSION, B, C);
    const undo = undoLastLink();
    slow.resolve(null);
    await Promise.all([newer, undo]);
    expect(sent()).toEqual([B, C]);
    mockInvoke({ agent_session_set_task: null });
    await undoLastLink();
    expect(sent()).toEqual([B, C, B]);
  });

  it("still undoes a change when the newer one is of another session", async () => {
    await changeLink(SESSION, A, B);
    await Promise.all([changeLink({ id: "s2", title: "Two" }, null, C), undoLastLink()]);
    expect(sent()).toEqual([B, C, A]);
  });

  it("goes by the link on screen again after a refusal", async () => {
    await changeLink(SESSION, A, B);
    mockInvoke({ agent_session_set_task: () => Promise.reject("The session is starting.") });
    await expect(changeLink(SESSION, B, C)).rejects.toBe("The session is starting.");
    mockInvoke({ agent_session_set_task: null });
    await changeLink(SESSION, C, null);
    await undoLastLink();
    expect(sent()).toEqual([B, C, null, C]);
  });
});
