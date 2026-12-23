import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deferred, detail, inbox, summary } from "./fixtures";
import { clearInbox, resetInboxStoreForTests } from "./inboxStore";
import {
  clearPulls,
  openPull,
  parseStoredPulls,
  preloadPulls,
  PRELOAD_CONCURRENCY,
  PRELOAD_FAILURE_LIMIT,
  PRELOAD_LIMIT,
  PULL_STORAGE_KEY,
  PULL_STORAGE_VERSION,
  pullFingerprint,
  pullKey,
  pullPage,
  resetPullPageStoreForTests,
  setFilesBudgetForTests,
  STORED_DETAILS_BUDGET,
} from "./pullPageStore";
import type { PullDetail, PullFiles, PullSummary } from "./types";

const calls = (cmd: string) => invokeMock.mock.calls.filter(([c]) => c === cmd);
const detailCalls = () => calls("github_pull_detail").length;
const filesCalls = () => calls("github_pull_files").length;
const NO_FILES: PullFiles = { files: [], truncated: false };

/** A pull request updated `minute` minutes into the day, so later ones sort first. */
function pullAt(number: number, minute: number): PullSummary {
  const at = new Date(Date.UTC(2026, 11, 1, 0, minute)).toISOString();
  return { ...summary(number, `Change ${number}`), updatedAt: at };
}

/** Answer every detail and files request at once. */
function answerAll() {
  mockInvoke({
    github_pull_detail: (args: InvokeArgs) => detail(args?.number as number, `Change ${String(args?.number)}`),
    github_pull_files: NO_FILES,
  });
}

/** Let every pending promise chain settle. */
async function settle() {
  for (let i = 0; i < 20; i++) await Promise.resolve();
}

