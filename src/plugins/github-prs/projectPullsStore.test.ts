import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deferred, detail, inbox, projectPulls, summary } from "./fixtures";
import { applyPullDetail, clearInbox, inboxState, markPullMerged, refreshInbox, resetInboxStoreForTests } from "./inboxStore";
import {
  KEPT_PROJECTS,
  openProjectPulls,
  PROJECT_FRESH_MS,
  projectPullsState,
  refreshProjectPulls,
} from "./projectPullsStore";
import { resetPullPageStoreForTests } from "./pullPageStore";
import type { ProjectPulls } from "./types";

const KEY = "k-web";
const calls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_project_pulls").length;
const projectTitles = (key = KEY) => projectPullsState(key).list?.pulls.map((pull) => pull.title);
const inboxTitles = () => inboxState().inbox?.pulls.map((pull) => pull.title);

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  resetInboxStoreForTests();
  resetPullPageStoreForTests();
});
afterEach(() => vi.useRealTimers());

describe("project pull request lists", () => {
  it("loads one project's list by its key", async () => {
    mockInvoke({ github_project_pulls: projectPulls(summary(1, "Outside change")) });
    await refreshProjectPulls(KEY);
    expect(invokeMock).toHaveBeenCalledWith("github_project_pulls", { project: KEY });
    expect(projectPullsState(KEY)).toMatchObject({ loading: false, error: null });
    expect(projectPullsState(KEY).refreshedAt).not.toBeNull();
    expect(projectTitles()).toEqual(["Outside change"]);
    expect(projectPullsState("k-other").list).toBeNull();
  });

  it("records when the request started apart from when it ended", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    const answer = deferred<ProjectPulls>();
    mockInvoke({ github_project_pulls: () => answer.promise });
    const start = Date.now();
    const running = refreshProjectPulls(KEY);
    vi.setSystemTime(start + 9000);
    answer.resolve(projectPulls());
    await running;
    expect(projectPullsState(KEY)).toMatchObject({ requestedAt: start, refreshedAt: start + 9000 });
  });

  it("shares one request per project between callers", async () => {
    const answer = deferred<ProjectPulls>();
    mockInvoke({ github_project_pulls: () => answer.promise });
    const running = [refreshProjectPulls(KEY), refreshProjectPulls(KEY), refreshProjectPulls("k-other")];
    expect(calls()).toBe(2);
    answer.resolve(projectPulls());
    await Promise.all(running);
    await refreshProjectPulls(KEY);
    expect(calls()).toBe(3);
  });

  it("keeps the last list and shows the error when a refresh fails", async () => {
    mockInvoke({ github_project_pulls: projectPulls(summary(1, "Kept")) });
    await refreshProjectPulls(KEY);
    mockInvoke({ github_project_pulls: () => Promise.reject("GitHub is down") });
    await refreshProjectPulls(KEY);
    expect(projectTitles()).toEqual(["Kept"]);
    expect(projectPullsState(KEY)).toMatchObject({ loading: false, error: "GitHub is down" });
  });

  it("loads on open only when the list is missing, failed or a minute old", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    mockInvoke({ github_project_pulls: projectPulls() });
    openProjectPulls(KEY);
    await refreshProjectPulls(KEY);
    expect(calls()).toBe(1);
    openProjectPulls(KEY);
    expect(calls()).toBe(1);
    vi.setSystemTime(Date.now() + PROJECT_FRESH_MS);
    openProjectPulls(KEY);
    expect(calls()).toBe(2);
    await refreshProjectPulls(KEY);

    mockInvoke({ github_project_pulls: () => Promise.reject("GitHub is down") });
    await refreshProjectPulls(KEY);
    openProjectPulls(KEY);
    expect(calls()).toBe(4);
  });

  it("ignores an answer that arrives after a clear", async () => {
    const late = deferred<ProjectPulls>();
    mockInvoke({ github_project_pulls: () => late.promise });
    const running = refreshProjectPulls(KEY);
    clearInbox();
    expect(projectPullsState(KEY).loading).toBe(false);
    late.resolve(projectPulls(summary(1, "Old account change")));
    await running;
    expect(projectPullsState(KEY).list).toBeNull();
  });

  it("drops every list, and late answers, when the inbox loads as another account", async () => {
    const late = deferred<ProjectPulls>();
    mockInvoke({
      github_inbox: { ...inbox(), login: "bea" },
      github_project_pulls: (args: InvokeArgs) => (args?.project === KEY ? projectPulls(summary(1, "Ana's")) : late.promise),
    });
    await refreshProjectPulls(KEY);
    const running = refreshProjectPulls("k-late");
    await refreshInbox();
    expect(projectPullsState(KEY).list).toBeNull();
    late.resolve(projectPulls(summary(2, "Ana's too")));
    await running;
    expect(projectPullsState("k-late").list).toBeNull();
  });

  it("holds one account's lists when a project's answer shows the account changed", async () => {
    mockInvoke({ github_project_pulls: projectPulls(summary(1, "Ana's")) });
    await refreshProjectPulls(KEY);
    mockInvoke({ github_project_pulls: { ...projectPulls(summary(2, "Bea's")), login: "bea" } });
    await refreshProjectPulls("k-other");
    expect(projectPullsState(KEY).list).toBeNull();
    expect(projectPullsState("k-other")).toMatchObject({ loading: false, list: { login: "bea" } });
  });

  it("keeps a limited number of projects, dropping the ones refreshed longest ago", async () => {
    mockInvoke({ github_project_pulls: projectPulls() });
    for (let i = 0; i < KEPT_PROJECTS; i++) await refreshProjectPulls(`k-${i}`);
    await refreshProjectPulls("k-0");
    await refreshProjectPulls("k-new");
    expect(projectPullsState("k-1").list).toBeNull();
    expect(projectPullsState("k-0").list).not.toBeNull();
    expect(projectPullsState("k-new").list).not.toBeNull();
  });
});

