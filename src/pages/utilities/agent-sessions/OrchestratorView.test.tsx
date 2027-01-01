/**
 * The orchestrator view: Conversation, Work, Notes and Activity tabs under
 * its header. Conversation holds the run's chat and what waits on the user
 * (WaitingOnYou). The other tabs show the ledger, with its loading and
 * error states.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import OrchestratorView, { COPIED_MS, IdleRun, OrchestratorTabs, WORK_POLL_MS } from "./OrchestratorView";
import { ORCHESTRATOR_CHANGED_EVENT, type Ledger, type OrchestratorSummary, type UntrustedProject, type WorkRow } from "../../../lib/orchestrators";

const openSession = vi.fn();
let orchestrators: OrchestratorSummary[] = [];

vi.mock("./AgentSessionsProvider", () => ({
  useAgentSessions: () => ({
    orchestrators,
    orchestratorsLoaded: true,
    refreshOrchestrators: vi.fn().mockResolvedValue(undefined),
    showNew: vi.fn(),
    projectName: (key: string) => (key === "key-app" ? "App" : key),
    open: openSession,
  }),
}));

const ledger: Ledger = {
  work: [
    {
      sessionId: "s1",
      project: "key-app",
      externalRef: "VEL-1",
      title: "Fix the build",
      stage: "question",
      startedAt: "2026-12-12T10:00:00Z",
      updatedAt: "2026-12-12T10:00:00Z",
    },
    {
      sessionId: "s2",
      project: "key-app",
      externalRef: null,
      title: "Old work",
      stage: "ended",
      startedAt: "2026-12-12T09:00:00Z",
      updatedAt: "2026-12-12T09:00:00Z",
    },
  ],
  approvals: [
    { key: "deploy", summary: "A deploy needs you", detail: null, sessionId: null, since: "2026-12-12T10:00:00Z", updatedAt: "2026-12-12T10:00:00Z" },
  ],
  decisions: [
    { at: "2026-12-12T09:59:00Z", tool: "run", target: "run-1", reason: "you sent a message", outcome: "started a run" },
    { at: "2026-12-12T10:00:00Z", tool: "orch_note", target: "db", reason: "first", outcome: "noted" },
    { at: "2026-12-12T11:00:00Z", tool: "orch_answer", target: "s1 r1", reason: "the repo uses Postgres", outcome: "answered" },
  ],
  notes: { db: { text: "Postgres everywhere", at: "2026-12-12T10:00:00Z", by: "orchestrator" } },
};

const work: WorkRow[] = [
  { sessionId: "s1", project: "key-app", externalRef: "VEL-1", title: "Fix the build", status: "question", since: "2026-12-12T10:00:00Z", reviews: null },
  { sessionId: "s2", project: "key-app", externalRef: null, title: "Old work", status: "ended", since: "2026-12-12T09:00:00Z", reviews: null },
];

function summary(id: string, name: string): OrchestratorSummary {
  return {
    id,
    name,
    scope: { kind: "project", key: "key-app" },
    playbook: "p",
    preset: "triage",
    agent: "claude",
    model: null,
    effort: null,
    policy: {
      limits: { maxLiveWorkers: 4, maxMessagesPerHour: 20, stallMinutes: 30 },
      startSession: { allow: false, projects: [] },
      answerQuestion: { allow: true },
      sendMessage: { allow: false },
      actOnUserSessions: { allow: true },
      workerPermissionMode: "ask",
      merge: { allow: false, targets: ["main"] },
      handOffTo: [],
      messageOrchestrators: [],
      runChecksWithoutApproval: { allow: false },
      workersInMainCheckout: { allow: false },
    },
    mcpServers: [],
    scheduleMinutes: null,
    checkCommands: {},
    paused: false,
    createdAt: "t",
    projects: ["key-app"],
    scopeName: "App",
    workers: { working: 0, waiting: 0, question: 0, held: 0 },
    needsYou: 0,
    approvals: [],
    run: null,
  };
}

/** Wait until the ledger is on screen: only a loaded ledger gives the Notes tab a count. */
async function ledgerLoaded() {
  await waitFor(() => expect(screen.getByRole("tab", { name: /Notes/ }).textContent).toBe("Notes1"));
}