/** Wait until the preload has nothing more to load. */
async function untilIdle() {
  await vi.waitFor(async () => {
    const before = invokeMock.mock.calls.length;
    await settle();
    expect(invokeMock.mock.calls.length).toBe(before);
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

describe("preloading", () => {
  it("loads the pages of the most recently updated pull requests only", async () => {
    answerAll();
    const pulls = Array.from({ length: PRELOAD_LIMIT + 5 }, (_, i) => pullAt(i + 1, i));
    preloadPulls(inbox(...pulls));
    await untilIdle();
    expect(detailCalls()).toBe(PRELOAD_LIMIT);
    expect(filesCalls()).toBe(PRELOAD_LIMIT);
    const loaded = new Set(calls("github_pull_detail").map(([, args]) => (args as { number: number }).number));
    // The five oldest are left out.
    for (let n = 1; n <= 5; n++) expect(loaded.has(n)).toBe(false);
    expect(pullPage("ana", "acme/web", PRELOAD_LIMIT + 5)?.detail?.title).toBe(`Change ${PRELOAD_LIMIT + 5}`);
  });

  it(`loads at most ${PRELOAD_CONCURRENCY} pull requests at once`, async () => {
    const answers: { resolve: (d: PullDetail) => void; number: number }[] = [];
    mockInvoke({
      github_pull_detail: (args: InvokeArgs) => {
        const answer = deferred<PullDetail>();
        answers.push({ resolve: answer.resolve, number: args?.number as number });
        return answer.promise;
      },
      github_pull_files: NO_FILES,
    });
    preloadPulls(inbox(pullAt(1, 1), pullAt(2, 2), pullAt(3, 3), pullAt(4, 4)));
    await settle();
    expect(detailCalls()).toBe(PRELOAD_CONCURRENCY);
    answers[0]!.resolve(detail(answers[0]!.number, "Done"));
    await settle();
    expect(detailCalls()).toBe(PRELOAD_CONCURRENCY + 1);
  });

  it("skips pages that are current, and loads a page again when its list entry changes", async () => {
    answerAll();
    const pull = pullAt(1, 1);
    preloadPulls(inbox(pull));
    await untilIdle();
    preloadPulls(inbox(pull));
    await untilIdle();
    expect(detailCalls()).toBe(1);

    preloadPulls(inbox({ ...pull, checks: "SUCCESS" }));
    await untilIdle();
    expect(detailCalls()).toBe(2);
    expect(filesCalls()).toBe(2);
  });

  it("drops the pages of pull requests that left the list", async () => {
    answerAll();
    preloadPulls(inbox(pullAt(1, 1), pullAt(2, 2)));
    await untilIdle();
    preloadPulls(inbox(pullAt(2, 2)));
    expect(pullPage("ana", "acme/web", 1)).toBeNull();
    expect(pullPage("ana", "acme/web", 2)?.detail).not.toBeNull();
    expect(parseStoredPulls(localStorage.getItem(PULL_STORAGE_KEY))?.details).not.toHaveProperty(pullKey("acme/web", 1));
  });

  it("stops after several failures in a row, and records them on the pages", async () => {
    mockInvoke({ github_pull_detail: () => Promise.reject("GitHub limited the rate"), github_pull_files: NO_FILES });
    const pulls = Array.from({ length: 10 }, (_, i) => pullAt(i + 1, i));
    preloadPulls(inbox(...pulls));
    await untilIdle();
    // The limit, plus at most the one the other worker had started.
    expect(detailCalls()).toBeGreaterThanOrEqual(PRELOAD_FAILURE_LIMIT);
    expect(detailCalls()).toBeLessThanOrEqual(PRELOAD_FAILURE_LIMIT + PRELOAD_CONCURRENCY - 1);
    expect(pullPage("ana", "acme/web", 10)?.detailError).toBe("GitHub limited the rate");
  });

  it("skips a pull request that fails, and tries it again only when its list entry changes", async () => {
    mockInvoke({
      github_pull_detail: (args: InvokeArgs) =>
        args?.number === 9 ? Promise.reject("SSO required") : detail(args?.number as number, "Change"),
      github_pull_files: NO_FILES,
    });
    const pulls = Array.from({ length: 9 }, (_, i) => pullAt(i + 1, i));
    preloadPulls(inbox(...pulls));
    await untilIdle();
    expect(detailCalls()).toBe(9);
    for (let n = 1; n <= 8; n++) expect(pullPage("ana", "acme/web", n)?.detail).not.toBeNull();

    preloadPulls(inbox(...pulls));
    await untilIdle();
    expect(detailCalls()).toBe(9);

    preloadPulls(inbox(...pulls.slice(0, 8), { ...pulls[8]!, checks: "SUCCESS" }));
    await untilIdle();
    expect(detailCalls()).toBe(10);
  });

  it("does not preload diffs again that were dropped for the memory budget", async () => {
    setFilesBudgetForTests(10);
    mockInvoke({
      github_pull_detail: (args: InvokeArgs) => detail(args?.number as number, "Change"),
      github_pull_files: (args: InvokeArgs) => ({
        files: [{ filename: `f${String(args?.number)}`, previousFilename: null, status: "modified", additions: 1, deletions: 0, patch: "x".repeat(6) }],
        truncated: false,
      }),
    });
    const pulls = [pullAt(1, 1), pullAt(2, 2)];
    preloadPulls(inbox(...pulls));
    await untilIdle();
    expect(filesCalls()).toBe(2);
    preloadPulls(inbox(...pulls));
    await untilIdle();
    expect(filesCalls()).toBe(2);
  });

  it("files nothing under the new account from a preload that ran when the account changed", async () => {
    const answer = deferred<PullDetail>();
    mockInvoke({ github_pull_detail: () => answer.promise, github_pull_files: NO_FILES });
    preloadPulls(inbox(pullAt(1, 1)));
    await settle();
    mockInvoke({ github_pull_detail: detail(2, "Bea change"), github_pull_files: NO_FILES });
    preloadPulls({ ...inbox(pullAt(2, 2)), login: "bea" });
    answer.resolve(detail(1, "Ana change"));
    await untilIdle();
    expect(pullPage("bea", "acme/web", 1)).toBeNull();
    expect(pullPage("bea", "acme/web", 2)?.detail?.title).toBe("Bea change");
  });

  it("preloads again after a clear that stopped a running preload", async () => {
    const answer = deferred<PullDetail>();
    mockInvoke({ github_pull_detail: () => answer.promise, github_pull_files: NO_FILES });
    preloadPulls(inbox(pullAt(1, 1), pullAt(2, 2)));
    await settle();
    clearPulls();
    answerAll();
    preloadPulls(inbox(pullAt(3, 3)));
    await untilIdle();
    expect(pullPage("ana", "acme/web", 3)?.detail?.title).toBe("Change 3");
    answer.resolve(detail(1, "Old"));
    await untilIdle();
    expect(pullPage("ana", "acme/web", 1)).toBeNull();
  });
});

describe("storage", () => {
  it("keeps details across a restart, but not files", async () => {
    answerAll();
    preloadPulls(inbox(pullAt(1, 1)));
    await untilIdle();
    resetPullPageStoreForTests();
    const page = pullPage("ana", "acme/web", 1);
    expect(page?.detail?.title).toBe("Change 1");
    expect(page?.files).toBeNull();
    expect(localStorage.getItem(PULL_STORAGE_KEY)).not.toContain('"files"');
  });

  it("stores only the most recently loaded details that fit the budget", async () => {
    const half = "x".repeat(Math.ceil(STORED_DETAILS_BUDGET / 2));
    mockInvoke({
      github_pull_detail: (args: InvokeArgs) => ({ ...detail(args?.number as number, "Long"), body: half }),
      github_pull_files: NO_FILES,
    });
    // Both can load within one real millisecond, which leaves no "most recent".
    let now = Date.now();
    const clock = vi.spyOn(Date, "now").mockImplementation(() => (now += 1));
    await openPull("ana", "acme/web", 1, null);
    await openPull("ana", "acme/web", 2, null);
    clock.mockRestore();
    const stored = parseStoredPulls(localStorage.getItem(PULL_STORAGE_KEY));
    expect(Object.keys(stored?.details ?? {})).toEqual([pullKey("acme/web", 2)]);
  });

  it("never shows another account's pages", async () => {
    answerAll();
    preloadPulls(inbox(pullAt(1, 1)));
    await untilIdle();
    expect(pullPage("bea", "acme/web", 1)).toBeNull();
    preloadPulls({ ...inbox(pullAt(1, 1)), login: "bea" });
    expect(pullPage("ana", "acme/web", 1)).toBeNull();
  });

  it.each([
    ["not JSON", "{"],
    ["an older version", JSON.stringify({ version: 0, login: "ana", details: {} })],
    ["no login", JSON.stringify({ version: PULL_STORAGE_VERSION, details: {} })],
  ])("ignores stored details with %s", (_, raw) => {
    expect(parseStoredPulls(raw)).toBeNull();
  });

  it("drops a stored detail that does not fit and keeps the rest", () => {
    const good = { detail: detail(1, "Good"), fingerprint: null, loadedAt: 1 };
    const badOutcome = {
      detail: { ...detail(2, "Bad"), checks: [{ name: "ci", outcome: "exploded", description: null, url: null }] },
      fingerprint: null,
      loadedAt: 1,
    };
    const misfiled = { detail: detail(3, "Misfiled"), fingerprint: null, loadedAt: 1 };
    const parsed = parseStoredPulls(
      JSON.stringify({
        version: PULL_STORAGE_VERSION,
        login: "ana",
        details: { "acme/web#1": good, "acme/web#2": badOutcome, "acme/web#9": misfiled },
      }),
    );
    expect(Object.keys(parsed?.details ?? {})).toEqual(["acme/web#1"]);
  });

  it("forgets every page on clear, also through the list's clear, and drops loads still running", async () => {
    answerAll();
    preloadPulls(inbox(pullAt(1, 1)));
    await untilIdle();
    clearInbox();
    expect(pullPage("ana", "acme/web", 1)).toBeNull();
    expect(localStorage.getItem(PULL_STORAGE_KEY)).toBeNull();

    const answer = deferred<PullDetail>();
    mockInvoke({ github_pull_detail: () => answer.promise, github_pull_files: NO_FILES });
    const running = openPull("ana", "acme/web", 2, null);
    clearPulls();
    answer.resolve(detail(2, "Old account change"));
    await running;
    expect(pullPage("ana", "acme/web", 2)).toBeNull();
  });
});

describe("opening a page", () => {
  it("does not load a current page again within a minute, unless forced", async () => {
    answerAll();
    const pull = pullAt(1, 1);
    preloadPulls(inbox(pull));
    await untilIdle();
    await openPull("ana", "acme/web", 1, pullFingerprint(pull));
    expect(detailCalls()).toBe(1);
    await openPull("ana", "acme/web", 1, pullFingerprint(pull), true);
    expect(detailCalls()).toBe(2);
    expect(filesCalls()).toBe(2);
  });

  it("loads a page again when it is older than its list entry", async () => {
    answerAll();
    const pull = pullAt(1, 1);
    preloadPulls(inbox(pull));
    await untilIdle();
    await openPull("ana", "acme/web", 1, pullFingerprint({ ...pull, reviewDecision: "APPROVED" }));
    expect(detailCalls()).toBe(2);
  });

  it("keeps the newest answer when a forced load overtakes a running one", async () => {
    const answers = [deferred<PullDetail>(), deferred<PullDetail>()];
    let call = 0;
    mockInvoke({ github_pull_detail: () => answers[call++]!.promise, github_pull_files: NO_FILES });
    const first = openPull("ana", "acme/web", 1, null);
    const second = openPull("ana", "acme/web", 1, null, true);
    answers[1]!.resolve({ ...detail(1, "After merge"), state: "MERGED" });
    await second;
    answers[0]!.resolve(detail(1, "Before merge"));
    await first;
    expect(pullPage("ana", "acme/web", 1)?.detail?.title).toBe("After merge");
  });

  it("drops the least recently used diffs past the memory budget", async () => {
    setFilesBudgetForTests(10);
    const big = (name: string): PullFiles => ({
      files: [{ filename: name, previousFilename: null, status: "modified", additions: 1, deletions: 0, patch: "x".repeat(6) }],
      truncated: false,
    });
    mockInvoke({
      github_pull_detail: (args: InvokeArgs) => detail(args?.number as number, "Change"),
      github_pull_files: (args: InvokeArgs) => big(`file-${String(args?.number)}`),
    });
    await openPull("ana", "acme/web", 1, null);
    await openPull("ana", "acme/web", 2, null);
    expect(pullPage("ana", "acme/web", 1)?.files).toBeNull();
    expect(pullPage("ana", "acme/web", 1)?.detail).not.toBeNull();
    expect(pullPage("ana", "acme/web", 2)?.files?.files[0]?.filename).toBe("file-2");
  });
});
