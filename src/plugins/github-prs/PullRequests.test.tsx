import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";
import { AgentSessionsProvider } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import PullRequests from "./PullRequests";
import { startsOpen } from "./PullDetailPane";
import { deferred, detail, inbox, OFFLINE, projectPulls, REJECTED, SIGNED_IN, SIGNED_OUT, summary, TAG } from "./fixtures";
import { INBOX_STORAGE_KEY, INBOX_STORAGE_VERSION, inboxState, refreshInbox, resetInboxStoreForTests } from "./inboxStore";
import { pullPage, resetPullPageStoreForTests } from "./pullPageStore";
import { projectPullsState, refreshProjectPulls } from "./projectPullsStore";
import { resetReviewStoreForTests, reviewRunCountForTests } from "./reviewStore";
import { InboxPoller } from "./useInboxPoller";
import { requestOpenPull, resetOpenPullForTests } from "./openPull";
import { loadPullRequestRefreshRates, resetPullRequestRefreshRatesForTests } from "../../lib/pullRequestRefreshSetting";
import type { PullScope } from "./logic";
import type { Inbox, MergeOutcome, ProjectPulls } from "./types";
import { agentSetup } from "../../test/agentSetup";
import { untrustedFolder } from "../../test/folderTrust";

function page(
  scope?: PullScope,
  scopeNotice?: { kind: "loading" } | { kind: "error"; message: string },
  takesOpenRequests = false,
) {
  return (
    <AgentSessionsProvider active={false}>
      <PullRequests onOpenSession={vi.fn()} scope={scope} scopeNotice={scopeNotice} takesOpenRequests={takesOpenRequests} />
    </AgentSessionsProvider>
  );
}

function renderPage(scope?: PullScope) {
  return render(page(scope));
}

const inboxCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_inbox").length;
const detailCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_pull_detail").length;

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  resetInboxStoreForTests();
  resetPullPageStoreForTests();
  resetReviewStoreForTests();
  resetOpenPullForTests();
});
afterEach(() => vi.useRealTimers());

/** Store `list` as the last inbox that loaded, `minutesAgo` ago, fetched as `login`. */
function storeInbox(list: Inbox, minutesAgo: number, login = "ana") {
  localStorage.setItem(
    INBOX_STORAGE_KEY,
    JSON.stringify({
      version: INBOX_STORAGE_VERSION,
      refreshedAt: Date.now() - minutesAgo * 60 * 1000,
      inbox: { ...list, login },
    }),
  );
  resetInboxStoreForTests();
}


describe("inbox loading", () => {
  it("shows the stored list on open without asking GitHub", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 4);
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(summary(2, "Fresh change")) });
    renderPage();
    expect(await screen.findByText("Stored change")).toBeInTheDocument();
    expect(screen.getByText("Updated 4m ago")).toBeInTheDocument();
    expect(inboxCalls()).toBe(0);
  });

  it("loads the list on open when none is stored", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(summary(1, "Fresh change")) });
    renderPage();
    expect(await screen.findByText("Fresh change")).toBeInTheDocument();
    expect(inboxCalls()).toBe(1);
    expect(screen.getByText("Updated just now")).toBeInTheDocument();
  });

  it("loads the list on open when the stored one belongs to another account", async () => {
    storeInbox(inbox(summary(1, "Other account change")), 1, "someone-else");
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(summary(2, "Own change")) });
    renderPage();
    expect(await screen.findByText("Own change")).toBeInTheDocument();
    expect(screen.queryByText("Other account change")).not.toBeInTheDocument();
    expect(inboxCalls()).toBe(1);
  });

  it("refreshes when asked, and keeps the list when the refresh fails", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 10);
    mockInvoke({ github_status: SIGNED_IN, github_inbox: () => Promise.reject("GitHub is down") });
    renderPage();
    await screen.findByText("Stored change");
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("GitHub is down")).toBeInTheDocument();
    expect(screen.getByText("Stored change")).toBeInTheDocument();
    expect(inboxCalls()).toBe(1);
  });

  it("does not ask again on its own while a failed first load leaves no list", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: () => Promise.reject("GitHub is down") });
    renderPage();
    expect(await screen.findByText("GitHub is down")).toBeInTheDocument();
    await act(async () => {});
    expect(inboxCalls()).toBe(1);
  });

  it("forgets the stored list when the user disconnects", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 1);
    mockInvoke({
      github_status: { ...SIGNED_IN, source: "token" },
      github_clear_token: SIGNED_OUT,
    });
    renderPage();
    await screen.findByText("Stored change");
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect" }));
    await screen.findByText("Or use a personal access token");
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
  });

  it("keeps showing the stored list, with the problem, when GitHub cannot be reached to check the sign-in", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 1);
    mockInvoke({ github_status: OFFLINE, github_inbox: () => Promise.reject("Could not reach GitHub") });
    renderPage();
    expect(await screen.findByText("Stored change")).toBeInTheDocument();
    expect(screen.getByText(/Could not check your GitHub sign-in/)).toHaveTextContent("Could not reach GitHub");
    expect(screen.queryByText("Or use a personal access token")).not.toBeInTheDocument();
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).not.toBeNull();
    expect(inboxCalls()).toBe(0);
  });

  it("shows sign-in when the check fails and no list is stored", async () => {
    mockInvoke({ github_status: OFFLINE });
    renderPage();
    expect(await screen.findByText("Or use a personal access token")).toBeInTheDocument();
    expect(inboxCalls()).toBe(0);
  });

  it("forgets the stored list when GitHub rejects the token", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 1);
    mockInvoke({ github_status: REJECTED });
    renderPage();
    await screen.findByText("Or use a personal access token");
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
    expect(inboxState().inbox).toBeNull();
    expect(inboxCalls()).toBe(0);
  });

  it("does not loop when the stored list's account differs and the sign-in cannot be read again", async () => {
    // The page read "ana"; the token now fetches "bea"'s list; later status reads fail.
    storeInbox(inbox(summary(1, "Bea change")), 1, "bea");
    let statusReads = 0;
    mockInvoke({
      github_status: () => (++statusReads === 1 ? SIGNED_IN : Promise.reject("keychain locked")),
      github_inbox: () => ({ ...inbox(summary(1, "Bea change")), login: "bea" }),
    });
    renderPage();
    await waitFor(() => expect(inboxCalls()).toBe(1));
    for (let i = 0; i < 5; i++) await act(async () => {});
    expect(inboxCalls()).toBe(1);
    expect(statusReads).toBe(2);
    // The failed read shows, and Refresh tries the sign-in again.
    expect(screen.getByText(/Could not check your GitHub sign-in/)).toHaveTextContent("keychain locked");
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(statusReads).toBe(3));
  });

  it("clears the sign-in warning once a background refresh reaches GitHub", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 1);
    let statusReads = 0;
    mockInvoke({
      github_status: () => (++statusReads === 1 ? OFFLINE : SIGNED_IN),
      github_inbox: inbox(summary(2, "Fresh change")),
    });
    renderPage();
    expect(await screen.findByText(/Could not check your GitHub sign-in/)).toBeInTheDocument();
    await act(async () => {
      await refreshInbox();
    });
    expect(await screen.findByText("Fresh change")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText(/Could not check your GitHub sign-in/)).not.toBeInTheDocument());
    expect(statusReads).toBe(2);
  });

  it("forgets the stored list when there is no credential", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 1);
    mockInvoke({ github_status: SIGNED_OUT });
    renderPage();
    await screen.findByText("Or use a personal access token");
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
    expect(inboxState().inbox).toBeNull();
    expect(inboxCalls()).toBe(0);
  });

  it("reads the sign-in again, once, when the stored list came from another account", async () => {
    // The page read "ana", but the token now belongs to "bea".
    storeInbox(inbox(summary(1, "Bea change")), 1, "bea");
    let statusReads = 0;
    mockInvoke({
      github_status: () => (++statusReads === 1 ? SIGNED_IN : { ...SIGNED_IN, login: "bea" }),
      github_inbox: { ...inbox(summary(1, "Bea change")), login: "bea" },
    });
    renderPage();
    // The stored list shows at once, hides while the first read says "ana",
    // and shows again once the second read and the reload agree on "bea".
    await waitFor(() => expect(statusReads).toBe(2));
    await waitFor(() => expect(screen.getByText("Bea change")).toBeInTheDocument());
    await act(async () => {});
    expect(inboxCalls()).toBe(1);
    expect(statusReads).toBe(2);
  });
});

