import { beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ask } from "@tauri-apps/plugin-dialog";
import WorkTypes from "./WorkTypes";
import { resetSessionDefaultsForTests } from "../../lib/sessionDefaultsSetting";
import { GENERAL_WORK_TYPE, type WorkType } from "../../lib/workTypes";

const SMALL: WorkType = { ...GENERAL_WORK_TYPE, id: "small-task", name: "Small task", instructions: "Be quick.", effort: "low" };

/** A backend that keeps the user's types, as work_types.rs does. */
function mockBackend(own: WorkType[] = [], problem: string | null = null) {
  mockInvoke({
    agent_session_work_types: () => ({
      types: [
        ...[GENERAL_WORK_TYPE, SMALL].map((t) => own.find((o) => o.id === t.id) ?? t),
        ...own.filter((o) => !o.builtIn),
      ],
      problem,
    }),
    agent_session_save_work_type: (args: InvokeArgs) => {
      const sent = (args as { workType: WorkType }).workType;
      const saved = { ...sent, id: sent.id || "new-id", edited: sent.builtIn };
      own = [...own.filter((t) => t.id !== saved.id), saved];
      return saved;
    },
    agent_session_delete_work_type: (args: InvokeArgs) => {
      own = own.filter((t) => t.id !== (args as { id: string }).id);
    },
  });
}
const saves = () =>
  invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_save_work_type").map(([, args]) => (args as { workType: WorkType }).workType);