beforeEach(() => {
  resetInvokeMock();
  openSession.mockReset();
  orchestrators = [
    { ...summary("o1", "Dispatcher"), needsYou: ledger.approvals.length, approvals: ledger.approvals },
    summary("o2", "Merge queue"),
  ];
});

describe("Copy ID", () => {
  const ID = "3f0c1e3a-2b4d-4c8e-9a7b-1d2e3f405162";
  const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");

  function clipboard(writeText: (text: string) => Promise<void>) {
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  }

  beforeEach(() => {
    orchestrators = [summary(ID, "Test Manager")];
    mockInvoke({ orchestrator_ledger: ledger });
  });

  afterEach(() => {
    if (original) Object.defineProperty(navigator, "clipboard", original);
    else Reflect.deleteProperty(navigator, "clipboard");
  });

  it("copies the id, says so for a moment, and never shows the id", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const writeText = vi.fn().mockResolvedValue(undefined);
      clipboard(writeText);
      render(<OrchestratorView id={ID} runPanel={() => null} />);
      await ledgerLoaded();
      fireEvent.click(screen.getByRole("button", { name: "Copy ID" }));
      await screen.findByRole("button", { name: "Copied" });
      expect(writeText).toHaveBeenCalledWith(ID);
      expect(document.body.innerHTML).not.toContain(ID);
      await act(async () => {
        await vi.advanceTimersByTimeAsync(COPIED_MS);
      });
      expect(screen.getByRole("button", { name: "Copy ID" })).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });

  it("reports a copy that failed", async () => {
    clipboard(() => Promise.reject(new Error("denied")));
    render(<OrchestratorView id={ID} runPanel={() => null} />);
    await ledgerLoaded();
    fireEvent.click(screen.getByRole("button", { name: "Copy ID" }));
    await screen.findByText(/Could not copy the ID: Error: denied/);
    expect(screen.queryByRole("button", { name: "Copied" })).toBeNull();
  });
});