describe("opening while the sign-in check runs", () => {
  it("shows the stored list at once, then the account once GitHub answers", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 4);
    const status = deferred<typeof SIGNED_IN>();
    mockInvoke({ github_status: () => status.promise });
    renderPage();
    expect(screen.getByText("Stored change")).toBeInTheDocument();
    expect(screen.getByText("Checking your GitHub sign-in…")).toBeInTheDocument();
    await act(async () => status.resolve(SIGNED_IN));
    expect(await screen.findByText(/Signed in as/)).toBeInTheDocument();
    expect(screen.queryByText("Checking your GitHub sign-in…")).not.toBeInTheDocument();
    expect(screen.getByText("Stored change")).toBeInTheDocument();
    expect(inboxCalls()).toBe(0);
  });

  it("waits for the check when no list is stored", () => {
    const status = deferred<typeof SIGNED_IN>();
    mockInvoke({ github_status: () => status.promise });
    renderPage();
    expect(screen.getByText("Checking your GitHub sign-in…")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Refresh" })).not.toBeInTheDocument();
  });

  it("swaps the stored list for sign-in when the check finds the sign-in gone", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 4);
    const status = deferred<typeof SIGNED_OUT>();
    mockInvoke({ github_status: () => status.promise });
    renderPage();
    expect(screen.getByText("Stored change")).toBeInTheDocument();
    await act(async () => status.resolve(SIGNED_OUT));
    expect(await screen.findByText("Or use a personal access token")).toBeInTheDocument();
    expect(screen.queryByText("Stored change")).not.toBeInTheDocument();
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull();
  });

  it("marks a refresh from the Refresh button for the Task Log", async () => {
    storeInbox(inbox(summary(1, "Stored change")), 4);
    const list = deferred<Inbox>();
    mockInvoke({ github_status: SIGNED_IN, github_inbox: () => list.promise });
    renderPage();
    await screen.findByText(/Signed in as/);
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(inboxState()).toMatchObject({ loading: true, logged: true });
    await act(async () => list.resolve(inbox(summary(2, "Fresh change"))));
    expect(inboxState()).toMatchObject({ loading: false, logged: false });
  });
});

describe("the page with the background refresh", () => {
  const MINUTE = 60 * 1000;

  beforeEach(() => resetPullRequestRefreshRatesForTests());

  async function advance(ms: number) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(ms);
    });
  }

  it("checks at once on open, then refreshes at the open rate while the page is open", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
    mockInvoke({
      read_settings: { pull_requests_refresh_open_minutes: 5, pull_requests_refresh_closed_minutes: 30 },
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(2, "Fresh change")),
    });
    await loadPullRequestRefreshRates();
    // Six minutes old: due under the open rate, not the closed one.
    storeInbox(inbox(summary(1, "Stored change")), 6);
    render(<InboxPoller />);
    await advance(MINUTE);
    expect(inboxCalls()).toBe(0);

    const { unmount } = renderPage();
    expect(await screen.findByText("Fresh change")).toBeInTheDocument();
    expect(inboxCalls()).toBe(1);

    await advance(4 * MINUTE);
    expect(inboxCalls()).toBe(1);
    await advance(MINUTE);
    expect(inboxCalls()).toBe(2);

    // Closed again: the 30 minute rate applies.
    unmount();
    await advance(25 * MINUTE);
    expect(inboxCalls()).toBe(2);
    await advance(5 * MINUTE);
    expect(inboxCalls()).toBe(3);
  });
});

describe("reason chips", () => {
  it("opens with Review requested and Mine on, and shows everything when both are off", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(
        summary(1, "Waiting on me"),
        { ...summary(2, "My change"), reasons: ["authored"] },
        { ...summary(3, "Mentions me"), reasons: ["mentioned"] },
      ),
    });
    renderPage();
    expect(await screen.findByText("Waiting on me")).toBeInTheDocument();
    expect(screen.getByText("My change")).toBeInTheDocument();
    expect(screen.queryByText("Mentions me")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Review requested" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Mine" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Mentioned" })).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(screen.getByRole("button", { name: "Review requested" }));
    fireEvent.click(screen.getByRole("button", { name: "Mine" }));
    expect(screen.getByText("Mentions me")).toBeInTheDocument();
  });
});

describe("opening a pull request from elsewhere", () => {
  const pullApi = {
    github_status: SIGNED_IN,
    github_inbox: inbox(summary(1, "First change")),
    github_pull_detail: (args: InvokeArgs) => ({ ...detail(args?.number as number, "Change"), body: `Body ${String(args?.number)}` }),
    github_pull_files: { files: [], truncated: false },
  };

  it("opens a pull request asked for before the page mounted, even one outside the list", async () => {
    mockInvoke(pullApi);
    requestOpenPull({ repo: "acme/web", number: 42 });
    render(page(undefined, undefined, true));
    expect(await screen.findByText("Body 42")).toBeInTheDocument();
  });

  it("opens a pull request asked for while the page shows", async () => {
    mockInvoke(pullApi);
    render(page(undefined, undefined, true));
    await screen.findByText("First change");
    act(() => requestOpenPull({ repo: "acme/web", number: 1 }));
    expect(await screen.findByText("Body 1")).toBeInTheDocument();
  });

  it("opens a pull request outside the scope of a group's page", async () => {
    mockInvoke(pullApi);
    requestOpenPull({ repo: "acme/web", number: 42 });
    render(page({ kind: "keys", keys: new Set([TAG.key]) }, undefined, true));
    expect(await screen.findByText("Body 42")).toBeInTheDocument();
  });

  it("waits for a group's projects before it opens a pull request", async () => {
    mockInvoke(pullApi);
    requestOpenPull({ repo: "acme/web", number: 42 });
    const view = render(page({ kind: "keys", keys: new Set() }, { kind: "loading" }, true));
    await act(async () => {});
    expect(screen.queryByText("Body 42")).not.toBeInTheDocument();
    view.rerender(page({ kind: "keys", keys: new Set([TAG.key]) }, undefined, true));
    expect(await screen.findByText("Body 42")).toBeInTheDocument();
  });

  it.each([
    ["the Tools page", undefined],
    ["a project's page", { kind: "project", key: TAG.key } as const],
  ])("leaves the request alone on %s", async (_name, scope) => {
    mockInvoke(pullApi);
    requestOpenPull({ repo: "acme/web", number: 42 });
    renderPage(scope);
    await screen.findByText("First change");
    await act(async () => {});
    expect(screen.queryByText("Body 42")).not.toBeInTheDocument();
  });
});

