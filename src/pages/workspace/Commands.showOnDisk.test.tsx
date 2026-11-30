import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import Commands from "./Commands";

describe("Commands show on disk", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      get_user_commands: [{ id: "deploy", description: "Deploy" }],
      read_user_command: "---\ndescription: Deploy\n---\n\nRun it\n",
      get_project_summaries: [],
    });
  });

  it("reveals the open command by its id", async () => {
    render(<Commands initialCommand="deploy" />);
    const button = await screen.findByRole("button", { name: /Show in/ });
    await userEvent.click(button);
    expect(invokeMock).toHaveBeenCalledWith("reveal_library_item", { kind: "command", name: "deploy" });
  });
});
