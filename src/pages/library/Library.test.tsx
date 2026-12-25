import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { setUi2 } from "../../lib/ui2";
import Library from "./Library";

const ROUTES = {
  get_templates: ["a", "b"],
  get_project_profiles: [],
  list_contexts: [],
  get_instructions: [],
  get_rules: [],
  get_subagents: [],
  get_user_commands: [],
  get_hooks: [],
  get_skills: ["a", "b", "c"],
  list_mcp_server_configs: [],
  list_agents_with_projects: "[]",
  list_tools: () => {
    throw new Error("no tools");
  },
};

beforeEach(() => mockInvoke(ROUTES));

afterEach(() => {
  act(() => setUi2(false));
  resetInvokeMock();
  localStorage.clear();
});

const section = (title: string) => screen.getByRole("heading", { name: title, level: 2 }).closest("section")!;

describe("Library overview in UI 2.0", () => {
  beforeEach(() => setUi2(true));

  it("lists every section under one of three groups", async () => {
    render(<Library onNavigate={() => {}} />);
    await screen.findByText("3");
    const names = (title: string) =>
      within(section(title)).getAllByRole("button").map((b) => b.querySelector("span")?.textContent);
    expect(names("Set up projects")).toEqual(["Templates", "Profiles", "Contexts"]);
    expect(names("Guide agents")).toEqual(["Instructions", "Rules", "Sub-Agents", "Commands", "Hooks", "Skills"]);
    expect(names("Connect")).toEqual(["Integrations", "MCP Servers", "Providers", "Tools"]);
  });

  it("shows a section's count, and none when it could not be read", async () => {
    render(<Library onNavigate={() => {}} />);
    expect(await screen.findByRole("button", { name: /^Templates.*2$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Skills.*3$/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Tools/ }).textContent).not.toMatch(/\d/);
  });

  it("opens the section of the row that was clicked", async () => {
    const onNavigate = vi.fn();
    render(<Library onNavigate={onNavigate} />);
    await screen.findByText("3");
    fireEvent.click(screen.getByRole("button", { name: /^Sub-Agents/ }));
    fireEvent.click(screen.getByRole("button", { name: /^Providers/ }));
    expect(onNavigate.mock.calls).toEqual([["subagents"], ["providers"]]);
  });
});

it("keeps the card layout while UI 2.0 is off", async () => {
  render(<Library onNavigate={() => {}} />);
  expect(await screen.findByText("templates saved")).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Set up projects" })).toBeNull();
});