describe("a pull request that closes", () => {
  const MERGED_AT = "2026-12-21T01:00:00Z";
  const closed = { ...detail(1, "First"), state: "MERGED" as const, updatedAt: MERGED_AT };
  const row = () => ({ ...summary(1, "First"), updatedAt: MERGED_AT });

  async function load(inboxRows = [summary(1, "First"), summary(2, "Second")], projectRows = inboxRows) {
    mockInvoke({ github_inbox: inbox(...inboxRows), github_project_pulls: projectPulls(...projectRows) });
    await Promise.all([refreshInbox(), refreshProjectPulls(KEY)]);
  }

  it.each([
    ["merged here", () => markPullMerged("ana", "Acme/Web", 1)],
    ["found merged", () => applyPullDetail("ana", closed)],
    ["found closed", () => applyPullDetail("ana", { ...closed, state: "CLOSED" })],
  ])("leaves both lists at once when %s", async (_, close) => {
    await load();
    close();
    expect(inboxTitles()).toEqual(["Second"]);
    expect(projectTitles()).toEqual(["Second"]);
    // Both lag, so both still list it.
    await load([row(), summary(2, "Second")]);
    expect(inboxTitles()).toEqual(["Second"]);
    expect(projectTitles()).toEqual(["Second"]);
  });

  it("stays out of the lagging inbox after the project's list caught up", async () => {
    await load();
    markPullMerged("ana", "acme/web", 1);
    applyPullDetail("ana", closed);
    for (let i = 0; i < 2; i++) {
      await load([row(), summary(2, "Second")], [summary(2, "Second")]);
      expect(inboxTitles()).toEqual(["Second"]);
    }
  });

  it("stays out of a lagging project list though the inbox never listed it", async () => {
    await load([], [summary(1, "First")]);
    markPullMerged("ana", "acme/web", 1);
    await load([], [row()]);
    await load([], [row()]);
    expect(projectTitles()).toEqual([]);
  });

  it("stays out of a project list that first loads after the merge", async () => {
    mockInvoke({ github_inbox: inbox(summary(1, "First")), github_project_pulls: projectPulls(row()) });
    await refreshInbox();
    applyPullDetail("ana", closed);
    await refreshProjectPulls(KEY);
    expect(projectTitles()).toEqual([]);
  });

  it.each([
    ["an unreadable repository", { unreadable: ["ACME/web"] }],
    ["a folder whose repository is unknown", { unreadableFolders: ["web"] }],
    ["a repository left out", { skippedCount: 1 }],
  ])("does not take %s as proof that the list caught up", async (_, over) => {
    await load();
    markPullMerged("ana", "acme/web", 1);
    mockInvoke({ github_project_pulls: { ...projectPulls(), ...over } });
    await refreshProjectPulls(KEY);
    mockInvoke({ github_project_pulls: projectPulls(row()) });
    await refreshProjectPulls(KEY);
    expect(projectTitles()).toEqual([]);
  });

  it("shows again in both lists when it changed since, such as when reopened", async () => {
    await load();
    applyPullDetail("ana", { ...closed, state: "CLOSED" });
    await load([{ ...row(), updatedAt: "2026-12-21T02:00:00Z" }]);
    expect(inboxTitles()).toEqual(["First"]);
    expect(projectTitles()).toEqual(["First"]);
  });

  it("is not brought back by an older open detail", async () => {
    await load();
    markPullMerged("ana", "acme/web", 1);
    applyPullDetail("ana", detail(1, "First"));
    await load();
    expect(projectTitles()).toEqual(["Second"]);
    expect(inboxTitles()).toEqual(["Second"]);
  });

  it("leaves another account's lists alone", async () => {
    await load();
    markPullMerged("bea", "acme/web", 1);
    applyPullDetail("bea", closed);
    expect(projectTitles()).toEqual(["First", "Second"]);
  });

  it("updates an open pull request's row in both lists, each keeping its reasons", async () => {
    await load();
    applyPullDetail("ana", { ...detail(1, "Renamed"), updatedAt: MERGED_AT, reviewDecision: "APPROVED" });
    expect(projectPullsState(KEY).list?.pulls[0]).toMatchObject({ title: "Renamed", reviewDecision: "APPROVED", reasons: [] });
    expect(inboxState().inbox?.pulls[0]).toMatchObject({ title: "Renamed", reasons: ["reviewRequested"] });
  });
});
