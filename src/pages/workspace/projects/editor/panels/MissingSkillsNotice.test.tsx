import { describe, it, expect, beforeEach, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs } from "../../../../../test/tauriMock";
import { MissingSkillsNotice } from "./MissingSkillsNotice";
import type { MissingSkill, ProjectProblem } from "../../types";

const skill = (name: string, overrides: Partial<MissingSkill> = {}): MissingSkill => ({
  name,
  has_copy: true,
  removal_deletes: true,
  profiles: [],
  integrations: [],
  ...overrides,
});

const problem: ProjectProblem = {
  kind: "missing_skills",
  title: "3 skills are not in your library",
  description: "This project uses skills, but Automatic cannot find them.",
  agents: [],
  resources: ["kept", "gone", "shared"],
  missing_skills: [
    skill("kept"),
    skill("gone", { has_copy: false, removal_deletes: false }),
    skill("shared", { profiles: ["Team"] }),
  ],
};

function renderNotice(readOnly = false, skills = problem.missing_skills) {
  const onRepaired = vi.fn().mockResolvedValue(undefined);
  render(
    <MissingSkillsNotice problem={{ ...problem, missing_skills: skills }} selectedKey="app" readOnly={readOnly} syncing={false} onRepaired={onRepaired} />,
  );
  return onRepaired;
}

describe("MissingSkillsNotice", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      restore_missing_skill: { status: "restored", sync_error: null },
      remove_missing_skill: { sync_error: null },
    });
  });

  it("restores a skill that has a copy, and offers it only then", async () => {
    const onRepaired = renderNotice();
    expect(screen.queryByRole("button", { name: "Restore gone" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    await waitFor(() => expect(onRepaired).toHaveBeenCalledWith("app", { removed: null, error: null }));
    expect(invokeMock).toHaveBeenCalledWith("restore_missing_skill", { name: "app", skillName: "kept", acknowledged: [], acknowledgedFolders: [] });
  });

  it("removes only after the user confirms, and warns that the copy goes too", async () => {
    const onRepaired = renderNotice();
    fireEvent.click(screen.getByRole("button", { name: "Remove kept from project" }));
    let confirm = screen.getByRole("group", { name: "Remove kept?" });
    expect(confirm).toHaveTextContent(/deletes the project's copies of it, which may be the last ones. Copy the files .* first. Restore keeps only the copy in .agents\/skills/);
    fireEvent.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(invokeMock).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Remove gone from project" }));
    confirm = screen.getByRole("group", { name: "Remove gone?" });
    expect(confirm).not.toHaveTextContent(/delete/);
    fireEvent.click(within(confirm).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(onRepaired).toHaveBeenCalledWith("app", { removed: "gone", error: null }));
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

  it("warns about a folder that goes even though it cannot be restored", () => {
    renderNotice(false, [skill("odd", { has_copy: false })]);
    expect(screen.queryByRole("button", { name: "Restore odd" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Remove odd from project" }));
    expect(screen.getByRole("group", { name: "Remove odd?" })).toHaveTextContent(
      /deletes the project's copies of it, which may be the last ones. Copy the files .* first\./,
    );
  });

  it("names the integration that provides a skill instead of offering to remove it", () => {
    renderNotice(false, [skill("linked", { integrations: ["Linear"] })]);
    expect(screen.queryByRole("button", { name: "Remove linked from project" })).toBeNull();
    expect(screen.getByText(/It comes from the integration "Linear". To remove it, detach that integration./)).toBeInTheDocument();
  });

  it("says what blocks a restore instead of offering it", () => {
    renderNotice(false, [skill("taken", { restore_blocked: "A folder is in the way." })]);
    expect(screen.queryByRole("button", { name: "Restore taken" })).toBeNull();
    expect(screen.getByText(/it cannot be restored. A folder is in the way./)).toBeInTheDocument();
  });

  it("asks before a restore replaces other projects' copies, and asks again when they change", async () => {
    const a = { key: "key-a", name: "Site" };
    const b = { key: "key-b", name: "Shop" };
    mockInvoke({
      restore_missing_skill: (args: InvokeArgs) => {
        const seen = args!.acknowledged as string[];
        if (seen.length === 0) return { status: "needs_confirmation", projects: [a], own_folders: [] };
        if (seen.length === 1) return { status: "needs_confirmation", projects: [a, b], own_folders: [] };
        return { status: "restored", sync_error: null };
      },
    });
    const onRepaired = renderNotice();
    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    let ask = await screen.findByRole("group", { name: "Restore kept?" });
    expect(ask).toHaveTextContent(/The project "Site" has a different copy of "kept"/);
    fireEvent.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(invokeMock).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    ask = await screen.findByRole("group", { name: "Restore kept?" });
    await waitFor(() => expect(within(ask).getByRole("button", { name: "Restore" })).toBeEnabled());
    fireEvent.click(within(ask).getByRole("button", { name: "Restore" }));
    await waitFor(() =>
      expect(screen.getByRole("group", { name: "Restore kept?" })).toHaveTextContent(/The projects "Site", "Shop" have/),
    );
    expect(onRepaired).not.toHaveBeenCalled();

    ask = screen.getByRole("group", { name: "Restore kept?" });
    await waitFor(() => expect(within(ask).getByRole("button", { name: "Restore" })).toBeEnabled());
    fireEvent.click(within(ask).getByRole("button", { name: "Restore" }));
    await waitFor(() => expect(onRepaired).toHaveBeenCalledWith("app", { removed: null, error: null }));
    expect(invokeMock).toHaveBeenLastCalledWith("restore_missing_skill", {
      name: "app",
      skillName: "kept",
      acknowledged: ["key-a", "key-b"],
      acknowledgedFolders: [],
    });
  });

  it("asks before a restore replaces this project's own agent copy, and names the folder", async () => {
    const folder = "/work/app/.claude/skills/kept";
    mockInvoke({
      restore_missing_skill: (args: InvokeArgs) =>
        (args!.acknowledgedFolders as string[]).includes(folder)
          ? { status: "restored", sync_error: null }
          : { status: "needs_confirmation", projects: [], own_folders: [folder] },
    });
    const onRepaired = renderNotice();
    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    const ask = await screen.findByRole("group", { name: "Restore kept?" });
    expect(ask).toHaveTextContent(`This project's own copy of "kept" in "${folder}" is different`);
    expect(onRepaired).not.toHaveBeenCalled();
    await waitFor(() => expect(within(ask).getByRole("button", { name: "Restore" })).toBeEnabled());
    fireEvent.click(within(ask).getByRole("button", { name: "Restore" }));
    await waitFor(() => expect(onRepaired).toHaveBeenCalledWith("app", { removed: null, error: null }));
  });

  it("tells a failed sync apart from a repair that changed nothing", async () => {
    mockInvoke({
      restore_missing_skill: () => {
        throw "the scan blocked it";
      },
      remove_missing_skill: { sync_error: "disk full" },
    });
    const onRepaired = renderNotice();
    fireEvent.click(screen.getByRole("button", { name: "Restore kept" }));
    await waitFor(() =>
      expect(onRepaired).toHaveBeenLastCalledWith("app", {
        removed: null,
        error: 'Could not restore "kept": the scan blocked it',
      }),
    );
    await waitFor(() => expect(screen.getByRole("button", { name: "Restore kept" })).toBeEnabled());

    fireEvent.click(screen.getByRole("button", { name: "Remove kept from project" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() =>
      expect(onRepaired).toHaveBeenLastCalledWith("app", {
        removed: "kept",
        error: '"kept" was removed from the project, but the project could not be synced: disk full',
      }),
    );
  });
});
