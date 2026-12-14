/**
 * Where the terminal panel docks. The panel is replaced by a stand-in that
 * counts its mounts, so a test can see it moves without remounting.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { TerminalDock, TerminalDockProvider } from "./TerminalDock";

const mounts = vi.hoisted(() => ({ count: 0 }));

vi.mock("./TerminalPanel", async () => {
  const { useEffect } = await import("react");
  function Panel() {
    useEffect(() => {
      mounts.count += 1;
    }, []);
    return <section aria-label="Terminal" />;
  }
  return { default: Panel };
});

function panel(): HTMLElement {
  const section = document.querySelector<HTMLElement>('section[aria-label="Terminal"]');
  if (!section) throw new Error("the terminal panel is not rendered");
  return section;
}

/** The app shape: a main dock, and a chat pane dock while Sessions shows. */
function Screens() {
  const [sessions, setSessions] = useState(true);
  return (
    <TerminalDockProvider>
      <button onClick={() => setSessions((s) => !s)}>switch</button>
      <main data-testid="main">
        {sessions && (
          <div data-testid="chat-pane">
            <TerminalDock kind="pane" />
          </div>
        )}
        <TerminalDock kind="main" />
      </main>
    </TerminalDockProvider>
  );
}

beforeEach(() => {
  mounts.count = 0;
});

describe("TerminalDock", () => {
  it("shows the panel under the chat pane while Sessions shows, and under main otherwise", () => {
    render(<Screens />);
    expect(screen.getByTestId("chat-pane").contains(panel())).toBe(true);

    fireEvent.click(screen.getByText("switch"));
    expect(screen.queryByTestId("chat-pane")).toBeNull();
    expect(panel().closest('[data-terminal-dock="main"]')).not.toBeNull();

    fireEvent.click(screen.getByText("switch"));
    expect(screen.getByTestId("chat-pane").contains(panel())).toBe(true);
  });

  it("moves the panel between docks without remounting it, so shells keep their screens", () => {
    render(<Screens />);
    fireEvent.click(screen.getByText("switch"));
    fireEvent.click(screen.getByText("switch"));
    expect(mounts.count).toBe(1);
  });

  it("keeps the panel off the page when no dock is on screen", () => {
    render(
      <TerminalDockProvider>
        <p>no dock</p>
      </TerminalDockProvider>,
    );
    expect(document.querySelector('section[aria-label="Terminal"]')).toBeNull();
    expect(mounts.count).toBe(1);
  });
});
