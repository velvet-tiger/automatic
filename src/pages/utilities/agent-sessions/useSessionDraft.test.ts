/** An unsent message in an open chat is still there after the user leaves and returns. */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { savedDraft, sessionDraftKey } from "../../../lib/agentSessions";
import { useSessionDraft } from "./useSessionDraft";

const open = (id = "s1") => renderHook(() => useSessionDraft(id));

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  mockInvoke({});
});

afterEach(() => {
  resetInvokeMock();
  vi.restoreAllMocks();
});

describe("useSessionDraft", () => {
  it("brings back the text and files of the same session only", () => {
    const first = open();
    act(() => {
      first.result.current.setInput("see the link");
      first.result.current.setAttachments([{ path: "/tmp/a.txt", name: "a.txt" }]);
    });
    first.unmount();

    expect(open("s2").result.current.input).toBe("");
    const back = open().result.current;
    expect(back.input).toBe("see the link");
    expect(back.attachments).toEqual([{ path: "/tmp/a.txt", name: "a.txt" }]);
  });

  it("forgets the text once the box is emptied", () => {
    const first = open();
    act(() => first.result.current.setInput("half"));
    act(() => first.result.current.setInput(""));
    first.unmount();
    expect(open().result.current.input).toBe("");
  });

  it("brings a held message back to the box", () => {
    const first = open();
    act(() => {
      first.result.current.setInput("typed");
      first.result.current.setQueued({ text: "held", attachments: ["/tmp/a.txt"] });
    });
    first.unmount();
    const back = open().result.current;
    expect(back.input).toBe("typed\n\nheld");
    expect(back.attachments.map((a) => a.path)).toEqual(["/tmp/a.txt"]);
    expect(back.queued).toBeNull();
  });

  it("keeps a message whose send failed after the chat closed", () => {
    const first = open();
    first.unmount();
    act(() => first.result.current.restore({ text: "not sent", attachments: [] }));
    expect(savedDraft(sessionDraftKey("s1")).text).toBe("not sent");
  });

  it("drops a kept file that can no longer be attached", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    mockInvoke({ agent_session_check_attachments: () => Promise.reject("gone") });
    const first = open();
    act(() => first.result.current.setAttachments([{ path: "/tmp/gone.txt", name: "gone.txt" }]));
    first.unmount();
    const back = open();
    await waitFor(() => expect(back.result.current.attachments).toEqual([]));
  });
});
