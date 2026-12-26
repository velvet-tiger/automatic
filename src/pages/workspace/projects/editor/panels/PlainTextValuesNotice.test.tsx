import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../../../../test/tauriMock";
import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { PlainTextValuesNotice, ValuesRemovalNotice, filePlaces, removalTitle } from "./PlainTextValuesNotice";
import type { ProjectProblem, ValuesRemoval } from "../../types";

const problem: ProjectProblem = {
  kind: "mcp_values_in_plain_text",
  title: "MCP keys may be exposed in 2 files",
  description: "Agent config files hold environment or header values of `db` in plain text.",
  solution: ["Unarchive it first.", "Replace the keys."],
  agents: ["Codex CLI"],
  resources: ["db"],
  files: [
    { path: ".codex/config.toml", servers: ["db"], in_worktree: false },
    { path: ".claude/worktrees/a/opencode.json", servers: ["db"], in_worktree: true },
  ],
};
const clean: ValuesRemoval = { cleaned: ["opencode.json"], to_commit: [], commit_unknown: [], failed: [], problems: [] };

function renderNotice(readOnly = false) {
  const onRemoved = vi.fn().mockResolvedValue(undefined);
  render(
    <PlainTextValuesNotice problem={problem} selectedKey="app" readOnly={readOnly} syncing={false} onRemoved={onRemoved} />,
  );
  return onRemoved;
}

describe("PlainTextValuesNotice", () => {
  beforeEach(resetInvokeMock);

  it("keeps the files closed until asked", () => {
    renderNotice();
    expect(screen.queryByText(".codex/config.toml")).toBeNull();
    fireEvent.click(screen.getByText(/Show files \(1 in this project, 1 in worktrees\)/));
    expect(screen.getByText(".codex/config.toml")).toBeInTheDocument();
    expect(screen.getByText(".claude/worktrees/a/opencode.json")).toBeInTheDocument();
  });

  it("says before the click that servers go from the files of agents the project does not use", () => {
    renderNotice();
    expect(screen.getByText(/deletes these servers from the files of agents this project does not use/)).toBeInTheDocument();
  });

  it("removes the values and hands over the result", async () => {
    mockInvoke({ remove_plain_text_mcp_values: clean });
    const onRemoved = renderNotice();
    fireEvent.click(screen.getByText("Remove values"));
    await waitFor(() => expect(onRemoved).toHaveBeenCalledWith("app", clean));
    expect(invokeMock).toHaveBeenCalledWith("remove_plain_text_mcp_values", { name: "app" });
  });

  it("shows a failure and keeps the button", async () => {
    mockInvoke({
      remove_plain_text_mcp_values: () => {
        throw "disk full";
      },
    });
    const onRemoved = renderNotice();
    fireEvent.click(screen.getByText("Remove values"));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not remove the values: disk full");
    expect(onRemoved).not.toHaveBeenCalled();
    expect(screen.getByText("Remove values")).toBeEnabled();
  });

  it("offers no button for a project it may not change, and says what to do first", () => {
    renderNotice(true);
    expect(screen.queryByRole("button", { name: "Remove values" })).toBeNull();
    expect(screen.getByText("Unarchive it first.")).toBeInTheDocument();
  });

  it("names only the places that hold files", () => {
    expect(filePlaces(problem.files!.slice(0, 1))).toBe("1 in this project");
    expect(filePlaces(problem.files!.slice(1))).toBe("1 in worktrees");
  });
});

describe("ValuesRemovalNotice", () => {
  it("lists what needs a commit and what failed", () => {
    const onDismiss = vi.fn();
    render(
      <ValuesRemovalNotice
        removal={{
          cleaned: ["opencode.json"],
          to_commit: ["opencode.json"],
          commit_unknown: ["/tmp/wt"],
          failed: [{ path: ".zed/settings.json", reason: "It holds comments" }],
          problems: ["The sync did not finish."],
        }}
        onDismiss={onDismiss}
      />,
    );
    expect(screen.getByText("opencode.json")).toBeInTheDocument();
    expect(screen.getByText(/Review and commit the change/)).toBeInTheDocument();
    expect(screen.getByText("/tmp/wt")).toBeInTheDocument();
    expect(screen.getByText(/It holds comments/)).toBeInTheDocument();
    expect(screen.getByText("The sync did not finish.")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Dismiss"));
    expect(onDismiss).toHaveBeenCalled();
  });

  it("counts files in the title", () => {
    const failed = [{ path: "a", reason: "r" }];
    expect(removalTitle(clean)).toBe("Removed MCP values from 1 file");
    expect(removalTitle({ ...clean, failed })).toBe("Removed MCP values from 1 file. 1 file still holds MCP values");
    expect(removalTitle({ ...clean, cleaned: [], failed })).toBe("1 file still holds MCP values");
    expect(removalTitle({ ...clean, cleaned: [] })).toBe("No MCP values were left to remove");
  });
});
