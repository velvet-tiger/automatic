import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { loadPullRequestRefreshRates, resetPullRequestRefreshRatesForTests } from "../../lib/pullRequestRefreshSetting";
import { detail, inbox, OFFLINE, projectPulls, REJECTED, SIGNED_IN, SIGNED_OUT, summary } from "./fixtures";
import {
  clearInbox,
  INBOX_STORAGE_KEY,
  INBOX_STORAGE_VERSION,
  inboxState,
  resetInboxStoreForTests,
  usePullRequestsViewOpen,
} from "./inboxStore";
import { PULL_STORAGE_KEY, pullPage, resetPullPageStoreForTests } from "./pullPageStore";
import { refreshProjectPulls, useProjectPulls } from "./projectPullsStore";
import { InboxPoller, refreshDue } from "./useInboxPoller";

const MINUTE = 60 * 1000;
const statusCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_status").length;
const inboxCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_inbox").length;
const detailCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_pull_detail").length;

function OpenView() {
  usePullRequestsViewOpen();
  return null;
}

/** Store a list that loaded `minutesAgo` ago for the signed-in account. */
function storeInbox(minutesAgo: number) {
  localStorage.setItem(
    INBOX_STORAGE_KEY,
    JSON.stringify({
      version: INBOX_STORAGE_VERSION,
      refreshedAt: Date.now() - minutesAgo * MINUTE,
      inbox: inbox(summary(1, "Stored change")),
    }),
  );
  resetInboxStoreForTests();
}

/** Read `settings` as the refresh rates, as at start-up. */
async function readRates(settings: Record<string, unknown>, status = SIGNED_IN) {
  mockInvoke({ read_settings: settings, github_status: status, github_inbox: inbox(summary(2, "Fresh change")) });
  await loadPullRequestRefreshRates();
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  resetInvokeMock();
  localStorage.clear();
  resetInboxStoreForTests();
  resetPullPageStoreForTests();
  resetPullRequestRefreshRatesForTests();
});
afterEach(() => vi.useRealTimers());

describe("refreshDue", () => {
  it("never refreshes with no rate, and always refreshes a list that never loaded", () => {
    expect(refreshDue(null, 0, 10 * MINUTE)).toBe(false);
    expect(refreshDue(5, null, 0)).toBe(true);
    expect(refreshDue(5, 0, 5 * MINUTE - 1)).toBe(false);
    expect(refreshDue(5, 0, 5 * MINUTE)).toBe(true);
  });
});

