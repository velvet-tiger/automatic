import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { deferred, inbox, summary } from "./fixtures";
import { clearInbox, inboxState, refreshInbox, resetInboxStoreForTests, type InboxState } from "./inboxStore";
import { resetPullPageStoreForTests } from "./pullPageStore";
import { InboxTaskLog, REFRESH_RUNNING_MESSAGE, refreshEndLine } from "./InboxTaskLog";
import type { Inbox } from "./types";

const log = vi.fn((_message: string, _status?: string) => "entry-1");
const update = vi.fn();
vi.mock("../../contexts/TaskLogContext", () => ({
  useTaskLog: () => ({ log, update }),
}));

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  resetInboxStoreForTests();
  resetPullPageStoreForTests();
  log.mockClear();
  update.mockClear();
});

const BASE: InboxState = { inbox: null, refreshedAt: null, attemptedAt: null, loading: false, logged: false, error: null };

describe("refreshEndLine", () => {
  it("reports the count after a refresh that worked", () => {
    const after = { ...BASE, inbox: inbox(summary(1, "A"), summary(2, "B")), refreshedAt: 2 };
    expect(refreshEndLine(after, 1)).toEqual({ message: "Pull requests refreshed: 2 open pull requests", status: "success" });
    const one = { ...after, inbox: inbox(summary(1, "A")) };
    expect(refreshEndLine(one, null).message).toBe("Pull requests refreshed: 1 open pull request");
  });

  it("reports the error, and a refresh that was dropped", () => {
    expect(refreshEndLine({ ...BASE, error: "GitHub is down" }, null)).toEqual({
      message: "Could not refresh pull requests: GitHub is down",
      status: "error",
    });
    expect(refreshEndLine(BASE, null).status).toBe("interrupted");
  });
});

/** Run one refresh whose list request answers with `answer`. */
async function runRefresh(answer: () => Promise<Inbox>, logged: boolean) {
  mockInvoke({ github_inbox: answer });
  await act(async () => {
    await refreshInbox({ logged });
  });
}

describe("InboxTaskLog", () => {
  it("logs a refresh the user asked for, and its result", async () => {
    render(<InboxTaskLog />);
    const list = deferred<Inbox>();
    mockInvoke({ github_inbox: () => list.promise });
    act(() => void refreshInbox({ logged: true }));
    expect(log).toHaveBeenCalledWith(REFRESH_RUNNING_MESSAGE, "running");
    await act(async () => list.resolve(inbox(summary(1, "A"))));
    expect(update).toHaveBeenCalledWith("entry-1", "Pull requests refreshed: 1 open pull request", "success");
  });

  it("does not log a background refresh that works", async () => {
    render(<InboxTaskLog />);
    await runRefresh(() => Promise.resolve(inbox(summary(1, "A"))), false);
    expect(log).not.toHaveBeenCalled();
    expect(update).not.toHaveBeenCalled();
  });

  it("logs a background failure once, until a refresh works again", async () => {
    render(<InboxTaskLog />);
    await runRefresh(() => Promise.reject("GitHub is down"), false);
    await runRefresh(() => Promise.reject("GitHub is down"), false);
    expect(log).toHaveBeenCalledTimes(1);
    expect(log).toHaveBeenCalledWith("Could not refresh pull requests: GitHub is down", "error");
    await runRefresh(() => Promise.resolve(inbox(summary(1, "A"))), false);
    await runRefresh(() => Promise.reject("GitHub is down"), false);
    expect(log).toHaveBeenCalledTimes(2);
  });

  it("logs a background refresh that a page joins", async () => {
    render(<InboxTaskLog />);
    const list = deferred<Inbox>();
    mockInvoke({ github_inbox: () => list.promise });
    act(() => void refreshInbox());
    expect(log).not.toHaveBeenCalled();
    act(() => void refreshInbox({ logged: true }));
    expect(log).toHaveBeenCalledWith(REFRESH_RUNNING_MESSAGE, "running");
    await act(async () => list.resolve(inbox(summary(1, "A"))));
    expect(update).toHaveBeenCalledWith("entry-1", expect.stringContaining("refreshed"), "success");
  });

  it("marks a logged refresh stopped when the list is cleared under it", async () => {
    render(<InboxTaskLog />);
    const list = deferred<Inbox>();
    mockInvoke({ github_inbox: () => list.promise });
    act(() => void refreshInbox({ logged: true }));
    act(() => clearInbox());
    expect(update).toHaveBeenCalledWith("entry-1", "Pull request refresh stopped", "interrupted");
    expect(inboxState().loading).toBe(false);
  });
});
