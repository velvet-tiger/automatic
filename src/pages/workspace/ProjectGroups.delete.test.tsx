/**
 * Deleting a group must not read it again. The page moves to the first
 * group left, or to the empty state when none are left (VEL-445).
 */
import { describe, it, expect, beforeEach } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import ProjectGroups from "./ProjectGroups";

function groupFile(name: string): string {
  return JSON.stringify({ name, description: `${name} description`, projects: [], created_at: "", updated_at: "" });
}

describe("ProjectGroups delete", () => {
  let groups: string[];

  beforeEach(() => {
    resetInvokeMock();
    groups = ["Alpha", "Beta"];
    mockInvoke({
      list_groups: () => [...groups],
      read_group: (args: InvokeArgs) => {
        const name = String(args?.name);
        if (!groups.includes(name)) return Promise.reject(`group '${name}' not found`);
        return groupFile(name);
      },
      delete_group: (args: InvokeArgs) => {
        groups = groups.filter((g) => g !== String(args?.name));
        return null;
      },
      get_project_summaries: [],
    });
  });

  const readsOf = (name: string) =>
    invokeMock.mock.calls.filter(([cmd, args]) => cmd === "read_group" && (args as { name?: string })?.name === name);

  it("opens the first group left and never reloads the deleted one", async () => {
    render(<ProjectGroups />);
    fireEvent.click(await screen.findByRole("button", { name: "Beta" }));
    expect(await screen.findByText("Beta description")).toBeInTheDocument();

    fireEvent.click(screen.getByTitle("Delete group"));

    expect(await screen.findByText("Alpha description")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText(/Failed to load group/)).not.toBeInTheDocument());
    expect(screen.queryByText(/could not be read/)).not.toBeInTheDocument();
    // One read before delete to word the warning, one to open it. None after.
    const deleteAt = invokeMock.mock.calls.findIndex(([cmd]) => cmd === "delete_group");
    const readsAfter = readsOf("Beta").filter((call) => invokeMock.mock.calls.indexOf(call) > deleteAt);
    expect(readsAfter).toHaveLength(0);
  });

  it("shows the empty state when the last group is deleted", async () => {
    groups = ["Alpha"];
    render(<ProjectGroups />);
    fireEvent.click(await screen.findByRole("button", { name: "Alpha" }));
    expect(await screen.findByText("Alpha description")).toBeInTheDocument();

    fireEvent.click(screen.getByTitle("Delete group"));

    expect(await screen.findByText("No group selected")).toBeInTheDocument();
    expect(screen.queryByText(/Failed to load group/)).not.toBeInTheDocument();
  });
});