describe("Settings > Work types", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetSessionDefaultsForTests();
  });

  /** Adds a settings.json to the backend, and returns what it holds now. */
  const mockSettings = (settings: Record<string, unknown>) => {
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) => {
      if (cmd === "read_settings") return Promise.resolve(settings);
      if (cmd !== "write_settings") return answer(cmd, args);
      settings = (args as { settings: Record<string, unknown> }).settings;
      return Promise.resolve();
    });
    return () => settings;
  };

  it("sets the default type and keeps the other settings", async () => {
    mockBackend();
    const stored = mockSettings({ sync_mode: "copy", agent_session_defaults: { agent: "codex", worktree: true } });
    render(<WorkTypes />);
    // General is the default until the user sets another.
    expect(await screen.findByRole("button", { name: "General Default" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Set as default" })).toBeNull();
    expect(screen.getByText(/New session screen starts with this work type/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Small task" }));
    expect(screen.queryByText(/New session screen starts with this work type/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Set as default" }));
    expect(await screen.findByRole("button", { name: "Small task Default" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "General" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Set as default" })).toBeNull();
    expect(stored()).toMatchObject({
      sync_mode: "copy",
      agent_session_defaults: { agent: "codex", worktree: true, work_type: "small-task" },
    });
  });

  it("shows General as the default once the default type is deleted", async () => {
    mockBackend([{ ...SMALL, id: "mine", name: "Mine", builtIn: false }]);
    mockSettings({ agent_session_defaults: { work_type: "mine" } });
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Mine Default" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(await screen.findByRole("button", { name: "General Default" })).toBeTruthy();
  });

  it("says so when the default cannot be saved", async () => {
    mockBackend();
    mockSettings({});
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) =>
      cmd === "write_settings" ? Promise.reject("disk full") : answer(cmd, args),
    );
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Small task" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Set as default" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Set as default" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not set the default work type: disk full");
    expect(screen.getByRole("button", { name: "General Default" })).toBeTruthy();
  });

  it("edits a built-in type in place and restores the original", async () => {
    mockBackend();
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Small task" }));
    expect(screen.queryByRole("button", { name: "Restore original" })).toBeNull();
    fireEvent.change(screen.getByLabelText(/^Instructions/), { target: { value: "My way." } });
    fireEvent.click(await screen.findByRole("button", { name: "Restore original" }, { timeout: 2000 }));
    expect(saves()).toEqual([{ ...SMALL, instructions: "My way." }]);

    await waitFor(() => expect(screen.getByLabelText(/^Instructions/)).toHaveValue("Be quick."));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Restore original" })).toBeNull());
  });

  it("does not save a waiting change after the original is restored", async () => {
    mockBackend([{ ...SMALL, instructions: "My way.", edited: true }]);
    const page = render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: /^Small task/ }));
    fireEvent.change(screen.getByLabelText(/^Instructions/), { target: { value: "My way, again." } });
    fireEvent.click(screen.getByRole("button", { name: "Restore original" }));
    await waitFor(() => expect(screen.getByLabelText(/^Instructions/)).toHaveValue("Be quick."));
    page.unmount();
    expect(saves()).toEqual([]);
  });

  it("keeps the edits when the user cancels, and when restoring fails", async () => {
    mockBackend([{ ...SMALL, instructions: "My way.", edited: true }]);
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) =>
      cmd === "agent_session_delete_work_type" ? Promise.reject("disk full") : answer(cmd, args),
    );
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: /^Small task/ }));
    vi.mocked(ask).mockResolvedValueOnce(false);
    fireEvent.click(screen.getByRole("button", { name: "Restore original" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Restore original" })).toBeEnabled());
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_delete_work_type")).toBe(false);

    fireEvent.change(screen.getByLabelText(/^Instructions/), { target: { value: "My way, again." } });
    fireEvent.click(screen.getByRole("button", { name: "Restore original" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("disk full");
    await waitFor(() => expect(saves().map((t) => t.instructions)).toEqual(["My way, again."]));
    expect(screen.getByLabelText(/^Instructions/)).toHaveValue("My way, again.");
  });

  /** Holds each save open until `release` is called. */
  const holdSaves = () => {
    const answer = invokeMock.getMockImplementation()!;
    let release = () => {};
    const gate = new Promise<void>((resolve) => (release = resolve));
    invokeMock.mockImplementation(async (cmd: string, args: InvokeArgs) => {
      if (cmd === "agent_session_save_work_type") await gate;
      return answer(cmd, args);
    });
    return () => release();
  };

  it("restores only after a save that is under way has finished", async () => {
    mockBackend([{ ...SMALL, instructions: "My way.", edited: true }]);
    const release = holdSaves();
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: /^Small task/ }));
    fireEvent.change(screen.getByLabelText(/^Instructions/), { target: { value: "My way, again." } });
    await waitFor(() => expect(saves()).toHaveLength(1), { timeout: 2000 });
    fireEvent.click(screen.getByRole("button", { name: "Restore original" }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    const deletes = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_delete_work_type");
    expect(deletes()).toHaveLength(0);
    release();
    await waitFor(() => expect(screen.getByLabelText(/^Instructions/)).toHaveValue("Be quick."));
    expect(deletes()).toHaveLength(1);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Restore original" })).toBeNull());
  });

  it("shows the newest text when the user comes back before it is saved", async () => {
    mockBackend();
    const release = holdSaves();
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Small task" }));
    fireEvent.change(screen.getByLabelText(/^Instructions/), { target: { value: "My way." } });
    fireEvent.click(screen.getByRole("button", { name: "General" }));
    fireEvent.click(screen.getByRole("button", { name: "Small task" }));
    expect(screen.getByLabelText(/^Instructions/)).toHaveValue("My way.");
    release();
    expect(await screen.findByRole("button", { name: "Restore original" })).toBeTruthy();
    expect(screen.getByLabelText(/^Instructions/)).toHaveValue("My way.");
  });

  it("opens on the user's edited General, not the shipped one", async () => {
    mockBackend([{ ...GENERAL_WORK_TYPE, instructions: "Always my way.", edited: true }]);
    render(<WorkTypes />);
    expect(await screen.findByLabelText(/^Instructions/)).toHaveValue("Always my way.");
  });

  it("duplicates a built-in type", async () => {
    mockBackend();
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Small task" }));
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Duplicate" }));
    await waitFor(() => expect(screen.getByLabelText("Name")).toHaveValue("Small task copy"));
    expect(saves()).toEqual([{ ...SMALL, id: "", name: "Small task copy", builtIn: false }]);
  });

  it("saves the user's own type after a change, and when they leave before that", async () => {
    mockBackend([{ ...SMALL, id: "mine", name: "Mine", builtIn: false }]);
    const page = render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Mine" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Ours" } });
    await waitFor(() => expect(saves()).toHaveLength(1), { timeout: 2000 });
    expect(await screen.findByText("Saved")).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Ours too" } });
    page.unmount();
    expect(saves().map((t) => t.name)).toEqual(["Ours", "Ours too"]);
  });

  it("keeps a change that cannot be saved, and says so when the user leaves it", async () => {
    mockBackend([{ ...SMALL, id: "mine", name: "Mine", builtIn: false }]);
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args: InvokeArgs) =>
      cmd === "agent_session_save_work_type" && (args as { workType: WorkType }).workType.name === ""
        ? Promise.reject("Give the work type a name")
        : answer(cmd, args),
    );
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Mine" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "" } });
    fireEvent.change(screen.getByLabelText(/^Instructions/), { target: { value: "A long text." } });
    fireEvent.click(screen.getByRole("button", { name: "General" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Give the work type a name");

    fireEvent.click(screen.getByRole("button", { name: "Mine" }));
    expect(screen.getByLabelText(/^Instructions/)).toHaveValue("A long text.");
    expect(screen.getByText(/Not saved/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Mine again" } });
    expect(await screen.findByText("Saved", undefined, { timeout: 2000 })).toBeTruthy();
    expect(saves().slice(-1)[0]).toMatchObject({ name: "Mine again", instructions: "A long text." });
  });

  it("deletes a type and shows another", async () => {
    mockBackend([{ ...SMALL, id: "mine", name: "Mine", builtIn: false }]);
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Mine" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Mine" })).toBeNull());
    expect(screen.getByLabelText("Name")).toHaveValue("General");
  });

  it("does not offer to add types while the user's file cannot be read", async () => {
    mockBackend([], "Your work types are damaged");
    render(<WorkTypes />);
    expect(await screen.findByRole("alert")).toHaveTextContent("damaged");
    expect(screen.getByRole("button", { name: "New work type" })).toBeDisabled();
    // The shipped text is shown, so a change would replace the user's edits once the file is repaired.
    expect(screen.getByLabelText("Name")).toBeDisabled();
    expect(screen.getByLabelText(/^Instructions/)).toBeDisabled();
  });
});