describe("cached pull request pages", () => {
  it("opens a preloaded pull request at once, without loading it again", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: { ...detail(1, "First change"), body: "Preloaded description" },
      github_pull_files: { files: [], truncated: false },
    });
    renderPage();
    const row = await screen.findByText("First change");
    await waitFor(() => expect(pullPage("ana", "acme/web", 1)?.files).not.toBeNull());
    const before = detailCalls();
    fireEvent.click(row);
    expect(screen.getByText("Preloaded description")).toBeInTheDocument();
    expect(screen.queryByText("Loading the pull request…")).not.toBeInTheDocument();
    await act(async () => {});
    expect(detailCalls()).toBe(before);
  });

  it("keeps the open pull request showing after it leaves the list", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change"), summary(2, "Second change")),
      github_pull_detail: (args: InvokeArgs) => ({ ...detail(args?.number as number, "Change"), body: `Body ${String(args?.number)}` }),
      github_pull_files: { files: [], truncated: false },
    });
    renderPage();
    fireEvent.click(await screen.findByText("First change"));
    await screen.findByText("Body 1");
    for (let i = 0; i < 2; i++) {
      mockInvoke({
        github_status: SIGNED_IN,
        github_inbox: inbox(summary(2, "Second change")),
        github_pull_detail: (args: InvokeArgs) => detail(args?.number as number, "Change"),
        github_pull_files: { files: [], truncated: false },
      });
      await act(async () => refreshInbox());
    }
    expect(screen.queryByText("Loading the pull request…")).not.toBeInTheDocument();
    expect(screen.getByText("Body 1")).toBeInTheDocument();
  });

  it("keeps showing the last page that loaded when loading the latest fails", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: { ...detail(1, "First change"), body: "Stored description" },
      github_pull_files: { files: [], truncated: false },
    });
    await refreshInbox();
    await waitFor(() => expect(pullPage("ana", "acme/web", 1)?.files).not.toBeNull());
    // A restart keeps the detail, and the page is now over a minute old.
    resetPullPageStoreForTests();
    mockInvoke({
      github_status: SIGNED_IN,
      github_pull_detail: () => Promise.reject("GitHub is down"),
      github_pull_files: () => Promise.reject("GitHub is down"),
    });
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(Date.now() + 2 * 60 * 1000);
    renderPage();
    fireEvent.click(await screen.findByText("First change"));
    expect(screen.getByText("Stored description")).toBeInTheDocument();
    expect(await screen.findByText(/Could not load the latest version.*GitHub is down/)).toBeInTheDocument();
  });
});

describe("switching pull requests", () => {
  it("does not report an earlier pull request's merge on the next one", async () => {
    const merge = deferred<MergeOutcome>();
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change"), summary(2, "Second change")),
      github_pull_detail: (args: InvokeArgs) =>
        args?.number === 1 ? detail(1, "First change") : detail(2, "Second change"),
      github_pull_files: { files: [], truncated: false },
      github_merge_pull: () => merge.promise,
    });
    renderPage();
    fireEvent.click(await screen.findByText("First change"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm merge" }));

    fireEvent.click(screen.getAllByText("Second change")[0]!);
    await screen.findByRole("heading", { name: "Second change" });
    await act(async () => merge.resolve({ merged: true, message: "" }));

    expect(screen.queryByText("Merged.")).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Second change" })).toBeInTheDocument();
  });

  it("closes the merge confirm and reloads when the pull request moved", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: detail(1, "First change"),
      github_pull_files: { files: [], truncated: false },
      github_merge_pull: () => Promise.reject("The pull request changed after you opened it. Refresh and try again."),
    });
    renderPage();
    fireEvent.click(await screen.findByText("First change"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge" }));
    const before = invokeMock.mock.calls.filter(([cmd]) => cmd === "github_pull_detail").length;
    fireEvent.click(screen.getByRole("button", { name: "Confirm merge" }));

    await waitFor(() =>
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "github_pull_detail").length).toBeGreaterThan(before),
    );
    expect(screen.queryByRole("button", { name: "Confirm merge" })).not.toBeInTheDocument();
  });

  it("drops a merged pull request from the list at once, though the search still lists it", async () => {
    const MERGED_AT = "2026-12-21T01:00:00Z";
    let merged = false;
    let mergedLoads = 0;
    // GitHub's search lags the merge, so it keeps listing #1 as open. Its
    // answer arrives after the merged detail has loaded.
    const lagging = deferred<Inbox>();
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: () =>
        merged ? lagging.promise : inbox(summary(1, "First change"), summary(2, "Second change")),
      // Only the first load after the merge answers, so the list alone
      // must keep the lagging row out.
      github_pull_detail: () => {
        if (!merged) return detail(1, "First change");
        mergedLoads += 1;
        return mergedLoads === 1
          ? { ...detail(1, "First change"), state: "MERGED", updatedAt: MERGED_AT }
          : new Promise<never>(() => {});
      },
      github_pull_files: { files: [], truncated: false },
      github_merge_pull: () => {
        merged = true;
        return { merged: true, message: "" };
      },
    });
    renderPage();
    fireEvent.click(await screen.findByText("First change"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge" }));
    const refreshes = inboxCalls();
    fireEvent.click(screen.getByRole("button", { name: "Confirm merge" }));

    expect(await screen.findByText("Merged.")).toBeInTheDocument();
    await waitFor(() => expect(inboxCalls()).toBeGreaterThan(refreshes));
    await screen.findByText("Merged", { exact: true });
    await act(async () =>
      lagging.resolve(inbox({ ...summary(1, "First change"), updatedAt: MERGED_AT }, summary(2, "Second change"))),
    );
    await waitFor(() => expect(inboxState().loading).toBe(false));
    expect(inboxState().inbox?.pulls.map((pull) => pull.title)).toEqual(["Second change"]);
    // The pane still shows the merged pull request; only the heading names it.
    expect(screen.getAllByText("First change")).toHaveLength(1);
    expect(screen.getByRole("heading", { name: "First change" })).toBeInTheDocument();
  });

  it("hides Merge without write access", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: { ...detail(1, "First change"), viewerCanMerge: false },
      github_pull_files: { files: [], truncated: false },
    });
    renderPage();
    fireEvent.click(await screen.findByText("First change"));
    await screen.findByRole("heading", { name: "First change" });
    expect(screen.queryByRole("button", { name: "Merge" })).not.toBeInTheDocument();
  });
});

