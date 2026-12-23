/**
 * The rail inside a session panel. Selecting text in an agent reply offers
 * "Save as memory", "Quote in message" and "Open in new session". Saving stores the memory with
 * the session as its source. The worktree branch shows in the title only
 * while the rail's Git chip does not show it.
 */
import { invokeMock, resetInvokeMock } from "../../../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../../lib/agentSessions";
import { clearGitActivityCache } from "../../../workspace/projects/editor/useProjectGitActivity";
import SessionPanel from "../SessionPanel";
import { mockRail, PROJECT_KEY, SESSION_ID } from "./railFixtures";

const REPLY = "Drift must read entry names for remote servers.";

const session: SessionSummary = {
  id: SESSION_ID,
  agent: "claude",
  project: PROJECT_KEY,
  folder: "/work/app",
  title: "Fix drift",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

const view: SessionView = {
  ...EMPTY_SESSION,
  entries: [
    { kind: "user", text: "Why does it drift?", attachments: [] },
    { kind: "assistant", text: REPLY },
  ],
};

function renderPanel(
  projectDirectory: string | null,
  over: Partial<SessionSummary> = {},
  onOpenInNewSession?: (text: string) => void,
) {
  const noop = () => {};
  render(
    <SessionPanel
      session={{ ...session, ...over }}
      agents={[]}
      projectName="App"
      projectDirectory={projectDirectory}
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
      onRestartTurn={noop}
      onArchive={noop}
      onRename={noop}
      onOpenInNewSession={onOpenInNewSession}
    />,
  );
}

/** Select the whole agent reply and release the mouse, as a user would. */
function selectReply() {
  const text = screen.getByText(REPLY);
  const range = document.createRange();
  range.selectNodeContents(text);
  const selection = window.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  fireEvent.mouseUp(text);
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  clearGitActivityCache();
});

describe("Save as memory", () => {
  it("saves selected reply text with a suggested, editable key", async () => {
    await mockRail({ agent_session_models: [], store_memory: "ok" });
    renderPanel("/work/app");
    await screen.findByRole("navigation", { name: "Project context" });

    selectReply();
    fireEvent.click(await screen.findByRole("menuitem", { name: "Save as memory" }));
    const key = screen.getByRole("textbox", { name: "Key" });
    expect(key).toHaveValue("learnings/drift-must-read-entry-names-remote");
    fireEvent.change(key, { target: { value: "gotchas/remote-drift" } });
    fireEvent.click(screen.getByRole("button", { name: "Save memory" }));

    await waitFor(() =>
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "store_memory")).toEqual([
        ["store_memory", { project: PROJECT_KEY, key: "gotchas/remote-drift", value: REPLY, source: `agent-session:${SESSION_ID}` }],
      ]),
    );
    expect(screen.queryByRole("dialog", { name: "Save as memory" })).toBeNull();
  });

  it("quotes selected text in the message box", async () => {
    await mockRail({ agent_session_models: [] });
    renderPanel("/work/app");
    selectReply();
    fireEvent.click(await screen.findByRole("menuitem", { name: "Quote in message" }));
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(`> ${REPLY}`);
  });

  it("offers only the quote, and no rail, when the project is not known", async () => {
    await mockRail({ agent_session_models: [] });
    renderPanel(null);
    expect(screen.queryByRole("navigation", { name: "Project context" })).toBeNull();
    selectReply();
    expect(await screen.findByRole("menuitem", { name: "Quote in message" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Save as memory" })).toBeNull();
  });

  it("opens selected text as a new session's message", async () => {
    await mockRail({ agent_session_models: [] });
    const openInNew = vi.fn();
    renderPanel("/work/app", {}, openInNew);
    selectReply();
    fireEvent.click(await screen.findByRole("menuitem", { name: "Open in new session" }));
    expect(openInNew).toHaveBeenCalledWith(REPLY);
    expect(screen.queryByRole("menu", { name: "Selected text" })).toBeNull();
  });

  it("hides Open in new session when the project cannot take one", async () => {
    await mockRail({ agent_session_models: [] });
    renderPanel("/work/app");
    selectReply();
    expect(await screen.findByRole("menuitem", { name: "Quote in message" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Open in new session" })).toBeNull();
  });
});

describe("Worktree label", () => {
  const worktree = { worktreeBranch: "feature/drift", folder: "/work/app/.automatic/worktrees/drift" };

  it("leaves the branch to the Git chip while the chip is in the rail", async () => {
    await mockRail({ agent_session_models: [], agent_session_worktree_git_activity: null });
    renderPanel("/work/app", worktree);
    await waitFor(() => expect(document.querySelector('nav [data-chip="git"]')).not.toBeNull());
    await waitFor(() => expect(screen.queryByTitle("Worktree: /work/app/.automatic/worktrees/drift")).toBeNull());
  });

  it("shows the branch in the title when the Git chip is turned off", async () => {
    localStorage.setItem("automatic.agentSessions.rail.hiddenChips", JSON.stringify(["git"]));
    await mockRail({ agent_session_models: [], agent_session_worktree_git_activity: null });
    renderPanel("/work/app", worktree);
    await screen.findByRole("navigation", { name: "Project context" });
    expect(screen.getByTitle("Worktree: /work/app/.automatic/worktrees/drift")).toHaveTextContent("feature/drift");
  });

  it("keeps the branch in the title when the project cannot be read", async () => {
    await mockRail({
      agent_session_models: [],
      agent_session_worktree_git_activity: null,
      read_project: () => Promise.reject("no such project"),
    });
    renderPanel("/work/app", worktree);
    expect(await screen.findByText(/Could not read the project: no such project/)).toBeInTheDocument();
    expect(await screen.findByTitle("Worktree: /work/app/.automatic/worktrees/drift")).toHaveTextContent("feature/drift");
  });
});
