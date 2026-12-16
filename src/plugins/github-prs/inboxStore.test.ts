import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deferred, inbox, summary } from "./fixtures";
import { clearInbox, inboxState, INBOX_STORAGE_KEY, parseStoredInbox, refreshInbox, resetInboxStoreForTests } from "./inboxStore";
import type { Inbox } from "./types";

const inboxCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_inbox").length;

function stored(value: unknown): string {
  return JSON.stringify(value);
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  resetInboxStoreForTests();
  vi.spyOn(console, "warn").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

describe("inbox store", () => {
  it("reads the stored list at start-up", () => {
    const list = inbox(summary(1, "Stored change"));
    localStorage.setItem(INBOX_STORAGE_KEY, stored({ version: 1, login: "ana", refreshedAt: 1000, inbox: list }));
    resetInboxStoreForTests();
    expect(inboxState()).toEqual({ inbox: list, login: "ana", refreshedAt: 1000, loading: false, error: null });
  });

  it("stores each list that loads, with its account and time", async () => {
    const list = inbox(summary(1, "Fresh change"));
    mockInvoke({ github_inbox: list });
    await refreshInbox("ana");
    const saved = parseStoredInbox(localStorage.getItem(INBOX_STORAGE_KEY));
    expect(saved?.inbox).toEqual(list);
    expect(saved?.login).toBe("ana");
    expect(saved?.refreshedAt).toBe(inboxState().refreshedAt);
    expect(inboxState().loading).toBe(false);
  });

  it.each([
    ["not JSON", "{"],
    ["another version", stored({ version: 2, login: "ana", refreshedAt: 1, inbox: inbox() })],
    ["no login", stored({ version: 1, refreshedAt: 1, inbox: inbox() })],
    ["no time", stored({ version: 1, login: "ana", inbox: inbox() })],
    ["no pulls", stored({ version: 1, login: "ana", refreshedAt: 1, inbox: { truncated: false, projects: [] } })],
    [
      "a pull without a title",
      stored({ version: 1, login: "ana", refreshedAt: 1, inbox: { ...inbox(), pulls: [{ ...summary(1, "x"), title: 3 }] } }),
    ],
    ["an array", stored([])],
  ])("ignores a stored list with %s", (_, raw) => {
    localStorage.setItem(INBOX_STORAGE_KEY, raw);
    resetInboxStoreForTests();
    expect(inboxState().inbox).toBeNull();
    expect(inboxState().refreshedAt).toBeNull();
  });

  it("shares one request between callers that arrive while it runs", async () => {
    const answer = deferred<Inbox>();
    mockInvoke({ github_inbox: () => answer.promise });
    const first = refreshInbox("ana");
    const second = refreshInbox("ana");
    expect(inboxState().loading).toBe(true);
    answer.resolve(inbox(summary(1, "Fresh change")));
    await Promise.all([first, second]);
    expect(inboxCalls()).toBe(1);
    expect(inboxState().inbox?.pulls[0]?.title).toBe("Fresh change");
  });

  it("keeps the last list and records the error when a refresh fails", async () => {
    const list = inbox(summary(1, "Stored change"));
    localStorage.setItem(INBOX_STORAGE_KEY, stored({ version: 1, login: "ana", refreshedAt: 1000, inbox: list }));
    resetInboxStoreForTests();
    mockInvoke({ github_inbox: () => Promise.reject("GitHub is down") });
    await refreshInbox("ana");
    expect(inboxState()).toEqual({ inbox: list, login: "ana", refreshedAt: 1000, loading: false, error: "GitHub is down" });

    // The next refresh that works clears the error.
    mockInvoke({ github_inbox: inbox() });
    await refreshInbox("ana");
    expect(inboxState().error).toBeNull();
  });

  it("forgets the stored list on clear", async () => {
    mockInvoke({ github_inbox: inbox(summary(1, "Fresh change")) });
    await refreshInbox("ana");
    clearInbox();
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
    expect(inboxState().inbox).toBeNull();
  });
});