describe("organisation groups", () => {
  const site = { key: "k-site", name: "Site", repository: null, readOnly: false, owner: "zeta" };
  const twoOrgs = (): Inbox => ({
    login: "ana",
    pulls: [
      summary(1, "Web change"),
      { ...summary(2, "Site change"), repo: "zeta/site", projects: [site] },
      { ...summary(3, "Zeta mine"), repo: "zeta/tools", projects: [], reasons: ["authored"] },
      { ...summary(4, "Zeta mention"), repo: "zeta/tools", projects: [], reasons: ["mentioned"] },
    ],
    truncated: false,
    projects: [TAG, site],
  });

  it("groups the picker by organisation, with each organisation's projects under it", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: twoOrgs() });
    renderPage();
    await screen.findByText("Web change");
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    const options = screen.getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["All projects", "acme", "Web", "zeta", "Site"]);
  });

  it("shows an organisation's pull requests, filtered by the reason chips that are on", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: twoOrgs() });
    renderPage();
    await screen.findByText("Web change");
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    fireEvent.click(screen.getByRole("option", { name: "zeta" }));
    expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("zeta");
    expect(screen.getByText("Site change")).toBeInTheDocument();
    expect(screen.getByText("Zeta mine")).toBeInTheDocument();
    expect(screen.queryByText("Zeta mention")).not.toBeInTheDocument();
    expect(screen.queryByText("Web change")).not.toBeInTheDocument();
  });

  it("lists projects flat when they all share one organisation", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(summary(1, "Web change")) });
    renderPage();
    await screen.findByText("Web change");
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["All projects", "Web"]);
  });
});

describe("scoped lists", () => {
  const api = { key: "k-api", name: "API", repository: null, readOnly: false, owner: "acme" };
  const docs = { key: "k-docs", name: "Docs", repository: null, readOnly: false, owner: "acme" };
  const scopedInbox = (): Inbox => ({
    login: "ana",
    pulls: [summary(1, "Web change"), { ...summary(2, "API change"), projects: [api] }, { ...summary(3, "Docs change"), projects: [docs] }],
    truncated: false,
    projects: [TAG, api, docs],
  });

  it("shows only one project's pull requests, with no project picker", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: scopedInbox(),
      github_project_pulls: projectPulls({ ...summary(2, "API change"), projects: [api] }),
    });
    renderPage({ kind: "project", key: "k-api" });
    expect(await screen.findByText("API change")).toBeInTheDocument();
    expect(screen.queryByText("Web change")).not.toBeInTheDocument();
    expect(screen.queryByText("Docs change")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Project" })).not.toBeInTheDocument();
  });

  it("shows a set of projects' pull requests, and offers only those projects", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: scopedInbox() });
    renderPage({ kind: "keys", keys: new Set(["k-web", "k-docs"]) });
    expect(await screen.findByText("Web change")).toBeInTheDocument();
    expect(screen.getByText("Docs change")).toBeInTheDocument();
    expect(screen.queryByText("API change")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    const options = screen.getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["All projects", "Web", "Docs"]);
  });

  it("shows every project in scope when the picked project leaves the scope", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: scopedInbox() });
    const { rerender } = render(page({ kind: "keys", keys: new Set(["k-web", "k-docs"]) }));
    await screen.findByText("Web change");
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    fireEvent.click(screen.getByRole("option", { name: "Web" }));
    expect(screen.queryByText("Docs change")).not.toBeInTheDocument();

    rerender(page({ kind: "keys", keys: new Set(["k-api", "k-docs"]) }));
    expect(screen.getByText("API change")).toBeInTheDocument();
    expect(screen.getByText("Docs change")).toBeInTheDocument();
    expect(screen.queryByText("Web change")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Project" })).toHaveTextContent("All projects");
  });

  it("closes the open pull request when the scope changes", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: scopedInbox(),
      github_pull_detail: detail(2, "API change"),
      github_pull_files: { files: [], truncated: false },
    });
    const { rerender } = render(page({ kind: "project", key: "k-api" }));
    fireEvent.click(await screen.findByText("API change"));
    await screen.findByRole("heading", { name: "API change" });

    // A fresh copy of the same scope keeps it open.
    rerender(page({ kind: "project", key: "k-api" }));
    expect(screen.getByRole("heading", { name: "API change" })).toBeInTheDocument();

    rerender(page({ kind: "project", key: "k-docs" }));
    expect(screen.queryByRole("heading", { name: "API change" })).not.toBeInTheDocument();
    expect(screen.getByText("Choose a pull request to see it here.")).toBeInTheDocument();
  });

  it("starts Review with agent in the open project when the pull request has several", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      github_inbox: { login: "ana", pulls: [{ ...summary(1, "Shared change"), projects: [TAG, api] }], truncated: false, projects: [TAG, api] },
      github_pull_detail: { ...detail(1, "Shared change"), projects: [TAG, api] },
      github_pull_files: { files: [], truncated: false },
    });
    await act(() => loadAgentSessionsEnabled());
    try {
      render(page({ kind: "project", key: "k-api" }));
      fireEvent.click(await screen.findByText("Shared change"));
      const review = await screen.findByRole("button", { name: /Review with agent/ });
      expect(review).toHaveAttribute("title", expect.stringContaining("in API,"));
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("lists the pull request's agent review, and opens it in its project", async () => {
    const onOpenSession = vi.fn();
    const review = {
      id: "review-1",
      agent: "claude",
      project: TAG.key,
      folder: "/web/.automatic/worktrees/review-pr-1",
      title: "Review #1: First change",
      agentSessionId: null,
      startedAt: "2026-12-18T01:00:00Z",
      updatedAt: "2026-12-18T01:00:00Z",
      running: true,
      activity: "working",
      activitySince: "2026-12-18T01:00:00Z",
      backgroundTasks: 0,
      worktreeBranch: "review/pr-1",
      externalRef: "acme/web#1",
    };
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      agent_session_list: [review],
      agent_session_transcript: [],
      github_inbox: inbox(summary(1, "First change"), summary(2, "Second change")),
      github_pull_detail: (args: InvokeArgs) => (args?.number === 1 ? detail(1, "First change") : detail(2, "Second change")),
      github_pull_files: { files: [], truncated: false },
    });
    await act(() => loadAgentSessionsEnabled());
    try {
      render(
        <AgentSessionsProvider active={false}>
          <PullRequests onOpenSession={onOpenSession} />
        </AgentSessionsProvider>,
      );
      await screen.findByText("Agent review");
      expect(screen.getAllByText("Agent review")).toHaveLength(1);

      fireEvent.click(screen.getByText("First change"));
      const section = await screen.findByRole("region", { name: "Agent sessions" });
      expect(section).toHaveTextContent("Review #1: First change");
      fireEvent.click(within(section).getByRole("button", { name: "Open" }));
      await waitFor(() => expect(onOpenSession).toHaveBeenCalledWith(TAG.key));

      fireEvent.click(screen.getAllByText("Second change")[0]!);
      await screen.findByRole("heading", { name: "Second change" });
      expect(screen.queryByRole("region", { name: "Agent sessions" })).not.toBeInTheDocument();
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("shows the session that opened a pull request, and opens it in its project", async () => {
    const onOpenSession = vi.fn();
    const author = {
      id: "author-1",
      agent: "claude",
      project: TAG.key,
      folder: "/web/.automatic/worktrees/session-20261218-a1b2",
      title: "Fix the login drawer",
      agentSessionId: null,
      startedAt: "2026-12-18T01:00:00Z",
      updatedAt: "2026-12-18T01:00:00Z",
      running: false,
      activity: "idle",
      activitySince: "2026-12-18T01:00:00Z",
      backgroundTasks: 0,
      worktreeBranch: "session/20261218-a1b2",
      archived: true,
    };
    const branch = { headRef: "session/20261218-a1b2" };
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      agent_session_list: [author],
      agent_session_transcript: [],
      github_inbox: inbox({ ...summary(1, "First change"), ...branch }, summary(2, "Second change")),
      github_pull_detail: (args: InvokeArgs) =>
        args?.number === 1 ? { ...detail(1, "First change"), ...branch } : detail(2, "Second change"),
      github_pull_files: { files: [], truncated: false },
    });
    await act(() => loadAgentSessionsEnabled());
    try {
      render(
        <AgentSessionsProvider active={false}>
          <PullRequests onOpenSession={onOpenSession} />
        </AgentSessionsProvider>,
      );
      await screen.findByText("Opened by session");
      expect(screen.getAllByText("Opened by session")).toHaveLength(1);

      fireEvent.click(screen.getByText("First change"));
      const section = await screen.findByRole("region", { name: "Opened by" });
      expect(section).toHaveTextContent("Fix the login drawer");
      fireEvent.click(within(section).getByRole("button", { name: "Open" }));
      await waitFor(() => expect(onOpenSession).toHaveBeenCalledWith(TAG.key));
      expect(invokeMock.mock.calls.some(([cmd, args]) => cmd === "agent_session_transcript" && (args as InvokeArgs)?.sessionId === "author-1")).toBe(true);

      fireEvent.click(screen.getAllByText("Second change")[0]!);
      await screen.findByRole("heading", { name: "Second change" });
      expect(screen.queryByRole("region", { name: "Opened by" })).not.toBeInTheDocument();
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it.each([
    { paused: false, dots: 1 },
    { paused: true, dots: 0 },
  ])("draws $dots dots on a pull request whose working session has paused: $paused", async ({ paused, dots }) => {
    const branch = "session/20261218-a1b2";
    const author = {
      id: "author-1",
      agent: "claude",
      project: TAG.key,
      folder: `/web/.automatic/worktrees/${branch}`,
      title: "Fix the login drawer",
      agentSessionId: null,
      startedAt: "2026-12-18T01:00:00Z",
      updatedAt: "2026-12-18T01:00:00Z",
      running: true,
      activity: "working",
      activitySince: "2026-12-18T01:00:00Z",
      backgroundTasks: 0,
      worktreeBranch: branch,
      paused,
    };
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      agent_session_list: [author],
      agent_session_transcript: [],
      github_inbox: inbox({ ...summary(1, "First change"), headRef: branch }),
    });
    await act(() => loadAgentSessionsEnabled());
    try {
      render(
        <AgentSessionsProvider active={false}>
          <PullRequests onOpenSession={vi.fn()} />
        </AgentSessionsProvider>,
      );
      const pill = await screen.findByText("Opened by session");
      expect(pill.querySelectorAll("[data-session-state]")).toHaveLength(dots);
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it.each([
    { paused: false, dots: 1 },
    { paused: true, dots: 0 },
  ])("draws $dots dots on a pull request whose working review has paused: $paused", async ({ paused, dots }) => {
    const review = {
      id: "review-1",
      agent: "claude",
      project: TAG.key,
      folder: "/web/.automatic/worktrees/review-pr-1",
      title: "Review #1: First change",
      agentSessionId: null,
      startedAt: "2026-12-18T01:00:00Z",
      updatedAt: "2026-12-18T01:00:00Z",
      running: true,
      activity: "working",
      activitySince: "2026-12-18T01:00:00Z",
      backgroundTasks: 0,
      worktreeBranch: "review/pr-1",
      externalRef: "acme/web#1",
      paused,
    };
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      agent_session_list: [review],
      agent_session_transcript: [],
      github_inbox: inbox(summary(1, "First change")),
    });
    await act(() => loadAgentSessionsEnabled());
    try {
      render(
        <AgentSessionsProvider active={false}>
          <PullRequests onOpenSession={vi.fn()} />
        </AgentSessionsProvider>,
      );
      const pill = await screen.findByText("Agent review");
      expect(pill.querySelectorAll("[data-session-state]")).toHaveLength(dots);
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("shows the scope's notice in place of the list", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: scopedInbox() });
    const { rerender } = render(page({ kind: "keys", keys: new Set() }, { kind: "loading" }));
    expect(await screen.findByText("Reading the projects…")).toBeInTheDocument();
    expect(screen.queryByText("No pull requests match.")).not.toBeInTheDocument();
    rerender(page({ kind: "keys", keys: new Set() }, { kind: "error", message: "Could not read the projects" }));
    expect(screen.getByText("Could not read the projects")).toBeInTheDocument();
    expect(screen.queryByText("No pull requests match.")).not.toBeInTheDocument();
  });
});

