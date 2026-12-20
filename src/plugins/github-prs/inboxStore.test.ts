import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deferred, inbox, summary } from "./fixtures";
import {
  clearInbox,
  inboxState,
  INBOX_STORAGE_KEY,
  INBOX_STORAGE_VERSION,
  parseStoredInbox,
  refreshInbox,
  resetInboxStoreForTests,
} from "./inboxStore";
import { resetPullPageStoreForTests } from "./pullPageStore";
import type { Inbox } from "./types";

const inboxCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_inbox").length;

function stored(value: unknown): string {
  return JSON.stringify(value);
}

/** A stored entry holding `list`, with `pull` changed by `change`. */
function storedWithPull(change: Record<string, unknown>): string {
  const list = inbox(summary(1, "Stored change"));
  return stored({
    version: INBOX_STORAGE_VERSION,
    refreshedAt: 1,
    inbox: { ...list, pulls: [{ ...summary(1, "x"), ...change }] },
  });
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  resetInboxStoreForTests();
  resetPullPageStoreForTests();
  vi.spyOn(console, "warn").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

describe("inbox store", () => {
  it("reads the stored list at start-up", () => {
    const list = inbox(summary(1, "Stored change"));
    localStorage.setItem(INBOX_STORAGE_KEY, stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1000, inbox: list }));
    resetInboxStoreForTests();
    expect(inboxState()).toEqual({ inbox: list, refreshedAt: 1000, attemptedAt: null, loading: false, logged: false, error: null });
  });

  it("stores each list that loads, filed under the login GitHub fetched it as", async () => {
    const list = { ...inbox(summary(1, "Fresh change")), login: "bea" };
    mockInvoke({ github_inbox: list });
    await refreshInbox();
    const saved = parseStoredInbox(localStorage.getItem(INBOX_STORAGE_KEY));
    expect(saved?.inbox).toEqual(list);
    expect(saved?.inbox.login).toBe("bea");
    expect(saved?.refreshedAt).toBe(inboxState().refreshedAt);
    expect(inboxState().attemptedAt).toBe(inboxState().refreshedAt);
    expect(inboxState().loading).toBe(false);
  });

  it.each([
    ["not JSON", "{"],
    ["an older version", stored({ version: 1, login: "ana", refreshedAt: 1, inbox: inbox() })],
    ["no time", stored({ version: INBOX_STORAGE_VERSION, inbox: inbox() })],
    ["no login on the list", stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1, inbox: { ...inbox(), login: undefined } })],
    ["no pulls", stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1, inbox: { login: "ana", truncated: false, projects: [] } })],
    ["a null pull", stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1, inbox: { ...inbox(), pulls: [null] } })],
    ["a pull without a title", storedWithPull({ title: 3 })],
    ["a pull with a bad author", storedWithPull({ author: { name: "ana" } })],
    ["a pull with a null project", storedWithPull({ projects: [null] })],
    ["a pull with a project without a key", storedWithPull({ projects: [{ name: "Web", repository: null, readOnly: false }] })],
    ["a pull with a bad label", storedWithPull({ labels: [{ name: "bug" }] })],
    ["a pull with a reason that is not text", storedWithPull({ reasons: [1] })],
    ["a bad project filter entry", stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1, inbox: { ...inbox(), projects: [{}] } })],
    ["an array", stored([])],
  ])("ignores a stored list with %s", (_, raw) => {
    localStorage.setItem(INBOX_STORAGE_KEY, raw);
    resetInboxStoreForTests();
    expect(inboxState().inbox).toBeNull();
    expect(inboxState().refreshedAt).toBeNull();
  });

  it("keeps a stored pull with an author", () => {
    const list = inbox({ ...summary(1, "Stored change"), author: { login: "ana", avatarUrl: null } });
    localStorage.setItem(INBOX_STORAGE_KEY, stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1, inbox: list }));
    resetInboxStoreForTests();
    expect(inboxState().inbox).toEqual(list);
  });

  it("shares one request between callers that arrive while it runs", async () => {
    const answer = deferred<Inbox>();
    mockInvoke({ github_inbox: () => answer.promise });
    const first = refreshInbox();
    const second = refreshInbox();
    expect(inboxState().loading).toBe(true);
    answer.resolve(inbox(summary(1, "Fresh change")));
    await Promise.all([first, second]);
    expect(inboxCalls()).toBe(1);
    expect(inboxState().inbox?.pulls[0]?.title).toBe("Fresh change");
  });

  it("keeps the last list and records the error and the attempt when a refresh fails", async () => {
    const list = inbox(summary(1, "Stored change"));
    localStorage.setItem(INBOX_STORAGE_KEY, stored({ version: INBOX_STORAGE_VERSION, refreshedAt: 1000, inbox: list }));
    resetInboxStoreForTests();
    mockInvoke({ github_inbox: () => Promise.reject("GitHub is down") });
    await refreshInbox();
    const after = inboxState();
    expect(after).toMatchObject({ inbox: list, refreshedAt: 1000, loading: false, error: "GitHub is down" });
    expect(after.attemptedAt).not.toBeNull();

    // The next refresh that works clears the error.
    mockInvoke({ github_inbox: inbox() });
    await refreshInbox();
    expect(inboxState().error).toBeNull();
  });

  it("forgets the stored list on clear", async () => {
    mockInvoke({ github_inbox: inbox(summary(1, "Fresh change")) });
    await refreshInbox();
    clearInbox();
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
    expect(inboxState().inbox).toBeNull();
  });

  it("drops a refresh that was running when the list was cleared", async () => {
    const answer = deferred<Inbox>();
    mockInvoke({ github_inbox: () => answer.promise });
    const running = refreshInbox();
    clearInbox();
    expect(inboxState().loading).toBe(false);
    answer.resolve(inbox(summary(1, "Old account change")));
    await running;
    expect(inboxState().inbox).toBeNull();
    expect(inboxState().loading).toBe(false);
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
  });

  it("starts a new request after a clear instead of sharing the dropped one", async () => {
    const old = deferred<Inbox>();
    const next = deferred<Inbox>();
    const answers = [old, next];
    let call = 0;
    mockInvoke({ github_inbox: () => answers[call++]!.promise });
    void refreshInbox();
    clearInbox();
    const fresh = refreshInbox();
    expect(inboxCalls()).toBe(2);
    next.resolve(inbox(summary(2, "New account change")));
    await fresh;
    old.resolve(inbox(summary(1, "Old account change")));
    await old.promise;
    await Promise.resolve();
    expect(inboxState().inbox?.pulls[0]?.title).toBe("New account change");
    expect(inboxState().loading).toBe(false);
  });
});
