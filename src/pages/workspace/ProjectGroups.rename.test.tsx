/**
 * Renaming a group from its page (VEL-475). The page shows the renamed group
 * selected, and other pages hear the rename through `groups-updated`.
 */
import { describe, it, expect, beforeEach, afterEach } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import ProjectGroups from "./ProjectGroups";
import { groupRenamedIn, type GroupRenamed } from "../../lib/groupEvents";

function groupFile(name: string): string {
  return JSON.stringify({ name, description: `${name} description`, projects: [], created_at: "", updated_at: "" });
}

describe("ProjectGroups rename", () => {
  let groups: string[];
  let heard: (GroupRenamed | null)[];
  let refuseRename: string | null;
  const listener = (event: Event) => heard.push(groupRenamedIn(event));

  beforeEach(() => {
    resetInvokeMock();
    groups = ["Alpha", "Beta"];
    heard = [];
    refuseRename = null;
    window.addEventListener("groups-updated", listener);
    mockInvoke({
      list_groups: () => [...groups],
      read_group: (args: InvokeArgs) => {
        const name = String(args?.name);
        if (!groups.includes(name)) return Promise.reject(`group '${name}' not found`);
        return groupFile(name);
      },
      rename_group: (args: InvokeArgs) => {
        if (refuseRename !== null) return Promise.reject(refuseRename);
        const from = String(args?.oldName);
        const to = String(args?.newName);
        groups = groups.map((g) => (g === from ? to : g));
        return null;
      },
      get_project_summaries: [],
    });
  });

  afterEach(() => window.removeEventListener("groups-updated", listener));

  const renameCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "rename_group");

  async function startRename(group: string) {
    render(<ProjectGroups />);
    fireEvent.click(await screen.findByRole("button", { name: group }));
    expect(await screen.findByText(`${group} description`)).toBeInTheDocument();
    fireEvent.click(screen.getByTitle("Rename group"));
    return screen.getByLabelText("Group name");
  }

  it("renames the group, keeps it selected and tells other pages", async () => {
    const input = await startRename("Beta");
    fireEvent.change(input, { target: { value: "  Gamma  " } });
    fireEvent.click(screen.getByRole("button", { name: "Rename" }));

    expect(await screen.findByRole("heading", { name: "Gamma" })).toBeInTheDocument();
    expect(renameCalls()).toEqual([["rename_group", { oldName: "Beta", newName: "Gamma" }]]);
    expect(screen.getByRole("button", { name: "Gamma" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Beta" })).not.toBeInTheDocument();
    await waitFor(() => expect(heard).toContainEqual({ from: "Beta", to: "Gamma" }));
    expect(screen.queryByText(/Failed to (rename|load) group/)).not.toBeInTheDocument();
  });

  it("refuses an empty name or another group's name before calling the backend", async () => {
    const input = await startRename("Beta");

    fireEvent.change(input, { target: { value: "   " } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByText("Enter a name for the group.")).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "alpha" } });
    fireEvent.click(screen.getByRole("button", { name: "Rename" }));
    expect(await screen.findByText('A group named "Alpha" already exists.')).toBeInTheDocument();

    expect(renameCalls()).toHaveLength(0);
    expect(heard).toHaveLength(0);
  });

  it("keeps the old group when the backend refuses the rename", async () => {
    refuseRename = "Group 'Beta' was not renamed: disk full";
    const input = await startRename("Beta");
    fireEvent.change(input, { target: { value: "Gamma" } });
    fireEvent.click(screen.getByRole("button", { name: "Rename" }));

    expect(await screen.findByText(/Failed to rename group: Group 'Beta' was not renamed/)).toBeInTheDocument();
    expect(screen.getByLabelText("Group name")).toHaveValue("Gamma");
    expect(screen.getByRole("button", { name: "Beta" })).toBeInTheDocument();
    expect(heard).toHaveLength(0);
  });
});

describe("groupRenamedIn", () => {
  it("reads only a well-formed rename", () => {
    expect(groupRenamedIn(new CustomEvent("groups-updated", { detail: { renamed: { from: "a", to: "b" } } }))).toEqual({ from: "a", to: "b" });
    expect(groupRenamedIn(new CustomEvent("groups-updated"))).toBeNull();
    expect(groupRenamedIn(new CustomEvent("groups-updated", { detail: { renamed: { from: 1 } } }))).toBeNull();
    expect(groupRenamedIn(new Event("groups-updated"))).toBeNull();
  });
});
