/**
 * The library drawers keep the same actions, values and guards in both looks.
 */
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setUi2 } from "../../lib/ui2";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import Commands from "./Commands";
import Hooks from "./Hooks";
import Profiles from "./Profiles";
import Subagents from "./Subagents";

const SCAN = { scanned_at: "2026-01-01T00:00:00Z", blocked: false, findings: [] };
const HOOK = { name: "Guard", agent: "claude", event: "PreToolUse", handler: { kind: "command", command: "echo hi" } };
const AGENT = "---\nname: reviewer\ndescription: Reviews changes.\nmodel: sonnet\n---\nReview the code.";
const PROFILE = {
  name: "baseline", description: "", skills: [], mcp_servers: [], rules: [], agents: [],
  user_agents: [], user_commands: [], hooks: [], contexts: [],
};

function routes() {
  return {
    get_user_commands: [{ id: "deploy", description: "Ship it" }],
    read_user_command: "---\ndescription: Ship it\n---\nDeploy.",
    scan_asset_content: SCAN,
    get_hooks: [{ id: "guard", name: "Guard", agent: "claude", event: "PreToolUse" }],
    read_hook: JSON.stringify(HOOK),
    list_agents: [{ id: "claude", label: "Claude Code", capabilities: { hooks: true }, hook_events: ["PreToolUse", "PostToolUse"] }],
    save_hook: null,
    get_subagents: [{ id: "reviewer", name: "Reviewer", source: "local" }],
    read_subagent: JSON.stringify({ name: "Reviewer", content: AGENT }),
    get_projects_referencing_subagent: [],
    save_subagent: null,
    get_project_profiles: ["baseline"],
    read_project_profile: JSON.stringify(PROFILE),
    get_projects_referencing_profile: [],
    get_groups_referencing_profile: [],
    get_rules: [{ id: "style", name: "Style" }],
    get_skills: [],
    list_contexts: [],
    list_mcp_server_configs: [],
    get_recently_added_items: [],
    get_project_summaries: [],
  };
}

/** Picks `option` from a control named `label`, in whichever look is on. */
function choose(label: string, option: { value: string; name: string }) {
  const control = screen.getByLabelText(label);
  if (control.tagName === "SELECT") {
    fireEvent.change(control, { target: { value: option.value } });
    return;
  }
  fireEvent.click(control);
  fireEvent.click(screen.getByRole("option", { name: option.name }));
}

describe.each([
  ["old look", false],
  ["UI 2.0", true],
])("library drawers in the %s", (_name, ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    setUi2(ui2);
    mockInvoke(routes());
  });
  afterEach(() => act(() => setUi2(false)));

  it("has the command drawer's view and edit actions", async () => {
    render(<Commands />);
    fireEvent.click(await screen.findByText("/deploy"));
    const drawer = await screen.findByRole("dialog");
    expect(within(drawer).getByRole("button", { name: "Close" })).toBeInTheDocument();
    fireEvent.click(within(drawer).getByRole("button", { name: "Edit" }));
    expect(within(drawer).getByRole("button", { name: "Save" })).toBeInTheDocument();

    // Escape must not throw away an open edit.
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    fireEvent.click(within(drawer).getByRole("button", { name: "Cancel" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("saves the hook event picked from the list", async () => {
    render(<Hooks />);
    fireEvent.click(await screen.findByText("Guard"));
    fireEvent.click(await screen.findByRole("button", { name: "Edit" }));
    choose("Event", { value: "PostToolUse", name: "PostToolUse" });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(invokeMock.mock.calls.some(([c]) => c === "save_hook")).toBe(true));
    const [, args] = invokeMock.mock.calls.find(([c]) => c === "save_hook")!;
    expect(JSON.stringify(args)).toContain("PostToolUse");
  });

  it("saves the sub-agent model picked from the list", async () => {
    render(<Subagents />);
    fireEvent.click(await screen.findByText("Reviewer"));
    fireEvent.click(await screen.findByRole("button", { name: "Edit" }));
    choose("Model", { value: "opus", name: "Opus" });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(invokeMock.mock.calls.some(([c]) => c === "save_subagent")).toBe(true));
    const [, args] = invokeMock.mock.calls.find(([c]) => c === "save_subagent")!;
    expect(JSON.stringify(args)).toContain("model: opus");
  });

  it("keeps an unsaved profile edit when the look changes", async () => {
    render(<Profiles />);
    fireEvent.click(await screen.findByText("baseline"));
    fireEvent.click(await screen.findByRole("button", { name: /Style/ }));
    expect(await screen.findByRole("button", { name: "Save" })).toBeInTheDocument();
    act(() => setUi2(!ui2));
    expect(screen.getByRole("button", { name: "Save" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Attach to project/ })).toBeInTheDocument();
  });

  it("draws one filled action in the profile header once it has changes", async () => {
    render(<Profiles />);
    fireEvent.click(await screen.findByText("baseline"));
    const attach = await screen.findByRole("button", { name: /Attach to project/ });
    expect(attach).toHaveClass("bg-brand");
    fireEvent.click(await screen.findByRole("button", { name: /Style/ }));
    expect(await screen.findByRole("button", { name: "Save" })).toHaveClass("bg-brand");
    expect(screen.getByRole("button", { name: /Attach to project/ }).classList.contains("bg-brand")).toBe(!ui2);
  });
});
