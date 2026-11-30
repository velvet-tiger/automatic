/**
 * The "Show in Finder" action appears for agents stored in the library and is
 * hidden for Codex agents, which live outside it.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import Subagents from "./Subagents";

const agentJson = (name: string) =>
  JSON.stringify({ name, content: `---\nname: ${name}\ndescription: d\n---\n\nbody\n` });

describe("Subagents show on disk", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      get_subagents: [
        { id: "reviewer", name: "Reviewer", source: "local", author: "You" },
        { id: "codex-foo-openai", name: "Codex Foo", source: "codex", author: "OpenAI" },
      ],
      get_project_summaries: [],
      get_projects_referencing_subagent: [],
      read_subagent: (args: InvokeArgs) => agentJson(args?.machineName === "reviewer" ? "Reviewer" : "Codex Foo"),
    });
  });

  it("offers the action for a library agent and reveals it by id", async () => {
    render(<Subagents />);
    await userEvent.click(await screen.findByText("Reviewer"));
    const button = await screen.findByRole("button", { name: /Show in/ });
    await userEvent.click(button);
    expect(invokeMock).toHaveBeenCalledWith("reveal_library_item", { kind: "subagent", name: "reviewer" });
  });

  it("hides the action for a Codex agent", async () => {
    render(<Subagents />);
    await userEvent.click(await screen.findByText("Codex Foo"));
    await screen.findByRole("button", { name: /Duplicate/ });
    expect(screen.queryByRole("button", { name: /Show in/ })).toBeNull();
  });
});
