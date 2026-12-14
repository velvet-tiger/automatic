/**
 * TerminalView with a stand-in xterm: the exit line, focus only on request,
 * blur when hidden, fit when shown, typed input, and theme changes.
 */
import { describe, it, expect, beforeEach, afterEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { render, waitFor } from "@testing-library/react";
import type { ComponentProps } from "react";
import { TerminalProvider } from "./TerminalContext";
import TerminalView from "./TerminalView";

/** Every stand-in terminal made, newest last. */
const made = vi.hoisted(() => [] as FakeTerminalShape[]);
const fits = vi.hoisted(() => ({ count: 0 }));

interface FakeTerminalShape {
  written: string[];
  focus: ReturnType<typeof vi.fn>;
  blur: ReturnType<typeof vi.fn>;
  options: { theme?: unknown; fontFamily?: string };
  themeSets: number;
  type: (data: string) => void;
}

vi.mock("@xterm/xterm", () => {
  class FakeTerminal {
    written: string[] = [];
    focus = vi.fn();
    blur = vi.fn();
    themeSets = 0;
    private dataHandler: (data: string) => void = () => {};
    options: { theme?: unknown; fontFamily?: string };
    constructor(options: { theme?: unknown; fontFamily?: string }) {
      const self = this;
      const state = { ...options };
      this.options = {
        get theme() {
          return state.theme;
        },
        set theme(value: unknown) {
          self.themeSets += 1;
          state.theme = value;
        },
        get fontFamily() {
          return state.fontFamily;
        },
        set fontFamily(value: string | undefined) {
          state.fontFamily = value;
        },
      };
      made.push(this);
    }
    loadAddon() {}
    open() {}
    attachCustomKeyEventHandler() {}
    onData(handler: (data: string) => void) {
      this.dataHandler = handler;
      return { dispose() {} };
    }
    onResize() {
      return { dispose() {} };
    }
    write(data: string) {
      this.written.push(data);
    }
    dispose() {}
    type(data: string) {
      this.dataHandler(data);
    }
  }
  return { Terminal: FakeTerminal };
});

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    fit() {
      fits.count += 1;
    }
  },
}));

type ViewProps = ComponentProps<typeof TerminalView>;

function renderView(props: Partial<ViewProps> = {}) {
  const all: ViewProps = { terminalId: "term-1", visible: true, focusNonce: null, exit: null, ...props };
  const result = render(
    <TerminalProvider defaultFolder={async () => null}>
      <TerminalView {...all} />
    </TerminalProvider>,
  );
  const rerender = (next: Partial<ViewProps>) =>
    result.rerender(
      <TerminalProvider defaultFolder={async () => null}>
        <TerminalView {...all} {...next} />
      </TerminalProvider>,
    );
  return { ...result, rerender };
}

function latest(): FakeTerminalShape {
  const term = made[made.length - 1];
  if (!term) throw new Error("no terminal was made");
  return term;
}

describe("TerminalView", () => {
  const height = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientHeight");

  beforeEach(() => {
    made.length = 0;
    fits.count = 0;
    resetInvokeMock();
    mockInvoke({ terminal_list: [] });
    // happy-dom lays nothing out, so give every element a height.
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 200 });
    globalThis.ResizeObserver = class {
      observe() {}
      disconnect() {}
      unobserve() {}
    };
  });

  afterEach(() => {
    if (height) Object.defineProperty(HTMLElement.prototype, "clientHeight", height);
  });

  it("writes the command's exit status once", () => {
    const { rerender } = renderView({ isCommand: true });
    const exit = { exitCode: 2, signal: null };
    rerender({ isCommand: true, exit });
    rerender({ isCommand: true, exit, visible: true });
    const lines = latest().written.filter((line) => line.includes("exited"));
    expect(lines).toHaveLength(1);
    expect(lines[0]).toContain("Command exited with status 2.");
  });

  it("focuses only on a request, once per request", () => {
    const { rerender } = renderView();
    expect(latest().focus).not.toHaveBeenCalled();
    rerender({ focusNonce: 1 });
    expect(latest().focus).toHaveBeenCalledTimes(1);
    // Hiding and showing again does not repeat an old request.
    rerender({ focusNonce: 1, visible: false });
    rerender({ focusNonce: 1, visible: true });
    expect(latest().focus).toHaveBeenCalledTimes(1);
    rerender({ focusNonce: 2, visible: true });
    expect(latest().focus).toHaveBeenCalledTimes(2);
  });

  it("gives up the keyboard when hidden", () => {
    const { rerender } = renderView();
    rerender({ visible: false });
    expect(latest().blur).toHaveBeenCalled();
  });

  it("measures itself again when shown", () => {
    const { rerender } = renderView({ visible: false });
    const before = fits.count;
    rerender({ visible: true });
    expect(fits.count).toBeGreaterThan(before);
  });

  it("sends typed input to its terminal", async () => {
    renderView();
    latest().type("ls\r");
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("terminal_write", { id: "term-1", data: "ls\r" }));
  });

  it("follows theme changes", async () => {
    renderView();
    const before = latest().themeSets;
    document.documentElement.setAttribute("data-theme", "light");
    await waitFor(() => expect(latest().themeSets).toBeGreaterThan(before));
    document.documentElement.removeAttribute("data-theme");
  });
});
