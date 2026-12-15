import { describe, it, expect, beforeEach } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TranscriptEntries } from "./SessionPanel";
import type { SubagentEntry, TranscriptEntry } from "../../../lib/agentSessions";

const report: SubagentEntry = {
  kind: "subagent",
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