describe("OrchestratorView", () => {
  it("opens on Conversation, with what waits on the user above the message box", async () => {
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.getByRole("tab", { name: /Conversation/ }).getAttribute("aria-selected")).toBe("true");
    await screen.findByText("A deploy needs you");
    expect(screen.getByLabelText("Message to the orchestrator")).toBeTruthy();
    expect(screen.queryByText("Fix the build")).toBeNull();
  });

  it("shows what waits on the user while the ledger is still loading", () => {
    mockInvoke({ orchestrator_ledger: () => new Promise(() => {}) });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.getByRole("tab", { name: /Conversation/ }).textContent).toBe("Conversation1");
    expect(screen.getByText("A deploy needs you")).toBeTruthy();
  });

  it("shows a failed ledger read on Conversation, and still shows what waits on the user", async () => {
    mockInvoke({ orchestrator_ledger: () => Promise.reject(new Error("denied")) });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await screen.findByText(/Could not read the ledger: Error: denied/);
    expect(screen.getByText("A deploy needs you")).toBeTruthy();
  });

  it("keeps the ledger when only the Work list read fails, and says so in the Work tab", async () => {
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_work: () => Promise.reject(new Error("denied")) });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await ledgerLoaded();
    expect(screen.getByRole("tab", { name: /Work/ }).textContent).toBe("Work");
    expect(screen.queryByText(/Could not read the ledger/)).toBeNull();
    fireEvent.click(screen.getByRole("tab", { name: /Work/ }));
    expect(screen.getByText(/Could not read the work list: Error: denied/)).toBeTruthy();
  });

  it("shows open work first and ended work after it, and opens a session from its row", async () => {
    mockInvoke({ orchestrator_ledger: { ...ledger, work: [] }, orchestrator_work: work });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await ledgerLoaded();
    fireEvent.click(screen.getByRole("tab", { name: /Work/ }));
    const panel = screen.getByRole("tabpanel", { name: /Work/ });
    const rows = within(panel).getAllByRole("row").slice(1);
    expect(rows[0].textContent).toContain("Fix the build");
    expect(rows[0].textContent).toContain("Asking");
    expect(rows[1].textContent).toContain("Old work");
    expect(rows[1].textContent).toContain("Ended");
    fireEvent.click(within(panel).getByText("Fix the build"));
    expect(openSession).toHaveBeenCalledWith("s1");
  });

  it("reads the Work list again while the Work tab is open, with no ledger change", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let rows: WorkRow[] = work;
      mockInvoke({ orchestrator_ledger: { ...ledger, work: [] }, orchestrator_work: () => Promise.resolve(rows) });
      render(<OrchestratorView id="o1" runPanel={() => null} />);
      await ledgerLoaded();
      fireEvent.click(screen.getByRole("tab", { name: /Work/ }));
      const panel = screen.getByRole("tabpanel", { name: /Work/ });
      expect(within(panel).getAllByRole("row")[1].textContent).toContain("Asking");
      rows = [{ ...work[0], status: "working" }, work[1]];
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS);
      });
      await waitFor(() => expect(within(panel).getAllByRole("row")[1].textContent).toContain("Working"));
    } finally {
      vi.useRealTimers();
    }
  });

  it("stops reading the Work list when the tab closes or the view goes, and drops a late reply", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let reads = 0;
      let answer: ((rows: WorkRow[]) => void) | null = null;
      mockInvoke({
        orchestrator_ledger: { ...ledger, work: [] },
        orchestrator_work: () => {
          reads += 1;
          // The first read, with the ledger, answers at once; later ones wait.
          if (reads === 1) return Promise.resolve(work);
          return new Promise<WorkRow[]>((resolve) => {
            answer = resolve;
          });
        },
      });
      const view = render(<OrchestratorView id="o1" runPanel={() => null} />);
      await ledgerLoaded();
      fireEvent.click(screen.getByRole("tab", { name: /Work/ }));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS);
      });
      expect(reads).toBe(2);
      // No second read starts while the first is in flight.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS * 3);
      });
      expect(reads).toBe(2);

      // The tab closes before the reply: the reply is dropped and no read follows.
      fireEvent.click(screen.getByRole("tab", { name: /Conversation/ }));
      await act(async () => {
        answer?.([{ ...work[0], title: "A stale row" }]);
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS * 2);
      });
      expect(reads).toBe(2);
      fireEvent.click(screen.getByRole("tab", { name: /Work/ }));
      expect(screen.queryByText("A stale row")).toBeNull();

      // Gone from the page: no more reads.
      view.unmount();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS * 2);
      });
      expect(reads).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a failed Work list read in the tab and clears it once a read succeeds", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let fail = false;
      mockInvoke({
        orchestrator_ledger: { ...ledger, work: [] },
        orchestrator_work: () => (fail ? Promise.reject(new Error("denied")) : Promise.resolve(work)),
      });
      render(<OrchestratorView id="o1" runPanel={() => null} />);
      await ledgerLoaded();
      fireEvent.click(screen.getByRole("tab", { name: /Work/ }));
      fail = true;
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS);
      });
      expect((await screen.findByRole("alert")).textContent).toBe("Could not read the work list: Error: denied");
      fail = false;
      await act(async () => {
        await vi.advanceTimersByTimeAsync(WORK_POLL_MS);
      });
      await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows loading and errors in the ledger tabs", async () => {
    let fail = false;
    mockInvoke({
      orchestrator_ledger: () => (fail ? Promise.reject(new Error("denied")) : new Promise(() => {})),
    });
    const { unmount } = render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("tab", { name: /Notes/ }));
    expect(screen.getByText("Loading the ledger…")).toBeTruthy();
    expect(screen.queryByText(/No notes yet/)).toBeNull();
    unmount();

    fail = true;
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("tab", { name: /Activity/ }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("denied"));
  });

  it("goes back to Conversation when another orchestrator opens", async () => {
    mockInvoke({ orchestrator_ledger: ledger });
    // AgentSessions renders the view keyed by its id.
    const { rerender } = render(<OrchestratorView key="o1" id="o1" runPanel={() => null} />);
    await ledgerLoaded();
    fireEvent.click(screen.getByRole("tab", { name: /Notes/ }));
    expect(screen.getByRole("tab", { name: /Notes/ }).getAttribute("aria-selected")).toBe("true");
    rerender(<OrchestratorView key="o2" id="o2" runPanel={() => null} />);
    expect(screen.getByRole("tab", { name: /Conversation/ }).getAttribute("aria-selected")).toBe("true");
    await waitFor(() =>
      expect(screen.getByRole("tab", { name: /Conversation/ }).getAttribute("aria-selected")).toBe("true"),
    );
    expect(screen.getByText("Merge queue")).toBeTruthy();
  });
});

