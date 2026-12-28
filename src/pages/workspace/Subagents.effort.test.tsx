/**
 * The Effort picker and the notes on settings that do nothing in a sub-agent,
 * in the editor and the read-only view.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { setUi2 } from "../../lib/ui2";
import Subagents from "./Subagents";

const file = (extra: string) => `---\nname: reviewer\ndescription: d\n${extra}---\n\nbody\n`;

async function openReviewer(extra: string) {
  mockInvoke({
    get_subagents: [{ id: "reviewer", name: "Reviewer", source: "local", author: "You" }],
    get_project_summaries: [],
    get_projects_referencing_subagent: [],
    read_subagent: JSON.stringify({ name: "reviewer", content: file(extra) }),
    scan_asset_content: { blocked: false, findings: [] },
    save_subagent: null,
  });
  render(<Subagents />);
  await userEvent.click(await screen.findByText("Reviewer"));
  await screen.findByRole("button", { name: "Edit" });
}

const edit = () => userEvent.click(screen.getByRole("button", { name: "Edit" }));
const save = () => userEvent.click(screen.getByRole("button", { name: "Save" }));
const expectSaved = (extra: string) =>
  expect(invokeMock).toHaveBeenCalledWith("save_subagent", {
    machineName: "reviewer",
    name: "reviewer",
    content: file(extra),
  });

describe("Subagents effort", () => {
  beforeEach(() => resetInvokeMock());
  afterEach(() => setUi2(false));

  it("shows the effort and saves a new one", async () => {
    await openReviewer("effort: high\n");
    expect(screen.getByText("High")).toBeInTheDocument();
    await edit();
    const picker = screen.getByRole("combobox", { name: "Effort" });
    expect(picker).toHaveValue("high");
    await userEvent.selectOptions(picker, "xhigh");
    await save();
    expectSaved("effort: xhigh\n");
  });

  it("keeps an effort it does not know selectable", async () => {
    await openReviewer("effort: ultra\n");
    await edit();
    expect(screen.getByRole("combobox", { name: "Effort" })).toHaveValue("ultra");
  });

  it("offers the same choices in UI 2.0", async () => {
    setUi2(true);
    await openReviewer("");
    await edit();
    await userEvent.click(screen.getByLabelText(/^Effort/));
    await userEvent.click(await screen.findByText("Max"));
    await save();
    expectSaved("effort: max\n");
  });

  it("notes a setting that does nothing in both views and still saves", async () => {
    await openReviewer("context: fork\npriority: high\n");
    const context = /context works in skills, not in sub-agents/;
    expect(screen.getByText(context)).toBeInTheDocument();
    expect(screen.getByText("Claude Code ignores priority.")).toBeInTheDocument();
    await edit();
    expect(screen.getByText(context)).toBeInTheDocument();
    await save();
    expectSaved("context: fork\npriority: high\n");
  });
});
