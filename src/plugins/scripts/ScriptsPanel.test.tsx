// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ask } from "@tauri-apps/plugin-dialog";
import type { ScriptEntry, ScriptList } from "./types";

const runScript = vi.hoisted(() => vi.fn<(command: { folder: string; command: string }) => Promise<string | null>>());
vi.mock("../../components/terminal/TerminalContext", () => ({ useTerminal: () => ({ runScript }) }));

import ScriptsPanel from "./ScriptsPanel";

const SAVED: ScriptEntry = {
  origin: "saved",
  id: "s1",
  name: "Web tests",
  command: "npm test -- --watch",
  detail: null,
  file: null,
  subdirectory: "apps/web",
  folder: "/work/a/apps/web",
};
const found = (name: string, file: string, command: string, detail: string | null = null): ScriptEntry => ({
  origin: "found",
  id: null,
  name,
  command,
  detail,
  file,
  subdirectory: "",
  folder: "/work/a",
});
const DEV = found("dev", "package.json", "npm run dev", "vite");
const CHECK = found("check", "Makefile", "make check");
const LIST: ScriptList = { scripts: [SAVED, DEV, CHECK], hidden: [found("clean", "Makefile", "make clean")], problems: [] };

function show(list: InvokeRoute = LIST, routes: Record<string, InvokeRoute> = {}) {
  mockInvoke({ list_project_scripts: list, check_project_script_folder: null, ...routes });
  render(<ScriptsPanel projectKey="key-a" />);
}

const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args);

