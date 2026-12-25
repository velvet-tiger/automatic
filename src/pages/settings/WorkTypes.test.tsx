import { beforeEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import WorkTypes from "./WorkTypes";
import { GENERAL_WORK_TYPE, type WorkType } from "../../lib/workTypes";

const SMALL: WorkType = { ...GENERAL_WORK_TYPE, id: "small-task", name: "Small task", instructions: "Be quick.", effort: "low" };

/** A backend that keeps the user's types, as work_types.rs does. */
function mockBackend(own: WorkType[] = [], problem: string | null = null) {
  mockInvoke({
    agent_session_work_types: () => ({ types: [GENERAL_WORK_TYPE, SMALL, ...own], problem }),
    agent_session_save_work_type: (args: InvokeArgs) => {
      const sent = (args as { workType: WorkType }).workType;
      const saved = { ...sent, id: sent.id || "new-id" };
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
  beforeEach(() => resetInvokeMock());

  it("shows a built-in type read-only and duplicates it", async () => {
    mockBackend();
    render(<WorkTypes />);
    fireEvent.click(await screen.findByRole("button", { name: "Small task" }));
    expect(screen.getByLabelText("Name")).toHaveAttribute("readonly");
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Duplicate" }));
    await waitFor(() => expect(screen.getByLabelText("Name")).toHaveValue("Small task copy"));
    expect(saves()).toEqual([{ ...SMALL, id: "", name: "Small task copy", builtIn: false }]);
    expect(screen.getByLabelText("Name")).not.toHaveAttribute("readonly");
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
  });
});