describe("OrchestratorView schedule", () => {
  it("marks a scheduled orchestrator in its header, with its interval", async () => {
    orchestrators = [{ ...summary("o1", "Dispatcher"), scheduleMinutes: 30 }];
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.getByRole("img", { name: "Wakes every 30 min" })).toBeTruthy();
    await ledgerLoaded();
  });

  it("says a paused orchestrator wakes only once resumed", async () => {
    orchestrators = [{ ...summary("o1", "Dispatcher"), scheduleMinutes: 30, paused: true, pausedAt: null }];
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.getByRole("img", { name: "Wakes every 30 min when resumed" })).toBeTruthy();
    await ledgerLoaded();
  });

  it("marks no schedule on an orchestrator without one", async () => {
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.queryByRole("img", { name: /Wakes every/ })).toBeNull();
    await ledgerLoaded();
  });
});

describe("OrchestratorView pause and resume", () => {
  it("says in the header that the user paused it, and since when", async () => {
    orchestrators = [{ ...summary("o1", "Dispatcher"), paused: true, pausedAt: "2026-12-14T09:05:00Z" }];
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    const when = new Date("2026-12-14T09:05:00Z").toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
    expect(screen.getByText(`App · Paused by you since ${when}`)).toBeTruthy();
    await ledgerLoaded();
  });

  it("disables Pause while the pause is in flight, so Resume cannot be clicked before it ends", async () => {
    let finish: (value: unknown) => void = () => {};
    const pause = vi.fn(() => new Promise((resolve) => (finish = resolve)));
    const resume = vi.fn();
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_pause: pause, orchestrator_resume: resume });
    const { rerender } = render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    const pausing = screen.getByRole("button", { name: "Pausing…" }) as HTMLButtonElement;
    expect(pausing.disabled).toBe(true);
    // The record turns paused before the call ends; the button still waits.
    orchestrators = [{ ...summary("o1", "Dispatcher"), paused: true }, summary("o2", "Merge queue")];
    rerender(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Pausing…" }));
    expect(resume).not.toHaveBeenCalled();

    finish(summary("o1", "Dispatcher"));
    const again = await screen.findByRole("button", { name: "Resume" });
    expect((again as HTMLButtonElement).disabled).toBe(false);
    expect(pause).toHaveBeenCalledTimes(1);
  });

  it("shows Resuming… while a resume is in flight", async () => {
    let finish: (value: unknown) => void = () => {};
    orchestrators = [{ ...summary("o1", "Dispatcher"), paused: true }];
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_resume: () => new Promise((resolve) => (finish = resolve)) });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect((screen.getByRole("button", { name: "Resuming…" }) as HTMLButtonElement).disabled).toBe(true);
    finish(summary("o1", "Dispatcher"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Resuming…" })).toBeNull());
  });
});

describe("OrchestratorView run", () => {
  it("starts a run when Run is clicked, and disables Run until the call ends", async () => {
    let finish: (value: unknown) => void = () => {};
    const run = vi.fn(() => new Promise((resolve) => (finish = resolve)));
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_run_now: run });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("button", { name: "Run" }));
    expect(run).toHaveBeenCalledWith({ id: "o1" });
    const starting = screen.getByRole("button", { name: "Starting…" }) as HTMLButtonElement;
    expect(starting.disabled).toBe(true);
    fireEvent.click(starting);
    expect(run).toHaveBeenCalledTimes(1);
    finish(undefined);
    const again = await screen.findByRole("button", { name: "Run" });
    expect((again as HTMLButtonElement).disabled).toBe(false);
  });

  it("disables Run while a run is live", async () => {
    const live = { id: "run-1" } as OrchestratorSummary["run"];
    orchestrators = [{ ...summary("o1", "Dispatcher"), run: live }];
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect((screen.getByRole("button", { name: "Running" }) as HTMLButtonElement).disabled).toBe(true);
    await screen.findByText("Loading the conversation…");
  });

  it("hides Run while paused", async () => {
    orchestrators = [{ ...summary("o1", "Dispatcher"), paused: true }];
    mockInvoke({ orchestrator_ledger: ledger });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    expect(screen.queryByRole("button", { name: "Run" })).toBeNull();
    await ledgerLoaded();
  });

  it("shows a refused Run in the header", async () => {
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_run_now: () => Promise.reject("Resume the orchestrator before you run it") });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("button", { name: "Run" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Resume the orchestrator before you run it");
  });
});