describe("ScriptsPanel", () => {
  beforeEach(() => {
    resetInvokeMock();
    runScript.mockReset().mockResolvedValue(null);
    vi.mocked(ask).mockClear().mockResolvedValue(true);
  });

  it("lists saved scripts and the ones each file defines, without setup", async () => {
    show();
    expect(await screen.findByRole("region", { name: "Saved" })).toHaveTextContent("Web testsnpm test -- --watch in apps/web");
    expect(screen.getByRole("region", { name: "package.json" })).toHaveTextContent("npm run dev");
    expect(screen.getByRole("region", { name: "Makefile" })).toHaveTextContent("make check");
    expect(calls("list_project_scripts")).toEqual([{ project: "key-a", folder: null }]);
  });

  it("runs exactly the command shown, in its folder", async () => {
    show();
    fireEvent.click(await screen.findByRole("button", { name: "Run Web tests" }));
    fireEvent.click(screen.getByRole("button", { name: "Run check" }));
    await waitFor(() => expect(runScript).toHaveBeenCalledTimes(2));
    expect(runScript).toHaveBeenCalledWith({ folder: "/work/a/apps/web", command: "npm test -- --watch" });
    expect(runScript).toHaveBeenCalledWith({ folder: "/work/a", command: "make check" });
    expect(calls("check_project_script_folder")).toEqual([{ project: "key-a", folder: null, subdirectory: "apps/web" }]);
  });

  it("does not run a script whose folder now leads out of the project", async () => {
    show(LIST, { check_project_script_folder: () => Promise.reject("The folder must be inside the project.") });
    fireEvent.click(await screen.findByRole("button", { name: "Run Web tests" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not run Web tests: The folder must be inside the project.");
    expect(runScript).not.toHaveBeenCalled();
  });

  it("runs a script once on a double click, and again later", async () => {
    show();
    const run = await screen.findByRole("button", { name: "Run check" });
    fireEvent.click(run);
    fireEvent.click(run);
    expect(runScript).toHaveBeenCalledTimes(1);
    await waitFor(
      () => {
        fireEvent.click(run);
        expect(runScript).toHaveBeenCalledTimes(2);
      },
      { timeout: 2000 },
    );
  });

  it("keeps the reason on screen when a script that fails is double clicked", async () => {
    runScript.mockResolvedValue("it is not a folder.");
    show();
    const run = await screen.findByRole("button", { name: "Run check" });
    fireEvent.click(run);
    await screen.findByRole("alert");
    await act(async () => void fireEvent.click(run));
    expect(runScript).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("alert")).toHaveTextContent("Could not run check: it is not a folder.");
  });

  it("puts the focus on the heading when saving a copy takes the found row away", async () => {
    let scripts = [DEV];
    show(() => ({ scripts, hidden: [], problems: [] }), { save_project_script: null });
    fireEvent.click(await screen.findByRole("button", { name: "Customise dev" }));
    scripts = [{ ...SAVED, name: "dev", command: "npm run dev" }];
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Customise dev" })).toBeNull());
    await waitFor(() => expect(screen.getByRole("heading", { name: "Scripts" })).toHaveFocus());
  });

  it("shows what a found script runs", async () => {
    show();
    expect(await screen.findByRole("region", { name: "package.json" })).toHaveTextContent("Runs vite");
  });

  it("keeps the keyboard in the form, and gives it back on Escape", async () => {
    show();
    const opener = await screen.findByRole("button", { name: "Edit Web tests" });
    fireEvent.click(opener);
    const form = within(screen.getByRole("dialog", { name: "Edit Script" }));
    const [first, last] = [form.getByLabelText("Command"), form.getByRole("button", { name: "Save" })];
    // Every Tab is handled, since the macOS web view would skip the buttons.
    form.getByLabelText("Folder (optional)").focus();
    fireEvent.keyDown(form.getByLabelText("Folder (optional)"), { key: "Tab" });
    expect(form.getByRole("button", { name: "Cancel" })).toHaveFocus();
    fireEvent.keyDown(form.getByRole("button", { name: "Cancel" }), { key: "Tab" });
    expect(last).toHaveFocus();
    fireEvent.keyDown(last, { key: "Tab" });
    expect(first).toHaveFocus();
    fireEvent.keyDown(first, { key: "Tab", shiftKey: true });
    expect(last).toHaveFocus();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(opener).toHaveFocus();
  });

  it("moves the focus to a row that stays, or the heading, when a row goes", async () => {
    const [A, B] = [found("a", "Makefile", "make a"), found("b", "Makefile", "make b")];
    let scripts = [A, B];
    show(() => ({ scripts, hidden: [], problems: [] }));
    const hide = async (name: string, left: ScriptEntry[]) => {
      const button = await screen.findByRole("button", { name });
      scripts = left;
      button.focus();
      fireEvent.click(button);
      await waitFor(() => expect(screen.queryByRole("button", { name })).toBeNull());
    };
    await hide("Hide a", [B]);
    await waitFor(() => expect(screen.getByRole("button", { name: "Customise b" })).toHaveFocus());
    await hide("Hide b", []);
    await waitFor(() => expect(screen.getByRole("heading", { name: "Scripts" })).toHaveFocus());
  });

  it("says why a script did not start", async () => {
    runScript.mockResolvedValue("it is not a folder.");
    show();
    fireEvent.click(await screen.findByRole("button", { name: "Run check" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not run check: it is not a folder.");
  });

  it("adds a script", async () => {
    show();
    fireEvent.click(await screen.findByRole("button", { name: "New Script" }));
    const form = within(screen.getByRole("dialog", { name: "New Script" }));
    expect(form.getByRole("button", { name: "Save" })).toBeDisabled();
    fireEvent.change(form.getByLabelText("Command"), { target: { value: "make all" } });
    fireEvent.click(form.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(calls("save_project_script")).toEqual([
      { project: "key-a", script: { id: "", name: "", command: "make all", subdirectory: "" } },
    ]);
    expect(calls("list_project_scripts")).toHaveLength(2);
  });

  it("keeps the form open with the reason when a script is refused", async () => {
    show(LIST, { save_project_script: () => Promise.reject("The folder must be inside the project.") });
    fireEvent.click(await screen.findByRole("button", { name: "Edit Web tests" }));
    const form = within(screen.getByRole("dialog", { name: "Edit Script" }));
    fireEvent.change(form.getByLabelText("Folder (optional)"), { target: { value: "../x" } });
    fireEvent.click(form.getByRole("button", { name: "Save" }));
    expect(await form.findByRole("alert")).toHaveTextContent("The folder must be inside the project.");
    expect(calls("save_project_script")).toEqual([
      { project: "key-a", script: { id: "s1", name: "Web tests", command: "npm test -- --watch", subdirectory: "../x" } },
    ]);
    expect(form.getByRole("button", { name: "Save" })).toBeEnabled();
  });

  it("customises a found script as a new saved one", async () => {
    show();
    fireEvent.click(await screen.findByRole("button", { name: "Customise dev" }));
    const form = within(screen.getByRole("dialog", { name: "New Script" }));
    expect(form.getByLabelText("Command")).toHaveValue("npm run dev");
    fireEvent.click(form.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(calls("save_project_script")).toEqual([
        { project: "key-a", script: { id: "", name: "dev", command: "npm run dev", subdirectory: "" } },
      ]),
    );
  });

  it("hides a found script and shows a hidden one again", async () => {
    show();
    fireEvent.click(await screen.findByRole("button", { name: "Hide check" }));
    expect(screen.queryByText("clean")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Hidden (1)" }));
    fireEvent.click(screen.getByRole("button", { name: "Show clean" }));
    await waitFor(() =>
      expect(calls("set_project_script_hidden")).toEqual([
        { project: "key-a", command: "make check", hidden: true },
        { project: "key-a", command: "make clean", hidden: false },
      ]),
    );
  });

  it("deletes a saved script only after the user confirms", async () => {
    vi.mocked(ask).mockResolvedValueOnce(false);
    show();
    const remove = await screen.findByRole("button", { name: "Delete Web tests" });
    fireEvent.click(remove);
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
    expect(calls("delete_project_script")).toEqual([]);
    fireEvent.click(remove);
    await waitFor(() => expect(calls("delete_project_script")).toEqual([{ project: "key-a", id: "s1" }]));
  });

  it("shows a file that could not be read above the scripts that could", async () => {
    show({ scripts: [CHECK], hidden: [], problems: ["Invalid /work/a/package.json: expected a comma"] });
    expect(await screen.findByRole("alert")).toHaveTextContent("Invalid /work/a/package.json");
    expect(screen.getByRole("button", { name: "Run check" })).toBeInTheDocument();
  });

  it("explains an empty list, and shows a failed read", async () => {
    show({ scripts: [], hidden: [], problems: [] });
    expect(await screen.findByText("No scripts yet")).toBeInTheDocument();
    mockInvoke({ list_project_scripts: () => Promise.reject("The saved scripts cannot be read") });
    fireEvent(window, new Event("focus"));
    expect(await screen.findByRole("alert")).toHaveTextContent("The saved scripts cannot be read");
    mockInvoke({ list_project_scripts: LIST });
    fireEvent(window, new Event("focus"));
    expect(await screen.findByRole("button", { name: "Run check" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