describe("InboxPoller", () => {
  it("preloads the stored list's pages once after start-up when no refresh is due", async () => {
    await readRates({});
    mockInvoke({
      read_settings: {},
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(2, "Fresh change")),
      github_pull_detail: detail(1, "Stored change"),
      github_pull_files: { files: [], truncated: false },
    });
    storeInbox(0);
    render(<InboxPoller />);
    await advance(1 * MINUTE);
    expect(inboxCalls()).toBe(0);
    expect(detailCalls()).toBe(1);
    expect(pullPage("ana", "acme/web", 1)?.detail?.title).toBe("Stored change");

    await advance(3 * MINUTE);
    expect(statusCalls()).toBe(1);
    expect(detailCalls()).toBe(1);
  });

  it("does not preload a list that was cleared while the sign-in was read", async () => {
    await readRates({});
    let answer: (status: typeof SIGNED_IN) => void = () => {};
    mockInvoke({
      read_settings: {},
      github_status: () => new Promise<typeof SIGNED_IN>((resolve) => (answer = resolve)),
      github_pull_detail: detail(1, "Stored change"),
      github_pull_files: { files: [], truncated: false },
    });
    storeInbox(0);
    render(<InboxPoller />);
    await advance(1 * MINUTE);
    clearInbox();
    await act(async () => answer(SIGNED_IN));
    expect(detailCalls()).toBe(0);
    expect(localStorage.getItem(PULL_STORAGE_KEY)).toBeNull();
  });

  it("does not preload pages for a list that belongs to another account", async () => {
    await readRates({});
    mockInvoke({ read_settings: {}, github_status: { ...SIGNED_IN, login: "bea" } });
    storeInbox(0);
    render(<InboxPoller />);
    await advance(3 * MINUTE);
    expect(statusCalls()).toBe(1);
    expect(detailCalls()).toBe(0);
  });

  it("uses the closed rate while no page is open", async () => {
    await readRates({});
    storeInbox(0);
    render(<InboxPoller />);
    await advance(29 * MINUTE);
    expect(inboxCalls()).toBe(0);
    await advance(1 * MINUTE);
    expect(inboxCalls()).toBe(1);
  });

  it("uses the open rate while a page is open, and checks as soon as the first opens", async () => {
    await readRates({ pull_requests_refresh_open_minutes: 5 });
    storeInbox(6);
    render(<InboxPoller />);
    // Six minutes old is not due under the 30 minute closed rate.
    expect(inboxCalls()).toBe(0);
    render(<OpenView />);
    await advance(0);
    expect(inboxCalls()).toBe(1);

    await advance(4 * MINUTE);
    expect(inboxCalls()).toBe(1);
    await advance(1 * MINUTE);
    expect(inboxCalls()).toBe(2);
  });

  it("never refreshes with No refresh", async () => {
    await readRates({ pull_requests_refresh_open_minutes: null, pull_requests_refresh_closed_minutes: null });
    storeInbox(120);
    render(<InboxPoller />);
    render(<OpenView />);
    await advance(120 * MINUTE);
    expect(inboxCalls()).toBe(0);
  });

  it("does not refresh while GitHub is not signed in, forgets the stored list, and waits a whole rate", async () => {
    await readRates({ pull_requests_refresh_closed_minutes: 5 }, SIGNED_OUT);
    storeInbox(10);
    render(<InboxPoller />);
    await advance(1 * MINUTE);
    expect(statusCalls()).toBe(1);
    expect(inboxCalls()).toBe(0);
    expect(inboxState().inbox).toBeNull();
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();

    await advance(4 * MINUTE);
    expect(statusCalls()).toBe(1);
    await advance(1 * MINUTE);
    expect(statusCalls()).toBe(2);
  });

  it("forgets the stored list when GitHub rejects the token", async () => {
    await readRates({ pull_requests_refresh_closed_minutes: 5 }, REJECTED);
    storeInbox(10);
    render(<InboxPoller />);
    await advance(1 * MINUTE);
    expect(inboxState().inbox).toBeNull();
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
  });

  it("keeps the stored list when GitHub cannot be reached to check the sign-in, and waits a whole rate", async () => {
    await readRates({ pull_requests_refresh_closed_minutes: 5 }, OFFLINE);
    storeInbox(10);
    render(<InboxPoller />);
    await advance(1 * MINUTE);
    expect(statusCalls()).toBe(1);
    expect(inboxCalls()).toBe(0);
    expect(inboxState().inbox?.pulls[0]?.title).toBe("Stored change");
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).not.toBeNull();
    await advance(4 * MINUTE);
    expect(statusCalls()).toBe(1);
  });

  it("retries a failing refresh once per rate, not each minute", async () => {
    mockInvoke({
      read_settings: { pull_requests_refresh_closed_minutes: 30 },
      github_status: SIGNED_IN,
      github_inbox: () => Promise.reject("GitHub is down"),
    });
    await loadPullRequestRefreshRates();
    render(<InboxPoller />);
    // Nothing stored, so the first check tries at once.
    await advance(1 * MINUTE);
    expect(inboxCalls()).toBe(1);
    await advance(29 * MINUTE);
    expect(inboxCalls()).toBe(1);
    expect(statusCalls()).toBe(1);
    await advance(1 * MINUTE);
    expect(inboxCalls()).toBe(2);
    await advance(30 * MINUTE);
    expect(inboxCalls()).toBe(3);
  });

  it("applies a new rate at the next check", async () => {
    await readRates({ pull_requests_refresh_closed_minutes: 60 });
    storeInbox(0);
    render(<InboxPoller />);
    await advance(20 * MINUTE);
    expect(inboxCalls()).toBe(0);
    await readRates({ pull_requests_refresh_closed_minutes: 15 });
    await advance(1 * MINUTE);
    expect(inboxCalls()).toBe(1);
  });
});

describe("InboxPoller and the projects' lists", () => {
  const projectCalls = () =>
    invokeMock.mock.calls.filter(([cmd]) => cmd === "github_project_pulls").map(([, args]) => (args as { project: string }).project);

  function OpenProject({ project }: { project: string }) {
    usePullRequestsViewOpen();
    useProjectPulls(project);
    return null;
  }

  async function setUp(status = SIGNED_IN) {
    const settings = { pull_requests_refresh_open_minutes: 5, pull_requests_refresh_closed_minutes: 30 };
    mockInvoke({
      read_settings: settings,
      github_status: status,
      github_inbox: inbox(),
      github_project_pulls: projectPulls(summary(1, "Outside change")),
    });
    await loadPullRequestRefreshRates();
    storeInbox(0);
    // Both were opened before, so both hold a list.
    await refreshProjectPulls("k-web");
    await refreshProjectPulls("k-api");
    invokeMock.mockClear();
  }

  it("refreshes the open project at the open rate, and no other", async () => {
    await setUp();
    render(<InboxPoller />);
    const view = render(<OpenProject project="k-web" />);
    await advance(4 * MINUTE);
    expect(projectCalls()).toEqual([]);
    await advance(1 * MINUTE);
    expect(projectCalls()).toEqual(["k-web"]);
    expect(inboxCalls()).toBe(1);

    // Closed: the inbox goes on at its closed rate, and no project loads.
    view.unmount();
    await advance(60 * MINUTE);
    expect(projectCalls()).toEqual(["k-web"]);
    expect(inboxCalls()).toBeGreaterThan(1);
  });

  it("follows the project the page switches to", async () => {
    await setUp();
    render(<InboxPoller />);
    const view = render(<OpenProject project="k-web" />);
    view.rerender(<OpenProject project="k-api" />);
    await advance(5 * MINUTE);
    expect(projectCalls()).toEqual(["k-api"]);
  });

  it("waits a whole rate when the sign-in cannot be checked", async () => {
    await setUp(OFFLINE);
    render(<InboxPoller />);
    render(<OpenProject project="k-web" />);
    await advance(5 * MINUTE);
    const checks = statusCalls();
    await advance(4 * MINUTE);
    expect(statusCalls()).toBe(checks);
    expect(projectCalls()).toEqual([]);
  });
});