describe("OrchestratorView conversation", () => {
  it("keeps the run's chat and its draft while another tab is open", async () => {
    mockInvoke({ orchestrator_ledger: ledger });
    orchestrators = [{ ...summary("o1", "Dispatcher"), run: { id: "run-session" } as OrchestratorSummary["run"] }];
    render(<OrchestratorView id="o1" runPanel={() => <textarea aria-label="Draft" defaultValue="" />} />);
    fireEvent.change(screen.getByLabelText("Draft"), { target: { value: "half a message" } });
    fireEvent.click(screen.getByRole("tab", { name: /Activity/ }));
    await screen.findByRole("region", { name: /^Run / });
    fireEvent.click(screen.getByRole("tab", { name: /Conversation/ }));
    expect((screen.getByLabelText("Draft") as HTMLTextAreaElement).value).toBe("half a message");
  });
});

describe("OrchestratorTabs", () => {
  it("counts what needs the user as the session list does, live work, notes and non-routine activity", () => {
    render(<OrchestratorTabs tab="conversation" onChange={vi.fn()} ledger={ledger} work={work} needsYou={2} />);
    const conversation = screen.getByRole("tab", { name: "Conversation 2" });
    expect(conversation.querySelector(".text-warning")).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Work 1" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Notes 1" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Activity 2" })).toBeTruthy();
  });

  it("shows no ledger counts while the ledger loads, and no warning with nothing waiting", () => {
    const { rerender } = render(<OrchestratorTabs tab="conversation" onChange={vi.fn()} ledger={null} work={[]} needsYou={1} />);
    expect(screen.getByRole("tab", { name: "Conversation 1" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Work" })).toBeTruthy();
    rerender(<OrchestratorTabs tab="conversation" onChange={vi.fn()} ledger={ledger} work={work} needsYou={0} />);
    expect(screen.getByRole("tab", { name: "Conversation 0" }).querySelector(".text-warning")).toBeNull();
  });

  it("changes tab on click, with the arrow keys, Home and End", () => {
    const onChange = vi.fn();
    render(<OrchestratorTabs tab="work" onChange={onChange} ledger={ledger} work={work} needsYou={0} />);
    expect(screen.getByRole("tablist")).toBeTruthy();
    expect(screen.getByRole("tab", { name: /Work/ }).getAttribute("aria-selected")).toBe("true");
    fireEvent.click(screen.getByRole("tab", { name: /Activity/ }));
    expect(onChange).toHaveBeenLastCalledWith("activity");
    fireEvent.keyDown(screen.getByRole("tab", { name: /Work/ }), { key: "ArrowRight" });
    expect(onChange).toHaveBeenLastCalledWith("notes");
    fireEvent.keyDown(screen.getByRole("tab", { name: /Work/ }), { key: "ArrowLeft" });
    expect(onChange).toHaveBeenLastCalledWith("conversation");
    fireEvent.keyDown(screen.getByRole("tab", { name: /Work/ }), { key: "End" });
    expect(onChange).toHaveBeenLastCalledWith("activity");
    fireEvent.keyDown(screen.getByRole("tab", { name: /Work/ }), { key: "Home" });
    expect(onChange).toHaveBeenLastCalledWith("conversation");
  });
});

describe("OrchestratorView trust review", () => {
  const project = (key: string, name: string, settings: UntrustedProject["trust"]["settings"] = []): UntrustedProject => ({
    key,
    name,
    ignored: false,
    trust: { folder: `/work/${key}`, trusted: false, settings, fingerprint: `fp-${key}`, git: { state: "noRepository" }, project: null, projectDiffers: [] },
  });
  const hook = { file: ".claude/settings.json", kind: "hook" as const, detail: "npm run lint", addedByAutomatic: false };

  it("lists the untrusted scope projects in one panel and trusts the chosen ones", async () => {
    let left = [project("kelpie", "Kelpie", [hook]), project("portly", "Portly"), project("spare", "Spare")];
    const trusted: unknown[] = [];
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: () => left,
      orchestrator_trust_projects: (args: Record<string, unknown> | undefined) => {
        trusted.push(args);
        left = left.filter((p) => p.key === "spare");
        return [];
      },
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await screen.findAllByText("Workers cannot start in 3 projects until you trust their folders.");
    // The notice and the Waiting on you row both open the panel.
    expect(screen.getAllByRole("button", { name: "Review and trust" })).toHaveLength(2);
    fireEvent.click(screen.getAllByRole("button", { name: "Review and trust" })[0]);

    const panel = await screen.findByRole("region", { name: "Trust project folders" });
    expect(within(panel).getByText("/work/kelpie")).toBeTruthy();
    expect(within(panel).getByText("npm run lint")).toBeTruthy();
    expect(within(panel).getByRole("button", { name: "Trust all" })).toBeTruthy();
    fireEvent.click(within(panel).getByRole("checkbox", { name: "Spare" }));
    fireEvent.click(within(panel).getByRole("button", { name: "Trust 2 projects" }));

    await waitFor(() => expect(trusted).toHaveLength(1));
    expect(trusted[0]).toEqual({
      id: "o1",
      projects: [
        { project: "kelpie", shown: { fingerprint: "fp-kelpie", git: { state: "noRepository" } } },
        { project: "portly", shown: { fingerprint: "fp-portly", git: { state: "noRepository" } } },
      ],
    });
    // Checked again after trusting: the skipped project still waits.
    await waitFor(() => expect(within(panel).queryByText("/work/kelpie")).toBeNull());
    expect(within(panel).getByText("/work/spare")).toBeTruthy();
  });

  it("keeps a project whose settings changed and says why", async () => {
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: [project("portly", "Portly")],
      orchestrator_trust_projects: [{ project: "portly", error: "The folder's agent settings changed while you were reviewing them." }],
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click((await screen.findAllByRole("button", { name: "Review and trust" }))[0]);
    const panel = await screen.findByRole("region", { name: "Trust project folders" });
    fireEvent.click(within(panel).getByRole("button", { name: "Trust all" }));
    expect(await within(panel).findByRole("alert")).toBeTruthy();
    expect(within(panel).getByRole("alert").textContent).toContain("changed while you were reviewing");
  });

  it("shows no notice when every project folder is trusted", async () => {
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_untrusted_projects: [] });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await ledgerLoaded();
    expect(screen.queryByRole("button", { name: "Review and trust" })).toBeNull();
  });

  it("leaves ignored folders out of the notice and the Waiting on you row", async () => {
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: [project("kelpie", "Kelpie"), { ...project("portly", "Portly"), ignored: true }],
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    // The notice bar and the Waiting on you row both say it.
    await screen.findAllByText("Workers cannot start in 1 project until you trust its folder.");
    expect(screen.getAllByRole("button", { name: "Review and trust" })).toHaveLength(2);
    expect(screen.getByRole("button", { name: "1 ignored folder" })).toBeTruthy();
  });

  it("shows a quiet count instead of the warning when every untrusted folder is ignored", async () => {
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: [
        { ...project("kelpie", "Kelpie"), ignored: true },
        { ...project("portly", "Portly"), ignored: true },
      ],
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await screen.findByRole("button", { name: "2 ignored folders" });
    expect(screen.queryByText(/Workers cannot start/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Review and trust" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "2 ignored folders" }));
    const panel = await screen.findByRole("region", { name: "Trust project folders" });
    expect(within(panel).getByText("Every untrusted folder here is ignored. Workers will not start in them.")).toBeTruthy();
  });

  it("ignores a folder from the panel and reads the list again", async () => {
    let left = [project("kelpie", "Kelpie"), project("portly", "Portly")];
    const ignoreCalls: unknown[] = [];
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: () => left,
      orchestrator_ignore_projects: (args: Record<string, unknown> | undefined) => {
        ignoreCalls.push(args);
        left = left.map((p) => (p.key === "kelpie" ? { ...p, ignored: true } : p));
        return undefined;
      },
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click((await screen.findAllByRole("button", { name: "Review and trust" }))[0]);
    const panel = await screen.findByRole("region", { name: "Trust project folders" });
    const row = within(panel).getByRole("checkbox", { name: "Kelpie" }).closest("li") as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Ignore" }));

    await waitFor(() => expect(ignoreCalls).toHaveLength(1));
    expect(ignoreCalls[0]).toEqual({ id: "o1", projects: ["kelpie"], ignored: true });
    await waitFor(() => expect(within(panel).queryByRole("checkbox", { name: "Kelpie" })).toBeNull());
    expect(within(panel).getByRole("checkbox", { name: "Portly" })).toBeTruthy();
    expect(within(panel).getByRole("button", { name: "Ignored (1)" })).toBeTruthy();
  });

  it("disables Trust while an ignore is still saving", async () => {
    let release!: () => void;
    const saving = new Promise<void>((resolve) => {
      release = resolve;
    });
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: [project("kelpie", "Kelpie"), project("portly", "Portly")],
      orchestrator_ignore_projects: () => saving,
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click((await screen.findAllByRole("button", { name: "Review and trust" }))[0]);
    const panel = await screen.findByRole("region", { name: "Trust project folders" });
    const row = within(panel).getByRole("checkbox", { name: "Kelpie" }).closest("li") as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Ignore" }));

    const trust = () => within(panel).getByRole("button", { name: /Trust/ }) as HTMLButtonElement;
    await waitFor(() => expect(trust().disabled).toBe(true));
    release();
    await waitFor(() => expect(trust().disabled).toBe(false));
  });

  it("closes the result of an approval from its Dismiss button", async () => {
    orchestrators = [
      { ...summary("o1", "Dispatcher"), needsYou: 1, approvals: [{ ...ledger.approvals[0], action: { kind: "runChecks", sessionId: "s1" } }] },
    ];
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_approve: "The checks started.",
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(await screen.findByRole("button", { name: /^Approve/ }));
    const notice = await screen.findByText("The checks started.");
    fireEvent.click(within(notice.parentElement!).getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText("The checks started.")).toBeNull();
  });

  it("shows an ignore that fails in the error bar", async () => {
    mockInvoke({
      orchestrator_ledger: ledger,
      orchestrator_untrusted_projects: [project("kelpie", "Kelpie")],
      orchestrator_ignore_projects: () => {
        throw new Error("This project is not in the orchestrator's scope.");
      },
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click((await screen.findAllByRole("button", { name: "Review and trust" }))[0]);
    const panel = await screen.findByRole("region", { name: "Trust project folders" });
    fireEvent.click(within(panel).getByRole("button", { name: "Ignore" }));
    expect(await screen.findByText(/Could not change the ignored project folders/)).toBeTruthy();
    expect(within(panel).getByRole("checkbox", { name: "Kelpie" })).toBeTruthy();
    fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText(/Could not change the ignored project folders/)).toBeNull();
  });
});

describe("OrchestratorView when many changes arrive at once", () => {
  it("keeps one ledger read and one trust read running, with one follow-up each", async () => {
    vi.mocked(listen).mockClear();
    let holding = false;
    const held: Array<() => void> = [];
    const reads = { ledger: 0, trust: 0 };
    /** Answers now, or once the test releases the reads it holds. */
    const reply = <T,>(value: T): Promise<T> =>
      holding ? new Promise<T>((resolve) => held.push(() => resolve(value))) : Promise.resolve(value);
    mockInvoke({
      orchestrator_ledger: () => {
        reads.ledger += 1;
        return reply(ledger);
      },
      orchestrator_work: work,
      orchestrator_untrusted_projects: () => {
        reads.trust += 1;
        return reply<UntrustedProject[]>([]);
      },
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await ledgerLoaded();
    await act(() => new Promise((done) => setTimeout(done, 0)));

    const subscriptions = vi.mocked(listen).mock.calls.filter(([name]) => name === ORCHESTRATOR_CHANGED_EVENT);
    const handler = subscriptions[subscriptions.length - 1][1] as (event: { event: string; id: number; payload: string }) => void;
    const before = { ...reads };
    holding = true;
    await act(async () => {
      for (let seq = 1; seq <= 100; seq += 1) handler({ event: ORCHESTRATOR_CHANGED_EVENT, id: seq, payload: "o1" });
    });
    expect(reads.ledger - before.ledger).toBe(1);
    expect(reads.trust - before.trust).toBe(1);

    holding = false;
    await act(async () => {
      for (const release of held.splice(0)) release();
    });
    await waitFor(() => expect(reads.ledger - before.ledger).toBe(2));
    await waitFor(() => expect(reads.trust - before.trust).toBe(2));
  });
});

describe("OrchestratorView when the ledger read fails while the work read runs", () => {
  it("shows the ledger error only once the work read ends, and starts no read meanwhile", async () => {
    vi.mocked(listen).mockClear();
    const held: { release?: () => void } = {};
    const reads = { ledger: 0, work: 0 };
    mockInvoke({
      orchestrator_ledger: () => {
        reads.ledger += 1;
        return Promise.reject(new Error("denied"));
      },
      orchestrator_work: () => {
        reads.work += 1;
        // Only the first work read waits. The rest answer at once.
        if (reads.work > 1) return Promise.resolve(work);
        return new Promise<WorkRow[]>((resolve) => {
          held.release = () => resolve(work);
        });
      },
      orchestrator_untrusted_projects: [],
    });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    fireEvent.click(screen.getByRole("tab", { name: /Activity/ }));
    await waitFor(() => expect(reads.ledger).toBe(1));
    await act(() => new Promise((done) => setTimeout(done, 0)));
    // The ledger has failed, but the work read still runs, so nothing shows yet.
    expect(screen.queryByText(/Could not read the ledger/)).toBeNull();

    const subscriptions = vi.mocked(listen).mock.calls.filter(([name]) => name === ORCHESTRATOR_CHANGED_EVENT);
    const handler = subscriptions[subscriptions.length - 1][1] as (event: { event: string; id: number; payload: string }) => void;
    await act(async () => {
      handler({ event: ORCHESTRATOR_CHANGED_EVENT, id: 1, payload: "o1" });
      handler({ event: ORCHESTRATOR_CHANGED_EVENT, id: 2, payload: "o1" });
    });
    await act(() => new Promise((done) => setTimeout(done, 0)));
    expect(reads.ledger).toBe(1);

    await act(async () => {
      held.release?.();
    });
    await waitFor(() => expect(screen.getByText(/Could not read the ledger: Error: denied/)).toBeTruthy());
    await waitFor(() => expect(reads.ledger).toBe(2));
  });
});

describe("IdleRun", () => {
  it("shows what waits on the user right above its message box", () => {
    render(<IdleRun paused={false} openSessions={0} aboveComposer={<p>Waiting strip</p>} onSend={vi.fn()} />);
    const strip = screen.getByText("Waiting strip");
    const box = screen.getByLabelText("Message to the orchestrator");
    expect(strip.compareDocumentPosition(box) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it.each([
    [0, "The orchestrator is watching and wakes"],
    [1, "The orchestrator is watching its 1 open session and wakes"],
    [3, "The orchestrator is watching its 3 open sessions and wakes"],
  ])("says how many sessions are open: %i", (openSessions, text) => {
    render(<IdleRun paused={false} openSessions={openSessions} onSend={vi.fn()} />);
    expect(screen.getByText(text, { exact: false })).toBeTruthy();
  });

  it("counts the orchestrator's open sessions from its Work list", async () => {
    mockInvoke({ orchestrator_ledger: ledger, orchestrator_work: work });
    render(<OrchestratorView id="o1" runPanel={() => null} />);
    await screen.findByText(/watching its 2 open sessions/);
  });
});
