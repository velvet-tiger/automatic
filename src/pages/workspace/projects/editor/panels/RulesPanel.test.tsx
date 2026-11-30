/**
 * A global rule row in a project's Rules tab expands in place to show the
 * rule's content, read lazily with `read_rule`, and links to the rule in the
 * Rules library.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../../../../test/tauriMock";
import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { RulesPanel } from "./RulesPanel";
import type { ProfileLockMap, Project } from "../../types";

const noLocks: ProfileLockMap = {
  skills: {},
  mcp_servers: {},
  providers: {},
  agents: {},
  user_agents: {},
  user_commands: {},
  hooks: {},
  rules: {},
  contexts: {},
};

function project(): Project {
  return {
    name: "demo",
    id: "p-1",
    description: "",
    directory: "/tmp/demo",
    skills: [],
    mcp_servers: [],
    providers: [],
    agents: [],
    created_at: "",
    updated_at: "",
    file_rules: { _project: ["style-guide"] },
  } as Project;
}

function renderPanel(overrides: { onNavigateToRule?: (id: string) => void; setProject?: (p: Project) => void } = {}) {
  const setProject = overrides.setProject ?? vi.fn();
  render(
    <RulesPanel
      project={project()}
      setProject={setProject}
      setDirty={vi.fn()}
      dirty={false}
      pluginLockedRules={[]}
      profileLocks={noLocks}
      availableRules={[
        { id: "automatic-service", name: "Automatic service" },
        { id: "style-guide", name: "Style guide" },
      ]}
      customRuleEditingIdx={null}
      setCustomRuleEditingIdx={vi.fn()}
      customRuleEditName=""
      setCustomRuleEditName={vi.fn()}
      customRuleEditContent=""
      setCustomRuleEditContent={vi.fn()}
      globalRuleSearch=""
      setGlobalRuleSearch={vi.fn()}
      globalRuleAdding={false}
      setGlobalRuleAdding={vi.fn()}
      globalRuleContentCache={{}}
      syncStatus={null}
      handleSave={vi.fn()}
      onPromoteCustomRule={vi.fn()}
      onNavigateToRule={overrides.onNavigateToRule}
    />,
  );
  return { setProject };
}

const readRuleCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "read_rule");

describe("RulesPanel global rule preview", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      read_rule: (args: Record<string, unknown> | undefined) =>
        JSON.stringify({ name: "Style guide", content: `# Heading for ${String(args?.machineName)}\n\nUse short sentences.` }),
    });
  });

  it("reads nothing until a rule is expanded", () => {
    renderPanel();
    expect(readRuleCalls()).toHaveLength(0);
    expect(screen.getByRole("button", { name: "Show Style guide" })).toHaveAttribute("aria-expanded", "false");
  });

  it("expands to show the rule content and collapses on a second click", async () => {
    renderPanel();

    fireEvent.click(screen.getByRole("button", { name: "Show Style guide" }));
    expect(await screen.findByText("Use short sentences.")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Heading for style-guide" })).toBeInTheDocument();
    expect(readRuleCalls()).toEqual([["read_rule", { machineName: "style-guide" }]]);

    const toggle = screen.getByRole("button", { name: "Hide Style guide" });
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(toggle);
    expect(screen.queryByText("Use short sentences.")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show Style guide" })).toHaveAttribute("aria-expanded", "false");
  });

  it("shows a loading state while the rule is read", async () => {
    let resolveRead: (value: string) => void = () => {};
    invokeMock.mockImplementation((cmd: string) =>
      cmd === "read_rule"
        ? new Promise<string>((resolve) => { resolveRead = resolve; })
        : Promise.resolve(undefined),
    );
    renderPanel();

    fireEvent.click(screen.getByRole("button", { name: "Show Style guide" }));
    expect(screen.getByText("Loading…")).toBeInTheDocument();

    resolveRead(JSON.stringify({ name: "Style guide", content: "Loaded body" }));
    expect(await screen.findByText("Loaded body")).toBeInTheDocument();
    expect(screen.queryByText("Loading…")).not.toBeInTheDocument();
  });

  it("opens the rule in the library from the expanded row", async () => {
    const onNavigateToRule = vi.fn();
    renderPanel({ onNavigateToRule });

    fireEvent.click(screen.getByRole("button", { name: "Show Style guide" }));
    fireEvent.click(await screen.findByRole("button", { name: "Open in Library" }));
    expect(onNavigateToRule).toHaveBeenCalledWith("style-guide");
  });

  it("hides the library link when no navigation is available", async () => {
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "Show Style guide" }));
    await screen.findByText("Use short sentences.");
    expect(screen.queryByRole("button", { name: "Open in Library" })).not.toBeInTheDocument();
  });

  it("shows a clear error when the rule cannot be read", async () => {
    invokeMock.mockImplementation((cmd: string) =>
      cmd === "read_rule" ? Promise.reject("Rule 'style-guide' not found") : Promise.resolve(undefined),
    );
    renderPanel({ onNavigateToRule: vi.fn() });

    fireEvent.click(screen.getByRole("button", { name: "Show Style guide" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Could not read this rule: Rule 'style-guide' not found");
    expect(screen.queryByText("Loading…")).not.toBeInTheDocument();
  });

  it("keeps the remove action separate from the expand toggle", async () => {
    const { setProject } = renderPanel();

    fireEvent.click(screen.getByTitle("Remove"));
    expect(setProject).toHaveBeenCalledTimes(1);
    expect(readRuleCalls()).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Show Style guide" }));
    await waitFor(() => expect(readRuleCalls()).toHaveLength(1));
    expect(setProject).toHaveBeenCalledTimes(1);
  });
});
