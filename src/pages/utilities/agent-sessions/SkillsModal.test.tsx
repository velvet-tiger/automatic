/**
 * The Skills list a session opens from its message box: it shows the
 * project's skills, runs one, and says why Run is off.
 */
import { useState } from "react";
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import Composer from "./Composer";
import SkillsModal from "./SkillsModal";
import { GENERAL_WORK_TYPE } from "../../../lib/workTypes";

function renderModal(props: Partial<Parameters<typeof SkillsModal>[0]> = {}) {
  const onRun = vi.fn();
  const onClose = vi.fn();
  // Holds the text as the session's message box does.
  function Host() {
    const [args, setArgs] = useState(props.args ?? "");
    return (
      <SkillsModal
        project="proj-key"
        projectName="Demo"
        agent="claude"
        canRun
        blockedReason="Blocked for a reason"
        onRun={onRun}
        onClose={onClose}
        {...props}
        args={args}
        onArgsChange={setArgs}
      />
    );
  }
  render(<Host />);
  return { onRun, onClose };
}

const PROJECT_ROUTES = {
  read_project: JSON.stringify({ name: "Demo", skills: ["git-commit", "release-prep"] }),
  get_skills: [
    { name: "git-commit", description: "Write a commit" },
    { name: "release-prep", description: "Prepare a release" },
    { name: "unrelated", description: "Not in the project" },
  ],
};

