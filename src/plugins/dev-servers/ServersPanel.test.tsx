import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import ServersPanel from "./ServersPanel";
import type { LogLine, PackageManager, ServerConfig } from "./types";

const CONFIG: ServerConfig = {
  id: "s1",
  name: "",
  package_manager: "pnpm",
  script: "dev",
  subdirectory: "apps/web",
  port: null,
  created_at: "2026-12-01T00:00:00Z",
};

/** Show the panel with one server, its log open, holding `log`. */
async function renderOpenLog(log: LogLine[], onSendToAgent?: (message: string) => void) {
  mockInvoke({ list_dev_server_configs: [CONFIG], list_dev_server_statuses: [], get_dev_server_log: log });
  render(<ServersPanel projectKey="key-a" projectDirectory="/work/a" onSendToAgent={onSendToAgent} />);
  fireEvent.click(await screen.findByRole("button", { name: "Expand log" }));
}

describe("ServersPanel Send to agent", () => {
  afterEach(() => resetInvokeMock());

  it("hands over the log with its command and folder", async () => {
    const send = vi.fn();
    await renderOpenLog(
      [
        { stream: "stdout", text: "starting" },
        { stream: "stderr", text: "Command failed with exit code 1." },
      ],
      send,
    );
    const button = screen.getByRole("button", { name: "Send to agent" });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith(
      "Output from this command, run in /work/a/apps/web:\npnpm run dev\n\n```text\nstarting\nCommand failed with exit code 1.\n```",
    );
  });

  it("is disabled while the log is empty", async () => {
    await renderOpenLog([], vi.fn());
    expect(await screen.findByText("No output captured yet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Send to agent" })).toBeDisabled();
  });

  it("is hidden when the project cannot take a session", async () => {
    await renderOpenLog([{ stream: "stdout", text: "starting" }]);
    expect(screen.getByRole("button", { name: "Copy output" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send to agent" })).toBeNull();
  });
});

describe("ServersPanel log selection", () => {
  afterEach(() => {
    window.getSelection()?.removeAllRanges();
    vi.useRealTimers();
    resetInvokeMock();
  });

  it("holds new output while log text is selected, then shows it", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const log: LogLine[] = [{ stream: "stdout", text: "starting" }];
    await renderOpenLog(log);
    const line = await screen.findByText("starting");
    expect(line.closest(".select-text")).not.toBeNull();

    window.getSelection()?.selectAllChildren(line);
    mockInvoke({
      list_dev_server_configs: [CONFIG],
      list_dev_server_statuses: [],
      get_dev_server_log: [...log, { stream: "stdout", text: "ready" }],
    });
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(screen.queryByText("ready")).toBeNull();

    window.getSelection()?.removeAllRanges();
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(screen.getByText("ready")).toBeInTheDocument();
  });
});

/** The suggestions each runner would find, named after the runner. */
const suggestionsByRunner: InvokeRoute = (args: InvokeArgs) => [{ name: `${args?.packageManager}-one`, command: "x" }];

function mockPanel(configs: ServerConfig[], routes: Record<string, InvokeRoute> = {}) {
  mockInvoke({
    list_dev_server_configs: configs,
    list_dev_server_statuses: [],
    list_dev_server_scripts: suggestionsByRunner,
    ...routes,
  });
  render(<ServersPanel projectKey="key-a" projectDirectory="/work/a" />);
}

const runner = () => screen.getByRole("button", { name: "Run with" });

function pickRunner(label: string) {
  fireEvent.click(runner());
  fireEvent.click(screen.getByRole("option", { name: label }));
}

const callsTo = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args);

