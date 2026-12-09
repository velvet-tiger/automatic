/**
 * The Skills list a session opens from its message box: it shows the
 * project's skills, runs one, and says why Run is off.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen } from "@testing-library/react";
import Composer from "./Composer";
import SkillsModal from "./SkillsModal";

function renderModal(props: Partial<Parameters<typeof SkillsModal>[0]> = {}) {
  const onRun = vi.fn();
  const onClose = vi.fn();
  render(
    <SkillsModal
      project="proj-key"
      projectName="Demo"
      agent="claude"
      args=""
      canRun
      blockedReason="Blocked for a reason"
      onRun={onRun}
      onClose={onClose}
      {...props}
    />,
  );
  return { onRun, onClose };
}

describe("SkillsModal", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      read_project: JSON.stringify({ name: "Demo", skills: ["git-commit", "release-prep"] }),
      get_skills: [
        { name: "git-commit", description: "Write a commit" },
        { name: "release-prep", description: "Prepare a release" },
        { name: "unrelated", description: "Not in the project" },
      ],
    });
  });

  it("lists only the project's skills and runs the one picked", async () => {
    const { onRun } = renderModal();
    expect(await screen.findByText("git-commit")).toBeInTheDocument();
    expect(screen.getByText("Prepare a release")).toBeInTheDocument();
    expect(screen.queryByText("unrelated")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Run release-prep" }));
    expect(onRun).toHaveBeenCalledWith("release-prep");
  });

  it("filters by name or description", async () => {
    renderModal();
    await screen.findByText("git-commit");
    fireEvent.change(screen.getByLabelText("Search skills"), { target: { value: "release" } });
    expect(screen.queryByText("git-commit")).toBeNull();
    expect(screen.getByText("release-prep")).toBeInTheDocument();
  });

  it("turns Run off and says why when the session cannot take a message", async () => {
    const { onRun } = renderModal({ canRun: false });
    const run = await screen.findByRole("button", { name: "Run git-commit" });
    expect(run).toBeDisabled();
    expect(screen.getByText("Blocked for a reason")).toBeInTheDocument();
    fireEvent.click(run);
    expect(onRun).not.toHaveBeenCalled();
  });

  it("says so when the project has no skills", async () => {
    mockInvoke({ read_project: JSON.stringify({ name: "Demo" }), get_skills: [] });
    renderModal();
    expect(await screen.findByText(/This project has no skills/)).toBeInTheDocument();
  });

  it("shows an error when the project cannot be read", async () => {
    mockInvoke({
      read_project: () => {
        throw new Error("no such project");
      },
      get_skills: [],
    });
    renderModal();
    expect(await screen.findByText(/Could not load the project's skills/)).toBeInTheDocument();
  });

  it("closes on Escape", async () => {
    const { onClose } = renderModal();
    await screen.findByText("git-commit");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});

describe("Composer Skills button", () => {
  it("shows only when onSkills is set, and calls it", () => {
    const onSkills = vi.fn();
    const { rerender } = render(
      <Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Message" canSend />,
    );
    expect(screen.queryByRole("button", { name: "Skills" })).toBeNull();

    rerender(
      <Composer value="" onChange={() => {}} onSubmit={() => {}} placeholder="Message" canSend onSkills={onSkills} />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Skills" }));
    expect(onSkills).toHaveBeenCalled();
  });
});
