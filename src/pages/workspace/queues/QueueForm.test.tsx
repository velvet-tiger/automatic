import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
// The Tauri mocks load with this import, so it must come before any module that calls Tauri.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../../test/tauriMock";
import type { QueueView } from "../../../lib/queues";
import { setUi2 } from "../../../lib/ui2";
import { choose, shownText } from "../../../test/footerPickers";
import { queueFixture } from "../../../test/queueFixtures";

vi.mock("../../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({
    projects: [
      { key: "key-app", name: "App", directory: "/app", readOnly: false, archived: false },
      { key: "key-old", name: "Old", directory: "/old", readOnly: false, archived: true },
    ],
  }),
}));

import QueueForm from "./QueueForm";

/** Lets every pending promise finish, and renders what it changed. */
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

async function renderForm(initial: QueueView | null = null, routes: Record<string, InvokeRoute> = {}) {
  mockInvoke({ list_groups: ["Core"], queue_create: "new-id", ...routes });
  const onSaved = vi.fn();
  const view = render(<QueueForm initial={initial} otherNames={["Deploys"]} onSaved={onSaved} onCancel={() => {}} />);
  await settle();
  return { ...view, onSaved };
}

const type = (label: string, value: string) => fireEvent.change(screen.getByRole("textbox", { name: label }), { target: { value } });
const submit = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }));
  await settle();
};
const created = () => invokeMock.mock.calls.filter(([command]) => command === "queue_create").map(([, args]) => args);

describe.each([false, true])("Queue form, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  it("creates a queue for all projects, one at a time, when only the texts are filled in", async () => {
    const { container, onSaved } = await renderForm();
    expect(container.querySelector("select")).toBeNull();
    expect(screen.queryByText(/Who does the work/)).toBeNull();
    type("Name", " Tests and builds ");
    type("When should agents use it?", "Full suites");
    await submit("Create queue");
    expect(created()).toEqual([
      { settings: { name: "Tests and builds", useFor: "Full suites", scope: null, maxRunning: 1, heavy: false, alone: false } },
    ]);
    expect(onSaved).toHaveBeenCalledTimes(1);
  });

  it("offers Runs alone only with Heavy work, and fixes the count to 1", async () => {
    await renderForm();
    const heavy = screen.getByRole("checkbox", { name: "Heavy work" });
    const alone = screen.getByRole("checkbox", { name: "Runs alone" });
    expect(alone).toBeDisabled();
    await choose("How many at once?", "3");
    fireEvent.click(heavy);
    fireEvent.click(alone);
    expect(alone).toBeChecked();
    expect(shownText("How many at once?")).toBe("1");
    expect(screen.getByRole("button", { name: "How many at once?" })).toBeDisabled();
    fireEvent.click(heavy);
    expect(alone).not.toBeChecked();
    expect(alone).toBeDisabled();
    expect(screen.getByRole("button", { name: "How many at once?" })).toBeEnabled();
  });

  it("limits a queue to chosen projects and groups, and needs at least one", async () => {
    await renderForm();
    type("Name", "Timing");
    type("When should agents use it?", "Measurements");
    await choose("Projects", "Chosen projects and groups");
    await submit("Create queue");
    expect(screen.getByRole("alert")).toHaveTextContent("Choose at least one project or group");
    expect(created()).toEqual([]);

    fireEvent.click(screen.getByRole("button", { name: "Add a project or group" }));
    // An archived project can start no session, so it is not offered.
    expect(screen.queryByRole("option", { name: "Old" })).toBeNull();
    fireEvent.click(screen.getByRole("option", { name: "App" }));
    fireEvent.click(screen.getByRole("button", { name: "Add a project or group" }));
    fireEvent.click(screen.getByRole("option", { name: "Core" }));
    await submit("Create queue");
    expect(created()).toEqual([
      { settings: expect.objectContaining({ scope: { kind: "many", projects: ["key-app"], groups: ["Core"] } }) },
    ]);
  });

  it("names a chosen project it no longer knows without showing its key", async () => {
    const base = queueFixture("q");
    await renderForm({ ...base, settings: { ...base.settings, scope: { kind: "many", projects: ["key-gone", "key-old"], groups: [] } } });
    expect(screen.getByText("Unknown project")).toBeInTheDocument();
    expect(screen.getByText("Old")).toBeInTheDocument();
    expect(screen.queryByText("key-gone")).toBeNull();
  });

  it("refuses the name of another queue", async () => {
    await renderForm();
    type("Name", "deploys");
    type("When should agents use it?", "Staging");
    await submit("Create queue");
    expect(screen.getByRole("alert")).toHaveTextContent("There is already a queue named deploys.");
    expect(created()).toEqual([]);
  });

  it("shows a failed save and keeps what was typed", async () => {
    const { onSaved } = await renderForm(null, { queue_create: () => Promise.reject(new Error("disk full")) });
    type("Name", "Builds");
    type("When should agents use it?", "Builds");
    await submit("Create queue");
    expect(screen.getByRole("alert")).toHaveTextContent("Could not save the queue: Error: disk full");
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveValue("Builds");
    expect(screen.getByRole("button", { name: "Create queue" })).toBeEnabled();
    expect(onSaved).not.toHaveBeenCalled();
  });

  it("says when the groups cannot be listed", async () => {
    await renderForm(null, { list_groups: () => Promise.reject(new Error("no access")) });
    expect(screen.getByRole("alert")).toHaveTextContent("Could not list the groups: Error: no access");
  });
});