describe("ServersPanel form", () => {
  afterEach(() => resetInvokeMock());

  it("keeps the saved runner when a server is edited", async () => {
    mockPanel([CONFIG], { detect_dev_server_package_manager: "make" });
    fireEvent.click(await screen.findByRole("button", { name: "Edit server" }));
    expect(await screen.findByRole("button", { name: "pnpm-one" })).toBeInTheDocument();
    fireEvent.blur(screen.getByPlaceholderText("apps/web"));
    await waitFor(() => expect(callsTo("list_dev_server_scripts")).toHaveLength(2));
    expect(runner()).toHaveTextContent("pnpm");

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsTo("save_dev_server_config")).toHaveLength(1));
    expect(callsTo("save_dev_server_config")[0].config.package_manager).toBe("pnpm");
    expect(callsTo("detect_dev_server_package_manager")).toHaveLength(0);
  });

  it("detects the runner of a new server and names the field after it", async () => {
    mockPanel([CONFIG], { detect_dev_server_package_manager: "make" });
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    fireEvent.click(await screen.findByRole("button", { name: "make-one" }));
    expect(runner()).toHaveTextContent("make");
    expect(screen.getByText("Target")).toBeInTheDocument();
    expect(screen.getByPlaceholderText("make make-one")).toBeInTheDocument();
  });

  it("keeps a runner picked before detection answers", async () => {
    let answer: (pm: PackageManager) => void = () => {};
    mockPanel([CONFIG], {
      detect_dev_server_package_manager: () => new Promise<PackageManager>((resolve) => (answer = resolve)),
    });
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    pickRunner("cargo");
    expect(await screen.findByRole("button", { name: "cargo-one" })).toBeInTheDocument();
    await act(async () => answer("pnpm"));

    expect(runner()).toHaveTextContent("cargo");
    expect(screen.queryByRole("button", { name: "pnpm-one" })).toBeNull();
    // Leaving the subdirectory field must not detect again either.
    fireEvent.change(screen.getByPlaceholderText("apps/web"), { target: { value: "crates/api" } });
    fireEvent.blur(screen.getByPlaceholderText("apps/web"));
    await waitFor(() =>
      expect(callsTo("list_dev_server_scripts").pop()).toEqual({
        projectDir: "/work/a",
        subdirectory: "crates/api",
        packageManager: "cargo",
      }),
    );
    expect(callsTo("detect_dev_server_package_manager")).toHaveLength(1);
  });

  it("keeps the runner already shown when the user picks it before detection answers", async () => {
    let answer: (pm: PackageManager) => void = () => {};
    mockPanel([CONFIG], {
      detect_dev_server_package_manager: () => new Promise<PackageManager>((resolve) => (answer = resolve)),
    });
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    pickRunner("npm");
    await act(async () => answer("pnpm"));
    expect(runner()).toHaveTextContent(/^npm$/);
    expect(await screen.findByRole("button", { name: "npm-one" })).toBeInTheDocument();

    fireEvent.blur(screen.getByPlaceholderText("apps/web"));
    await waitFor(() => expect(callsTo("list_dev_server_scripts")).toHaveLength(2));
    expect(callsTo("detect_dev_server_package_manager")).toHaveLength(1);
  });

  it("does not carry a suggestion into a custom command", async () => {
    mockPanel([CONFIG], { detect_dev_server_package_manager: "make" });
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    fireEvent.click(await screen.findByRole("button", { name: "make-one" }));
    // Going through another runner must not lose track of where it came from.
    pickRunner("just");
    expect(screen.getByDisplayValue("make-one")).toBeInTheDocument();
    pickRunner("Custom command");
    expect(screen.queryByDisplayValue("make-one")).toBeNull();
  });

  it("does not carry a saved script into a custom command", async () => {
    mockPanel([CONFIG]);
    fireEvent.click(await screen.findByRole("button", { name: "Edit server" }));
    expect(screen.getByDisplayValue("dev")).toBeInTheDocument();
    pickRunner("Custom command");
    expect(screen.queryByDisplayValue("dev")).toBeNull();
  });

  it("keeps typed text on a switch to a custom command", async () => {
    mockPanel([CONFIG]);
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    fireEvent.change(screen.getByPlaceholderText("dev"), { target: { value: "npm start" } });
    pickRunner("Custom command");
    expect(screen.getByDisplayValue("npm start")).toBeInTheDocument();
  });

  it("shows the suggestions of the current runner, not of a slower earlier one", async () => {
    let answerMake: (value: unknown) => void = () => {};
    mockPanel([CONFIG], {
      list_dev_server_scripts: (args: InvokeArgs) =>
        args?.packageManager === "make"
          ? new Promise((resolve) => (answerMake = resolve))
          : [{ name: `${args?.packageManager}-one`, command: "x" }],
    });
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    expect(await screen.findByRole("button", { name: "npm-one" })).toBeInTheDocument();
    pickRunner("make");
    expect(screen.queryByRole("button", { name: "npm-one" })).toBeNull();
    pickRunner("just");
    expect(await screen.findByRole("button", { name: "just-one" })).toBeInTheDocument();
    await act(async () => answerMake([{ name: "make-one", command: "x" }]));
    expect(screen.queryByRole("button", { name: "make-one" })).toBeNull();
    expect(screen.getByRole("button", { name: "just-one" })).toBeInTheDocument();
  });

  it("lists every runner with the custom command last, and works from the keyboard", async () => {
    mockPanel([CONFIG]);
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    fireEvent.keyDown(runner(), { key: "ArrowDown" });
    const options = screen.getAllByRole("option");
    expect(options).toHaveLength(13);
    const last = options[12]!;
    expect(last).toHaveTextContent("Custom command");
    expect(options[0]).toHaveFocus();
    fireEvent.keyDown(options[0]!, { key: "End" });
    expect(last).toHaveFocus();
    fireEvent.keyDown(last, { key: "Escape" });
    expect(screen.queryByRole("option")).toBeNull();
    expect(screen.getByText("New Server", { selector: "h3" })).toBeInTheDocument();
  });

  it("draws the runner list over the page, so the dialog cannot cut it off", async () => {
    mockPanel([CONFIG]);
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    fireEvent.click(runner());
    expect(screen.getByRole("listbox", { name: "Run with" }).parentElement!.style.position).toBe("fixed");
  });

  it("asks for the field by the runner's name for it", async () => {
    mockPanel([CONFIG]);
    fireEvent.click(await screen.findByRole("button", { name: "New Server" }));
    pickRunner("uv");
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Arguments are required.")).toBeInTheDocument();
    expect(callsTo("save_dev_server_config")).toHaveLength(0);
  });
});