describe("a project's page", () => {
  const WEB: PullScope = { kind: "project", key: TAG.key };
  const api = { ...TAG, key: "k-api", name: "API" };
  const outside = { ...summary(20, "Outside change"), isCrossRepository: true };
  const pressed = (name: string) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
  const projectCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_project_pulls").length;

  it("lists a pull request that does not involve the user, which a group's page does not", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "Waiting on me")),
      github_project_pulls: projectPulls(outside, summary(1, "Waiting on me")),
    });
    const { rerender } = render(page(WEB));
    expect(await screen.findByText("Outside change")).toBeInTheDocument();
    expect(screen.getAllByText("Waiting on me")).toHaveLength(1);
    rerender(page({ kind: "keys", keys: new Set([TAG.key]) }));
    expect(screen.getByText("Waiting on me")).toBeInTheDocument();
    expect(screen.queryByText("Outside change")).not.toBeInTheDocument();
  });

  it("starts with the chips off, filters by them, and resets them with the scope", async () => {
    const mentioned = { ...summary(2, "Mentions me"), reasons: ["mentioned" as const] };
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "Waiting on me"), mentioned),
      github_project_pulls: projectPulls(summary(1, "Waiting on me"), mentioned, outside),
    });
    const { rerender } = render(page(WEB));
    await screen.findByText("Outside change");
    for (const chip of ["Review requested", "Mine", "Assigned", "Mentioned"]) expect(pressed(chip)).toBe("false");
    expect(screen.getByText("Mentions me")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Mentioned" }));
    expect(screen.getByText("Mentions me")).toBeInTheDocument();
    expect(screen.queryByText("Outside change")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Mentioned" }));
    fireEvent.click(screen.getByRole("button", { name: "Assigned" }));
    expect(screen.getByText("No pull requests match.")).toBeInTheDocument();

    rerender(page(undefined));
    expect(pressed("Review requested")).toBe("true");
    expect(pressed("Mine")).toBe("true");
    expect(pressed("Assigned")).toBe("false");
    rerender(page(WEB));
    expect(pressed("Review requested")).toBe("false");
    await act(async () => {});
  });

  it("keeps the user's chips when a group changes or another one opens", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(summary(1, "Waiting on me")) });
    const keys = (...list: string[]): PullScope => ({ kind: "keys", keys: new Set(list) });
    const { rerender } = render(page(keys(TAG.key)));
    await screen.findByText("Waiting on me");
    fireEvent.click(screen.getByRole("button", { name: "Mentioned" }));
    fireEvent.click(screen.getByRole("button", { name: "Mine" }));
    for (const scope of [keys(TAG.key, "k-added"), keys("k-other"), undefined]) {
      rerender(page(scope));
      expect(pressed("Mentioned")).toBe("true");
      expect(pressed("Mine")).toBe("false");
    }
  });

  it("says so when the project holds no GitHub repository", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: { ...projectPulls(), repositoryCount: 0 },
    });
    renderPage(WEB);
    expect(await screen.findByText("No GitHub repository was found in this project's folder.")).toBeInTheDocument();
    expect(screen.queryByText(/^No (open )?pull requests/)).not.toBeInTheDocument();
  });

  it("names a folder it could not read, and does not say there is no repository", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: { ...projectPulls(), repositoryCount: 0, unreadableFolders: ["a", "b", "c", "d", "e", "f", "g"] },
    });
    renderPage(WEB);
    expect(await screen.findByText("Could not read the pull requests in a, b, c, d, e and 2 more.")).toBeInTheDocument();
    await waitFor(() => expect(inboxState().loading).toBe(false));
    expect(screen.queryByText(/^No /)).not.toBeInTheDocument();
  });

  it("says when not every repository was read, and does not say there are none", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: { ...projectPulls(), repositoryCount: 60, skippedCount: 10 },
    });
    renderPage(WEB);
    expect(await screen.findByText(/Not every repository was read/)).toHaveTextContent(
      "This project has 60 GitHub repositories, and Automatic reads 50 of them.",
    );
    await waitFor(() => expect(inboxState().loading).toBe(false));
    expect(screen.queryByText(/^No /)).not.toBeInTheDocument();
  });

  it("never asks for a project's list outside a project", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(summary(1, "Waiting on me")) });
    const { rerender } = render(page(undefined));
    await screen.findByText("Waiting on me");
    rerender(page({ kind: "keys", keys: new Set([TAG.key]) }));
    await act(async () => {});
    expect(projectCalls()).toBe(0);
  });

  it("says there are none only once every list loaded", async () => {
    const list = deferred<ProjectPulls>();
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox(), github_project_pulls: () => list.promise });
    renderPage(WEB);
    expect(await screen.findByText("Loading pull requests…")).toBeInTheDocument();
    await waitFor(() => expect(inboxState().inbox).not.toBeNull());
    expect(screen.queryByText(/^No (open )?pull requests/)).not.toBeInTheDocument();
    await act(async () => list.resolve(projectPulls()));
    expect(screen.getByText("No open pull requests in this project.")).toBeInTheDocument();
    expect(screen.queryByText("Loading pull requests…")).not.toBeInTheDocument();
  });

  it("shows the error, and does not say there are none, when the project's list fails", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: () => Promise.reject("GitHub is down"),
    });
    renderPage(WEB);
    expect(await screen.findByText("GitHub is down")).toBeInTheDocument();
    await act(async () => {});
    expect(screen.queryByText(/^No (open )?pull requests/)).not.toBeInTheDocument();
    expect(projectCalls()).toBe(1);
  });

  it("shows an error both lists share once", async () => {
    const down = () => Promise.reject("GitHub is down");
    mockInvoke({ github_status: SIGNED_IN, github_inbox: down, github_project_pulls: down });
    renderPage(WEB);
    await waitFor(() => expect(inboxState().error).not.toBeNull());
    expect(await screen.findAllByText("GitHub is down")).toHaveLength(1);
  });

  it("names the repositories it could not read, and does not say there are none", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: { ...projectPulls(), unreadable: ["acme/gone", "acme/secret"] },
    });
    renderPage(WEB);
    expect(await screen.findByText("Could not read the pull requests in acme/gone, acme/secret.")).toBeInTheDocument();
    await waitFor(() => expect(inboxState().loading).toBe(false));
    expect(screen.queryByText(/^No (open )?pull requests/)).not.toBeInTheDocument();
  });

  it("says when the project has more pull requests than were read", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: { ...projectPulls(outside), truncated: true },
    });
    renderPage(WEB);
    expect(await screen.findByText("Only the most recent pull requests are shown.")).toBeInTheDocument();
  });

  it("refreshes both lists, and shows the age of the older one", async () => {
    storeInbox(inbox(summary(1, "Waiting on me")), 4);
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "Waiting on me")),
      github_project_pulls: projectPulls(summary(1, "Waiting on me"), outside),
    });
    renderPage(WEB);
    await screen.findByText("Outside change");
    expect(screen.getByText("Updated 4m ago")).toBeInTheDocument();
    expect(inboxCalls()).toBe(0);
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("Updated just now")).toBeInTheDocument();
    expect(inboxCalls()).toBe(1);
    expect(projectCalls()).toBe(2);
  });

  it("never shows one project's list, or its late answer, in another", async () => {
    const late = deferred<ProjectPulls>();
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: (args: InvokeArgs) =>
        args?.project === TAG.key ? late.promise : projectPulls({ ...summary(5, "API change"), projects: [api] }),
    });
    const { rerender } = render(page(WEB));
    await waitFor(() => expect(projectCalls()).toBe(1));
    rerender(page({ kind: "project", key: api.key }));
    expect(await screen.findByText("API change")).toBeInTheDocument();
    await act(async () => late.resolve(projectPulls(outside)));
    expect(screen.queryByText("Outside change")).not.toBeInTheDocument();
    rerender(page(WEB));
    expect(screen.getByText("Outside change")).toBeInTheDocument();
    expect(screen.queryByText("API change")).not.toBeInTheDocument();
    await act(async () => {});
  });

  it("hides a list fetched as another account, and settles on the new one", async () => {
    let statusReads = 0;
    storeInbox(inbox(), 1);
    mockInvoke({
      github_status: () => ({ ...SIGNED_IN, login: ++statusReads === 1 ? "ana" : "bea" }),
      github_inbox: { ...inbox(), login: "bea" },
      github_project_pulls: { ...projectPulls(outside), login: "bea" },
    });
    renderPage(WEB);
    expect(await screen.findByText("Outside change")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText("bea")).toBeInTheDocument());
    for (let i = 0; i < 5; i++) await act(async () => {});
    expect(statusReads).toBeLessThanOrEqual(3);
    expect(projectCalls()).toBeLessThanOrEqual(3);
  });

  it("forgets the project's list when the user disconnects", async () => {
    mockInvoke({
      github_status: { ...SIGNED_IN, source: "token" },
      github_clear_token: SIGNED_OUT,
      github_inbox: inbox(),
      github_project_pulls: projectPulls(outside),
    });
    renderPage(WEB);
    await screen.findByText("Outside change");
    fireEvent.click(await screen.findByRole("button", { name: "Disconnect" }));
    await screen.findByText("Or use a personal access token");
    expect(projectPullsState(TAG.key).list).toBeNull();
  });

  it("loads the open pull request again when its row in the project's list changes", async () => {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: projectPulls(outside),
      github_pull_detail: detail(20, "Outside change"),
      github_pull_files: { files: [], truncated: false },
    });
    renderPage(WEB);
    fireEvent.click(await screen.findByText("Outside change"));
    await screen.findByRole("heading", { name: "Outside change" });
    const before = detailCalls();
    const updatedAt = "2026-12-22T00:00:00Z";
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: projectPulls({ ...outside, updatedAt }),
      github_pull_detail: { ...detail(20, "Outside change"), updatedAt, body: "New description" },
      github_pull_files: { files: [], truncated: false },
    });
    await act(async () => refreshProjectPulls(TAG.key));
    expect(await screen.findByText("New description")).toBeInTheDocument();
    expect(detailCalls()).toBe(before + 1);
  });

  it("drops a pull request merged here at once, though a refresh still lists it", async () => {
    const MERGED_AT = "2026-12-21T01:00:00Z";
    let merged = false;
    const row = () => (merged ? { ...outside, updatedAt: MERGED_AT } : outside);
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(),
      github_project_pulls: () => projectPulls(row(), summary(2, "Second change")),
      github_pull_detail: () =>
        merged ? { ...detail(20, "Outside change"), state: "MERGED", updatedAt: MERGED_AT } : detail(20, "Outside change"),
      github_pull_files: { files: [], truncated: false },
      github_merge_pull: () => {
        merged = true;
        return { merged: true, message: "" };
      },
    });
    renderPage(WEB);
    fireEvent.click(await screen.findByText("Outside change"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge" }));
    const refreshes = projectCalls();
    fireEvent.click(screen.getByRole("button", { name: "Confirm merge" }));
    await screen.findByText("Merged.");
    await waitFor(() => expect(projectCalls()).toBeGreaterThan(refreshes));
    await act(async () => refreshProjectPulls(TAG.key));
    // Only the pane's heading still names it.
    expect(screen.getAllByText("Outside change")).toHaveLength(1);
    expect(screen.getByText("Second change")).toBeInTheDocument();
  });
});

