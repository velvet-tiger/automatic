/**
 * The session list column gives way to the right panel, so the chat pane
 * keeps its minimum, and gets its saved width back when the panel closes.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { RightPanelProvider, useRightPanel } from "../../../components/rightPanel/RightPanelContext";
import { SESSION_LIST_MIN } from "../../../lib/sessionColumns";
import { resetSessionColumnWidthsForTests, SESSION_COLUMNS_STORAGE_KEY } from "../../../lib/useSessionColumnWidths";
import SessionListLayout from "./SessionListLayout";

vi.mock("./SessionList", () => ({ default: () => null }));

function Toggle() {
  const { toggle } = useRightPanel();
  return <button onClick={toggle}>toggle panel</button>;
}

describe("SessionListLayout", () => {
  beforeEach(() => {
    localStorage.clear();
    resetSessionColumnWidthsForTests();
    localStorage.setItem(SESSION_COLUMNS_STORAGE_KEY, JSON.stringify({ projects: 240, sessions: 400 }));
  });

  it("narrows the list while the right panel is open, and keeps the saved width", () => {
    render(
      <RightPanelProvider>
        <Toggle />
        <SessionListLayout>
          <div />
        </SessionListLayout>
      </RightPanelProvider>,
    );
    const column = screen.getByTestId("session-list-column");
    expect(column.style.width).toBe("400px");

    // jsdom's window is 1024px wide, so the open panel leaves no room beyond the list's minimum.
    fireEvent.click(screen.getByRole("button", { name: "toggle panel" }));
    expect(column.style.width).toBe(`${SESSION_LIST_MIN}px`);

    fireEvent.click(screen.getByRole("button", { name: "toggle panel" }));
    expect(column.style.width).toBe("400px");
    expect(JSON.parse(localStorage.getItem(SESSION_COLUMNS_STORAGE_KEY) ?? "{}")).toEqual({ projects: 240, sessions: 400 });
  });
});