describe("SkillsModal", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke(PROJECT_ROUTES);
  });

  it("lists only the project's skills and runs the one picked", async () => {
    const { onRun } = renderModal();
    expect(await screen.findByText("git-commit")).toBeInTheDocument();
    expect(screen.getByText("Prepare a release")).toBeInTheDocument();
    expect(screen.queryByText("unrelated")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Run release-prep" }));
    expect(onRun).toHaveBeenCalledWith("/release-prep");
  });

  it("starts the context box with the message box's text, and sends what is typed there", async () => {
    const { onRun } = renderModal({ args: "draft" });
    await screen.findByText("git-commit");
    const context = screen.getByLabelText("Context (optional)");
    expect(context).toHaveValue("draft");
    fireEvent.change(context, { target: { value: "only the docs" } });
    fireEvent.click(screen.getByRole("button", { name: "Run git-commit" }));
    expect(onRun).toHaveBeenCalledWith("/git-commit only the docs");
  });

  it("keeps the context box open to edits while Run is off", async () => {
    renderModal({ canRun: false });
    await screen.findByText("git-commit");
    fireEvent.change(screen.getByLabelText("Context (optional)"), { target: { value: "for later" } });
    expect(screen.getByLabelText("Context (optional)")).toHaveValue("for later");
  });

  it("lists the library skills the project lacks on the Library tab, and runs one by its text", async () => {
    mockInvoke({
      ...PROJECT_ROUTES,
      get_skill_run_brief: { name: "unrelated", content: "Do the thing.", dir: "/lib/unrelated", blocked_reason: null },
    });
    const { onRun } = renderModal({ args: "now" });
    await screen.findByText("git-commit");
    fireEvent.click(screen.getByRole("tab", { name: /Library Skills/ }));

    expect(screen.getByText("unrelated")).toBeInTheDocument();
    expect(screen.queryByText("git-commit")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Run unrelated" }));
    await waitFor(() => expect(onRun).toHaveBeenCalledTimes(1));
    const message = onRun.mock.calls[0]![0] as string;
    expect(message).toContain("Input: now");
    expect(message).toContain('<skill name="unrelated">\nDo the thing.\n</skill>');
  });

  it("searches only the open tab", async () => {
    renderModal();
    await screen.findByText("git-commit");
    fireEvent.change(screen.getByLabelText("Search skills"), { target: { value: "unrelated" } });
    expect(screen.getByText("No skills match your search.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Library Skills/ }));
    expect(screen.getByText("unrelated")).toBeInTheDocument();
  });

  it("sends nothing when the list closes while a library skill is read", async () => {
    let finish: (value: unknown) => void = () => {};
    mockInvoke({
      ...PROJECT_ROUTES,
      get_skill_run_brief: () => new Promise((resolve) => (finish = resolve)),
    });
    const { onRun } = renderModal();
    await screen.findByText("git-commit");
    fireEvent.click(screen.getByRole("tab", { name: /Library Skills/ }));
    fireEvent.click(screen.getByRole("button", { name: "Run unrelated" }));
    cleanup();
    finish({ name: "unrelated", content: "x", dir: "/d", blocked_reason: null });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(onRun).not.toHaveBeenCalled();
  });

  it("shows why a blocked library skill was not sent", async () => {
    mockInvoke({
      ...PROJECT_ROUTES,
      get_skill_run_brief: { name: "unrelated", content: "x", dir: "/d", blocked_reason: "Blocked unsafe skill 'unrelated'" },
    });
    const { onRun } = renderModal();
    await screen.findByText("git-commit");
    fireEvent.click(screen.getByRole("tab", { name: /Library Skills/ }));
    fireEvent.click(screen.getByRole("button", { name: "Run unrelated" }));
    expect(await screen.findByText(/Blocked unsafe skill 'unrelated'/)).toBeInTheDocument();
    expect(onRun).not.toHaveBeenCalled();
  });

  it("lists a skill the library no longer has with Run off, and says where to fix it", async () => {
    mockInvoke({
      ...PROJECT_ROUTES,
      read_project: JSON.stringify({ name: "Demo", skills: ["git-commit", "lost"] }),
      read_skill: "",
    });
    const { onRun } = renderModal();
    expect(await screen.findByText("Not in your library")).toBeInTheDocument();
    const run = screen.getByRole("button", { name: "Run lost" });
    expect(run).toBeDisabled();
    expect(run).toHaveAttribute("title", expect.stringMatching(/not in your library.*problem list/));
    run.removeAttribute("disabled");
    fireEvent.click(run);
    expect(onRun).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Run git-commit" })).toBeEnabled();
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

  it("lists the whole library, without tabs, for a session with no project of its own", async () => {
    mockInvoke({
      ...PROJECT_ROUTES,
      read_project: () => {
        throw new Error("no such project");
      },
      get_skill_run_brief: { name: "git-commit", content: "Commit it.", dir: "/lib/git-commit", blocked_reason: null },
    });
    const { onRun } = renderModal({ project: null });
    expect(await screen.findByText("git-commit")).toBeInTheDocument();
    expect(screen.getByText("unrelated")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Library Skills" })).toBeInTheDocument();
    expect(screen.queryByRole("tab")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Run git-commit" }));
    // Sent by its text: the run's folder has no synced skill to name.
    await waitFor(() => expect(onRun).toHaveBeenCalledWith(expect.stringContaining("Commit it.")));
  });

  it("has no work type picker for a session that is already open", async () => {
    renderModal();
    await screen.findByText("git-commit");
    expect(screen.queryByRole("button", { name: "Work type" })).toBeNull();
  });

  it("picks a work type, and Escape closes only its list", async () => {
    const onChange = vi.fn();
    const types = [GENERAL_WORK_TYPE, { ...GENERAL_WORK_TYPE, id: "bug-fix", name: "Bug fix" }];
    const { onClose } = renderModal({ workType: { value: "general", types, onChange } });
    const picker = await screen.findByRole("button", { name: "Work type" });
    expect(picker).toHaveTextContent("Work type: General");
    fireEvent.click(picker);
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.queryByRole("listbox", { name: "Work type" })).toBeNull();
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(picker);
    fireEvent.click(screen.getByRole("option", { name: /Bug fix/ }));
    expect(onChange).toHaveBeenCalledWith("bug-fix");
  });

  it("locks the work type while a library skill is read", async () => {
    mockInvoke({ ...PROJECT_ROUTES, get_skill_run_brief: () => new Promise(() => {}) });
    renderModal({ workType: { value: "general", types: [GENERAL_WORK_TYPE], onChange: vi.fn() } });
    await screen.findByText("git-commit");
    fireEvent.click(screen.getByRole("tab", { name: /Library Skills/ }));
    fireEvent.click(screen.getByRole("button", { name: "Run unrelated" }));
    expect(screen.getByRole("button", { name: "Work type" })).toBeDisabled();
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