describe("Review with agent", () => {
  const untrusted = untrustedFolder("/web/.automatic/worktrees/review-pr-1", "fp");
  const worktree = { folder: untrusted.folder, branch: "review/pr-1", warnings: [], trust: untrusted };
  const worktreeCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_create_review_worktree").length;

  /**
   * Route a review of pull request 1 whose worktree call answers `made`,
   * and whose session start answers `started`. `routes` add or replace
   * routes.
   */
  function mockReview(
    made: () => Promise<unknown>,
    started: Promise<unknown> = Promise.resolve("session-1"),
    routes: Record<string, unknown> = {},
  ) {
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      github_inbox: inbox(summary(1, "First change"), summary(2, "Second change")),
      github_pull_detail: (args: InvokeArgs) => (args?.number === 1 ? detail(1, "First change") : detail(2, "Second change")),
      agent_session_worktree_trust: untrusted,
      github_pull_files: { files: [], truncated: false },
      agent_session_create_review_worktree: made,
      agent_session_trust_worktree: null,
      agent_session_list_agents: [agentSetup({ label: "Claude" })],
      agent_session_models: [],
      agent_session_start: () => started,
      agent_session_prompt: "sent",
      agent_session_list: [],
      agent_session_transcript: [],
      ...routes,
    });
  }

  async function openFirst() {
    fireEvent.click((await screen.findAllByText("First change"))[0]!);
    await screen.findByRole("heading", { name: "First change" });
  }

  it("shows the step running, and keeps the run when the user leaves the pull request and comes back", async () => {
    const made = deferred<unknown>();
    mockReview(() => made.promise);
    await act(() => loadAgentSessionsEnabled());
    try {
      renderPage();
      await openFirst();
      fireEvent.click(await screen.findByRole("button", { name: /Review with agent/ }));
      const fetching = await screen.findByRole("button", { name: /Fetching #1 from GitHub…/ });
      expect(fetching).toBeDisabled();

      // Another pull request unmounts the pane while the fetch runs.
      fireEvent.click(screen.getAllByText("Second change")[0]!);
      await screen.findByRole("heading", { name: "Second change" });

      // Back while the fetch still runs: the new pane shows the step, disabled.
      await openFirst();
      expect(await screen.findByRole("button", { name: /Fetching #1 from GitHub…/ })).toBeDisabled();
      fireEvent.click(screen.getAllByText("Second change")[0]!);
      await screen.findByRole("heading", { name: "Second change" });
      await act(async () => made.resolve(worktree));

      await openFirst();
      expect(await screen.findByText("Trust this folder?")).toBeInTheDocument();
      expect(worktreeCalls()).toBe(1);
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("keeps a waiting trust review when the page is opened again, and reuses the worktree", async () => {
    const started = deferred<unknown>();
    mockReview(() => Promise.resolve(worktree), started.promise);
    await act(() => loadAgentSessionsEnabled());
    try {
      const first = renderPage();
      await openFirst();
      fireEvent.click(await screen.findByRole("button", { name: /Review with agent/ }));
      await screen.findByText("Trust this folder?");
      // Leaving the page unmounts it.
      first.unmount();

      renderPage();
      await openFirst();
      expect(await screen.findByText("Trust this folder?")).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      expect(screen.queryByText("Trust this folder?")).not.toBeInTheDocument();

      // A retry shows the same worktree's trust review without fetching again.
      fireEvent.click(screen.getByRole("button", { name: /Review with agent/ }));
      fireEvent.click(await screen.findByRole("button", { name: "Trust and start" }));
      expect(await screen.findByRole("button", { name: /Starting the session…/ })).toBeDisabled();
      expect(worktreeCalls()).toBe(1);
      await act(async () => started.resolve("session-1"));
      await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_prompt")).toBe(true));
      expect(await screen.findByRole("button", { name: /Review with agent/ })).toBeEnabled();
      // The finished run leaves nothing in the store.
      expect(reviewRunCountForTests()).toBe(0);
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("makes the worktree again when the one made before is gone", async () => {
    mockReview(() => Promise.resolve(worktree), undefined, {
      agent_session_worktree_trust: () => Promise.reject("Could not find the folder"),
    });
    await act(() => loadAgentSessionsEnabled());
    try {
      renderPage();
      await openFirst();
      fireEvent.click(await screen.findByRole("button", { name: /Review with agent/ }));
      await screen.findByText("Trust this folder?");
      fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

      fireEvent.click(screen.getByRole("button", { name: /Review with agent/ }));
      await screen.findByText("Trust this folder?");
      expect(worktreeCalls()).toBe(2);
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("lets the user dismiss a failed review's error", async () => {
    mockReview(() => Promise.reject("git could not fetch pull request #1"));
    await act(() => loadAgentSessionsEnabled());
    try {
      renderPage();
      await openFirst();
      fireEvent.click(await screen.findByRole("button", { name: /Review with agent/ }));
      expect(await screen.findByText("git could not fetch pull request #1")).toBeInTheDocument();
      fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByText("git could not fetch pull request #1")).not.toBeInTheDocument();
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("drops a waiting trust review once the pull request is merged", async () => {
    mockReview(() => Promise.resolve(worktree));
    await act(() => loadAgentSessionsEnabled());
    try {
      const first = renderPage();
      await openFirst();
      fireEvent.click(await screen.findByRole("button", { name: /Review with agent/ }));
      await screen.findByText("Trust this folder?");
      first.unmount();

      // The pull request was merged meanwhile.
      resetPullPageStoreForTests();
      mockReview(() => Promise.resolve(worktree), undefined, {
        github_pull_detail: { ...detail(1, "First change"), state: "MERGED" },
      });
      renderPage();
      await openFirst();
      expect(screen.queryByText("Trust this folder?")).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Trust and start" })).not.toBeInTheDocument();
      await waitFor(() => expect(reviewRunCountForTests()).toBe(0));
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });
});

describe("Merge with conflicts", () => {
  function mockConflict(overrides: Partial<ReturnType<typeof detail>> = {}) {
    mockInvoke({
      github_status: SIGNED_IN,
      read_settings: { agent_sessions_enabled: true },
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: { ...detail(1, "First change"), mergeable: "CONFLICTING", ...overrides },
      github_pull_files: { files: [], truncated: false },
      agent_session_list: [],
      agent_session_transcript: [],
    });
  }

  async function openFirst() {
    fireEvent.click((await screen.findAllByText("First change"))[0]!);
    await screen.findByRole("heading", { name: "First change" });
  }

  it("turns Merge off and offers Fix with agent", async () => {
    mockConflict();
    await act(() => loadAgentSessionsEnabled());
    try {
      renderPage();
      await openFirst();
      expect(await screen.findByRole("button", { name: /^Merge$/ })).toBeDisabled();
      const fix = screen.getByRole("button", { name: /Fix with agent/ });
      expect(fix).toBeEnabled();
      expect(fix).toHaveAttribute("title", expect.stringContaining("merges main into this branch"));
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("offers no Fix with agent for a branch in a fork", async () => {
    mockConflict({ isCrossRepository: true });
    await act(() => loadAgentSessionsEnabled());
    try {
      renderPage();
      await openFirst();
      expect(await screen.findByRole("button", { name: /^Merge$/ })).toBeDisabled();
      expect(screen.queryByRole("button", { name: /Fix with agent/ })).not.toBeInTheDocument();
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("keeps Merge on and shows no Fix with agent without conflicts", async () => {
    mockConflict({ mergeable: "MERGEABLE" });
    await act(() => loadAgentSessionsEnabled());
    try {
      renderPage();
      await openFirst();
      expect(await screen.findByRole("button", { name: /^Merge$/ })).toBeEnabled();
      expect(screen.queryByRole("button", { name: /Fix with agent/ })).not.toBeInTheDocument();
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });
});

describe("large diffs", () => {
  const file = (size: number) => ({
    filename: "a.ts",
    previousFilename: null,
    status: "modified",
    additions: 1,
    deletions: 0,
    patch: "x".repeat(size),
  });

  it("start collapsed past the size or file count limits", () => {
    expect(startsOpen(file(100), 3)).toBe(true);
    expect(startsOpen(file(50_000), 3)).toBe(false);
    expect(startsOpen(file(100), 200)).toBe(false);
  });
});

describe("pull request text written for GitHub", () => {
  it("renders the HTML in the description and in reviews", async () => {
    const pull = detail(1, "First change");
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: {
        ...pull,
        body: '<!-- BEGIN -->\nEdits `extractor/Dockerfile`.\n\n<div><a href="https://cursor.com/x"><img alt="Open in Web" src="https://cursor.com/x.png"></a></div>',
        reviews: [{ author: "bot", state: "COMMENTED", body: "<!-- marker -->\n<b>Looks fine</b>", submitted_at: "2026-12-20T00:00:00Z" }],
      },
      github_pull_files: { files: [], truncated: false },
      get_project_memories: {},
      agent_session_list: [],
    });
    render(page());
    fireEvent.click((await screen.findAllByText("First change"))[0]!);
    expect((await screen.findByRole("link", { name: "Open in Web" })).getAttribute("href")).toBe("https://cursor.com/x");
    expect(screen.getByText("extractor/Dockerfile").tagName).toBe("CODE");
    expect(screen.getByText("Looks fine").tagName).toBe("B");
    expect(screen.queryByText(/<!--/)).toBeNull();
  });
});

describe("selected pull request text", () => {
  const BODY = "Run the migration before the backfill.";

  /** Route pull request 1 with `BODY` as its description. `routes` add or replace routes. */
  function mockPull(routes: Record<string, unknown> = {}) {
    mockInvoke({
      github_status: SIGNED_IN,
      github_inbox: inbox(summary(1, "First change")),
      github_pull_detail: { ...detail(1, "First change"), body: BODY },
      github_pull_files: { files: [], truncated: false },
      get_project_memories: {},
      agent_session_list: [],
      ...routes,
    });
  }

  async function openFirst(onOpenSession = vi.fn()) {
    render(
      <AgentSessionsProvider active={false}>
        <PullRequests onOpenSession={onOpenSession} />
      </AgentSessionsProvider>,
    );
    fireEvent.click((await screen.findAllByText("First change"))[0]!);
    await screen.findByText(BODY);
  }

  /** Select `text` and release the mouse, as a user would. */
  function select(text: string) {
    const node = screen.getByText(text);
    const range = document.createRange();
    range.selectNodeContents(node);
    const selection = window.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    fireEvent.mouseUp(node);
  }

  it("lets the whole pane be selected, as the app body is not", async () => {
    mockPull();
    await openFirst();
    expect(screen.getByRole("heading", { name: "First change" }).closest(".select-text")).not.toBeNull();
  });

  it("quotes selected description text in the review box", async () => {
    mockPull();
    await openFirst();
    select(BODY);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Quote in message" }));
    expect(screen.getByRole("textbox", { name: "Review comment" })).toHaveValue(`> ${BODY}`);
  });

  it("saves selected text as a memory of the pull request's project, with the pull request as source", async () => {
    mockPull({ store_memory: "ok" });
    await openFirst();
    select(BODY);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Save as memory" }));
    const save = await screen.findByRole("button", { name: "Save memory" });
    const key = (screen.getByRole("textbox", { name: "Key" }) as HTMLInputElement).value;
    expect(key).not.toBe("");
    await waitFor(() => expect(save).toBeEnabled());
    fireEvent.click(save);
    await waitFor(() =>
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "store_memory")).toEqual([
        [
          "store_memory",
          {
            project: TAG.key,
            key,
            value: BODY,
            source: "github-pr:acme/web#1",
          },
        ],
      ]),
    );
    expect(await screen.findByText(`Saved as memory in Web: ${key}`)).toBeInTheDocument();
  });

  it("offers no menu for text outside the description and reviews", async () => {
    mockPull();
    await openFirst();
    const heading = screen.getByRole("heading", { name: "First change" });
    const range = document.createRange();
    range.selectNodeContents(heading);
    window.getSelection()!.removeAllRanges();
    window.getSelection()!.addRange(range);
    fireEvent.mouseUp(heading);
    await act(async () => {});
    expect(screen.queryByRole("menu", { name: "Selected text" })).toBeNull();
  });

  it("opens selected text in a new session in the project when agents are on", async () => {
    mockPull({ read_settings: { agent_sessions_enabled: true } });
    await act(() => loadAgentSessionsEnabled());
    try {
      const onOpenSession = vi.fn();
      await openFirst(onOpenSession);
      select(BODY);
      fireEvent.click(await screen.findByRole("menuitem", { name: "Open in new session" }));
      expect(onOpenSession).toHaveBeenCalledWith(TAG.key);
    } finally {
      resetAgentSessionsEnabledForTests();
    }
  });

  it("hides Open in new session while agents are off", async () => {
    mockPull();
    await openFirst();
    select(BODY);
    await screen.findByRole("menuitem", { name: "Quote in message" });
    expect(screen.queryByRole("menuitem", { name: "Open in new session" })).toBeNull();
  });
});
