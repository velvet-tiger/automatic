import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { TranscriptEntries } from "./SessionPanel";
import { applyEvent, EMPTY_SESSION, type SubagentEntry, type TranscriptEntry } from "../../../lib/agentSessions";

const report: SubagentEntry = {
  kind: "subagent",
  entries: [],
  subagentId: "a",
  toolCallId: null,
  title: "Read the docs",
  agentType: null,
  activity: null,
  report: "Look at `docs/guide.md`.",
  usage: null,
  model: null,
  status: "completed",
  startedAtMs: 0,
  runStartedAtMs: 0,
  finishedRunsMs: 1000,
  endedAtMs: 1000,
};

describe("TranscriptEntries file chips", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ check_installed_editors: [], agent_session_reveal_file: "/work/x" });
  });

  it("reveal files from replies and subagent reports in the panel's session", async () => {
    const entries: TranscriptEntry[] = [{ kind: "assistant", text: "Changed `src/App.tsx:42`." }, report];
    render(<TranscriptEntries sessionId="s-42" entries={entries} verbosity="all" />);

    fireEvent.click(screen.getByRole("button", { name: /App\.tsx/ }));
    fireEvent.click(screen.getByRole("button", { name: /guide\.md/ }));

    await waitFor(() =>
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_reveal_file").map(([, args]) => args))
        .toEqual([
          { sessionId: "s-42", path: "src/App.tsx" },
          { sessionId: "s-42", path: "docs/guide.md" },
        ]),
    );
  });
});

describe("TranscriptEntries subagent rows", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ check_installed_editors: [] });
  });

  const working: SubagentEntry = {
    ...report,
    subagentId: "a1",
    title: "Count files",
    agentType: "Explore",
    report: "",
    status: "running",
    endedAtMs: null,
    entries: [
      { kind: "brief", text: "Count the files in src" },
      { kind: "tool", toolCallId: "s1", name: "Glob", title: "src/*", status: "completed", output: "" },
      { kind: "assistant", text: "Found two." },
    ],
  };
  const permission = {
    requestId: "p1",
    title: "Allow Bash?",
    detail: "ls src",
    reason: null,
    options: [
      { id: "allow", label: "Allow", allows: true },
      { id: "deny", label: "Deny", allows: false },
    ],
    complete: true,
    subagentId: "a1",
  };

  it("open to the subagent's own transcript and answer its requests there", () => {
    const onAnswer = vi.fn();
    render(
      <TranscriptEntries
        sessionId="s-1"
        entries={[working]}
        verbosity="all"
        requests={{ permissions: [permission], questions: [], onAnswer, onAnswerQuestion: vi.fn() }}
      />,
    );
    expect(screen.getByText("Needs you")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Count files"));
    fireEvent.click(screen.getByRole("button", { name: "Allow" }));
    expect(onAnswer).toHaveBeenCalledWith("p1", "allow");

    expect(screen.queryByText("Found two.")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show transcript" }));
    const transcript = screen.getByLabelText("Transcript of Count files");
    expect(within(transcript).getByText("Message to the subagent")).toBeInTheDocument();
    expect(within(transcript).getByText("Count the files in src")).toBeInTheDocument();
    expect(within(transcript).getByText("Glob")).toBeInTheDocument();
    expect(within(transcript).getByText("Found two.")).toBeInTheDocument();
  });

  it("hide the subagent's tool calls at the lower verbosity, as in the main transcript", () => {
    render(<TranscriptEntries sessionId="s-1" entries={[working]} verbosity="hideTools" />);
    fireEvent.click(screen.getByText("Count files"));
    fireEvent.click(screen.getByRole("button", { name: "Show transcript" }));
    const transcript = screen.getByLabelText("Transcript of Count files");
    expect(within(transcript).queryByText("Glob")).not.toBeInTheDocument();
    expect(within(transcript).getByText("Found two.")).toBeInTheDocument();
  });
});

describe("Allow all approvals", () => {
  it.each(["all", "hideTools"] as const)("groups approvals across tool rows in %s", (verbosity) => {
    const start = applyEvent(EMPTY_SESSION, { type: "modeChanged", mode: "allowAll", nextTurn: false });
    const first = applyEvent(start, { type: "permissionAutoAllowed", title: "automatic", detail: "list contexts" });
    const tool: TranscriptEntry = { kind: "tool", toolCallId: "t", name: "Shell", title: "Count", status: "completed", output: "" };
    const next = applyEvent({ ...first, entries: [...first.entries, tool] }, {
      type: "permissionAutoAllowed", title: "wc", detail: "wc -l src/App.tsx",
    });
    const end = applyEvent(next, { type: "modeChanged", mode: "readOnly", nextTurn: false });
    render(<TranscriptEntries sessionId="s-1" entries={end.entries} verbosity={verbosity} />);

    expect(screen.getByText("Permission mode: Allow all.")).toBeVisible();
    expect(screen.getByText("Permission mode: Read only.")).toBeVisible();
    const summary = screen.getByText("2 actions allowed without asking");
    expect(screen.getByText("list contexts")).not.toBeVisible();
    fireEvent.click(summary);
    expect(screen.getByText("list contexts")).toBeVisible();
    expect(screen.getByText("wc -l src/App.tsx")).toBeVisible();
  });
});
