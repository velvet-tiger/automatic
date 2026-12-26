import { describe, it, expect, beforeEach, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../../../../test/tauriMock";
import { MissingSkillsNotice } from "./MissingSkillsNotice";
import type { ProjectProblem } from "../../types";

const problem: ProjectProblem = {
  kind: "missing_skills",
  title: "3 skills are not in your library",
  description: "This project uses skills, but Automatic cannot find them.",
  agents: [],
  resources: ["kept", "gone", "shared"],
  missing_skills: [
    { name: "kept", has_copy: true, profiles: [] },
    { name: "gone", has_copy: false, profiles: [] },
    { name: "shared", has_copy: true, profiles: ["Team"] },
  ],
};

function renderNotice(readOnly = false) {
  const onRepaired = vi.fn().mockResolvedValue(undefined);
  render(
    <MissingSkillsNotice problem={problem} selectedKey="app" readOnly={readOnly} syncing={false} onRepaired={onRepaired} />,
  );
  return onRepaired;
}

describe("MissingSkillsNotice", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ restore_missing_skill: null, remove_missing_skill: null });
  });

  it("restores a skill that has a copy, and offers it only then", async () => {
    const onRepaired = renderNotice();
    expect(screen.queryByRole("button", { name: "Restore gone" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    await waitFor(() => expect(onRepaired).toHaveBeenCalledWith("app"));
    expect(invokeMock).toHaveBeenCalledWith("restore_missing_skill", { name: "app", skillName: "kept" });
  });

  it("removes only after the user confirms, and warns that the copy goes too", async () => {
    const onRepaired = renderNotice();
    fireEvent.click(screen.getByRole("button", { name: "Remove kept from project" }));
    let confirm = screen.getByRole("group", { name: "Remove kept?" });
    expect(confirm).toHaveTextContent(/deletes the project's copy, which may be the last one/);
    fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(invokeMock).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Remove gone from project" }));
    confirm = screen.getByRole("group", { name: "Remove gone?" });
    expect(confirm).not.toHaveTextContent(/copy/);
    fireEvent.click(within(confirm).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(onRepaired).toHaveBeenCalledWith("app"));
    expect(invokeMock).toHaveBeenCalledWith("remove_missing_skill", { name: "app", skillName: "gone" });
  });

  it("names the profile to edit instead of offering to remove its skill", () => {
    renderNotice();
    expect(screen.queryByRole("button", { name: "Remove shared from project" })).toBeNull();
    expect(screen.getByText(/It comes from the profile "Team". To remove it, edit that profile./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Restore shared" })).toBeInTheDocument();
  });

  it("still offers Restore, but not Remove, for a project it may not change", () => {
    renderNotice(true);
    expect(screen.getByRole("button", { name: "Restore kept" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: /from project/ })).toBeNull();
  });

  it("shows a failure in place and keeps the buttons", async () => {
    mockInvoke({
      restore_missing_skill: () => {
        throw "the scan blocked it";
      },
    });
    const onRepaired = renderNotice();
    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    expect(await screen.findByRole("alert")).toHaveTextContent('Could not restore "kept": the scan blocked it');
    expect(onRepaired).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Restore kept" })).toBeEnabled();
  });
});