describe("ServersPanel quick add", () => {
  afterEach(() => resetInvokeMock());

  it("adds a suggestion with the detected runner and names its file", async () => {
    mockPanel([], { detect_dev_server_package_manager: "make" });
    fireEvent.click(await screen.findByRole("button", { name: "make-one" }));
    expect(screen.getByText("Detected in the Makefile. Add as a server:")).toBeInTheDocument();
    await waitFor(() => expect(callsTo("save_dev_server_config")).toHaveLength(1));
    expect(callsTo("save_dev_server_config")[0].config).toMatchObject({
      name: "make-one",
      package_manager: "make",
      script: "make-one",
    });
  });

  it("offers nothing when no runner is detected", async () => {
    mockPanel([], { detect_dev_server_package_manager: null });
    expect(await screen.findByText("No servers configured")).toBeInTheDocument();
    await waitFor(() => expect(callsTo("detect_dev_server_package_manager")).toHaveLength(1));
    expect(callsTo("list_dev_server_scripts")).toHaveLength(0);
  });
});

describe("ServersPanel initial server", () => {
  const scrollIntoView = vi.fn();
  const original = Element.prototype.scrollIntoView;
  afterEach(() => {
    Element.prototype.scrollIntoView = original;
    resetInvokeMock();
  });

  it("expands and scrolls to the requested server once", async () => {
    Element.prototype.scrollIntoView = scrollIntoView;
    mockInvoke({
      list_dev_server_configs: [CONFIG, { ...CONFIG, id: "s2", name: "Docs" }],
      list_dev_server_statuses: [],
      get_dev_server_log: [],
    });
    const consumed = vi.fn();
    render(
      <ServersPanel projectKey="key-a" projectDirectory="/work/a" initialServerId="s2" onInitialServerConsumed={consumed} />,
    );
    expect(await screen.findByRole("button", { name: "Collapse log" })).toBeInTheDocument();
    expect(callsTo("get_dev_server_log")).toEqual([{ id: "s2" }]);
    expect(scrollIntoView.mock.contexts[0]).toHaveTextContent("Docs");
    expect(consumed).toHaveBeenCalled();
  });
});
