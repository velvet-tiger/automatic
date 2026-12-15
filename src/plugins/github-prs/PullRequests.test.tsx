import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AgentSessionsProvider } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import PullRequests from "./PullRequests";
import { startsOpen } from "./PullDetailPane";
import { deferred, detail, inbox, SIGNED_IN, summary, TAG } from "./fixtures";
import type { PullScope } from "./logic";
import type { Inbox, MergeOutcome } from "./types";

function renderPage(scope?: PullScope) {
  return render(
    <AgentSessionsProvider active={false}>
      <PullRequests onOpenSession={vi.fn()} scope={scope} />
    </AgentSessionsProvider>,
  );
}

const inboxCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "github_inbox").length;

beforeEach(() => resetInvokeMock());
afterEach(() => vi.useRealTimers());

describe("inbox refresh", () => {
  it("shows only the newest refresh when an older one answers last", async () => {
    const answers = [deferred<Inbox>(), deferred<Inbox>()];
    let call = 0;
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
    mockInvoke({ github_status: SIGNED_IN, github_inbox: () => answers[call++]!.promise });
    renderPage();
    await waitFor(() => expect(inboxCalls()).toBe(1));
    // The timed refresh starts while the first is still waiting.
    await act(async () => vi.advanceTimersByTime(5 * 60 * 1000));
    await waitFor(() => expect(inboxCalls()).toBe(2));

    await act(async () => answers[1]!.resolve(inbox(summary(2, "Newer list"))));
    await act(async () => answers[0]!.resolve(inbox(summary(1, "Older list"))));

    expect(screen.getByText("Newer list")).toBeInTheDocument();
    expect(screen.queryByText("Older list")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Refresh" })).not.toBeDisabled();
  });

  it("refreshes every five minutes, and on return only when that old", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
    mockInvoke({ github_status: SIGNED_IN, github_inbox: inbox() });
    renderPage();
    await waitFor(() => expect(inboxCalls()).toBe(1));

    // Coming back soon after a refresh does not refresh again.
    act(() => document.dispatchEvent(new Event("visibilitychange")));
    expect(inboxCalls()).toBe(1);

    await act(async () => vi.advanceTimersByTime(5 * 60 * 1000));
    await waitFor(() => expect(inboxCalls()).toBe(2));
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

describe("scoped lists", () => {
  const api = { key: "k-api", name: "API", repository: null, readOnly: false };
  const docs = { key: "k-docs", name: "Docs", repository: null, readOnly: false };
  const scopedInbox = (): Inbox => ({
    pulls: [summary(1, "Web change"), { ...summary(2, "API change"), projects: [api] }, { ...summary(3, "Docs change"), projects: [docs] }],
    truncated: false,
    projects: [TAG, api, docs],
  });

  it("shows only one project's pull requests, with no project picker", async () => {
    mockInvoke({ github_status: SIGNED_IN, github_inbox: scopedInbox() });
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
