/**
 * Agents write questions in markdown, often a whole plan. The card and the
 * answered question in the transcript show it formatted, not as raw markup.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, splitQuestion, type SessionSummary, type SessionView } from "../../../lib/agentSessions";

const session: SessionSummary = {
  id: "s1",
  agent: "claude",
  project: "demo",
  folder: "/tmp/demo",
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

type Asked = SessionView["questions"][number]["questions"][number];

function asking(question: Partial<Asked>): SessionView {
  const asked: Asked = { id: "0", header: "Plan", question: "Go ahead?", options: [], multiSelect: false, allowOther: true, secret: false, ...question };
  return { ...EMPTY_SESSION, questions: [{ requestId: "q1", questions: [asked], answerAsMessage: false }] };
}

function renderPanel(view: SessionView) {
  const noop = () => {};
  return render(
    <SessionPanel
      session={session}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={view}
      loading={false}
      error={null}
      onDismissError={() => {}}
      onSend={() => Promise.resolve(true)}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
      onAnswerSessionRequest={() => Promise.resolve()}
      onSetMode={noop}
      onSetChoice={noop}
      onSwitchAgent={noop}
      onResume={() => Promise.resolve()}
      onRestartTurn={() => undefined}
      onArchive={() => undefined}
      onRename={() => undefined}
    />,
  );
}

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [], check_installed_editors: [] });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

const PLAN = "Approve this plan?\n\n**Problem:** `dicom_scu` leaves files.\nIt never cleans up.\n\n- First step\n- Second step";

describe("SessionPanel question markdown", () => {
  it("formats the question on the card and names the answer box after it", () => {
    renderPanel(asking({ question: PLAN }));
    const card = screen.getByRole("group");
    expect(screen.getByText("Problem:").tagName).toBe("STRONG");
    expect(screen.getByText("dicom_scu").tagName).toBe("CODE");
    expect(screen.getAllByRole("listitem").map((li) => li.textContent)).toEqual(["First step", "Second step"]);
    expect(card.querySelector("br")).not.toBeNull();
    expect(card.textContent).not.toMatch(/\*\*|`/);
    expect(screen.getByRole("textbox", { name: /Approve this plan/ })).toHaveAccessibleName(/^Plan ?Approve this plan\?$/);
  });

  it("formats option text inline, with nothing clickable inside the option", () => {
    renderPanel(
      asking({
        options: [{ label: "1. Use `src/App.tsx`", description: "**Fast**, see [docs](https://example.com)\n- keeps <path>" }],
      }),
    );
    const option = screen.getByRole("radio", { name: /1\. Use src\/App\.tsx/ });
    expect(screen.getByText("src/App.tsx").tagName).toBe("CODE");
    expect(screen.getByText("Fast").tagName).toBe("STRONG");
    expect(option.querySelector("a, button, ul, ol, p, div")).toBeNull();
    // Markup an option cannot show stays as written, so no words are lost.
    expect(option).toHaveTextContent("[docs](https://example.com)");
    expect(option).toHaveTextContent("- keeps <path>");
  });

  it.each(["Edit src/__init__.py", "Delete C:\\.cache", "Match src/*/a and src/*/b", "Keep &copy;"])("shows option %j as written", (label) => {
    renderPanel(asking({ options: [{ label, description: null }] }));
    expect(screen.getByRole("radio").textContent).toBe(label);
  });

  it("describes the answer box with the question when it has no title", () => {
    renderPanel(asking({ question: "- one\n- two" }));
    expect(screen.getByRole("textbox", { name: "Plan" })).toHaveAccessibleDescription(/one.*two/);
  });

  it("formats the answered question in the transcript and leaves the answer as typed", () => {
    renderPanel({
      ...EMPTY_SESSION,
      entries: [{ kind: "answers", skipped: false, questions: [{ header: "Plan", question: PLAN, answers: ["yes, **now**"], secret: false }] }],
    });
    expect(screen.getByText("Problem:").tagName).toBe("STRONG");
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(screen.getByText("yes, **now**")).toBeInTheDocument();
  });
});

describe("splitQuestion", () => {
  it.each([
    ["Go ahead?", "Go ahead?", null],
    ["Approve?\n- one\n- two", "Approve?", "- one\n- two"],
    ["**Bold** ask.\n\nMore.", "**Bold** ask.", "More."],
    ["Ask?\r\n\r\n    code", "Ask?", "    code"],
    ["A wrapped\nsentence", "A wrapped\nsentence", null],
    ["Intro line\n- a\n- b", "Intro line", "- a\n- b"],
    ["Pick:\n```\nx\n\ny\n```\nok?", "Pick:", "```\nx\n\ny\n```\nok?"],
    ["See [docs][1]?\n\n[1]: https://x.y", null, "See [docs][1]?\n\n[1]: https://x.y"],
    ["Which **option?\nA or B** is it", null, "Which **option?\nA or B** is it"],
    ["- one\n- two", null, "- one\n- two"],
    ["x".repeat(241), null, "x".repeat(241)],
  ])("splits %j", (text, title, detail) => {
    expect(splitQuestion(text)).toEqual({ title, detail });
  });
});
