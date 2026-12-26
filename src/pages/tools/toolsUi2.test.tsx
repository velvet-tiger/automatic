/** The Tools list and the tool pages keep the same destinations, controls and values in both looks. */
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setUi2 } from "../../lib/ui2";
import { SERVER_SORT_STORAGE_KEY } from "../../plugins/dev-servers/sortServers";
import DevServersOverview from "../../plugins/dev-servers/DevServersOverview";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import TokenEstimator from "../utilities/TokenEstimator";
import ToolsHome from "./ToolsHome";

const { plugins, flags } = vi.hoisted(() => ({ plugins: new Set<string>(), flags: new Set<string>() }));
vi.mock("../../plugins/usePlugin", () => ({ usePlugin: (id: string) => plugins.has(id) }));
vi.mock("../../lib/flags", () => ({ flag: (name: string) => flags.has(name) }));

const TOOLS: [title: string, tab: string][] = [
  ["Usage", "usage"],
  ["Library Generator", "library-generator"],
  ["Token Estimator", "token-estimator"],
  ["Insights", "recommendations"],
  ["MCP Setup", "mcp-setup"],
];
const OPTIONAL: [title: string, tab: string][] = [
  ["Servers", "dev-servers"],
  ["Maildev", "maildev"],
  ["AI Playground", "ai-playground"],
];

describe.each([
  ["old look", false],
  ["UI 2.0", true],
])("Tools in the %s", (_name, ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    plugins.clear();
    flags.clear();
    setUi2(ui2);
  });
  afterEach(() => act(() => setUi2(false)));

  it("opens every tool from the list", () => {
    plugins.add("dev-servers").add("maildev");
    flags.add("ai_playground");
    const onNavigate = vi.fn();
    render(<ToolsHome onNavigate={onNavigate} />);
    const all = [...TOOLS, ...OPTIONAL];
    expect(screen.getAllByRole("button")).toHaveLength(all.length);
    for (const [title, tab] of all) {
      fireEvent.click(screen.getByText(title));
      expect(onNavigate).toHaveBeenLastCalledWith(tab);
    }
  });

  it("leaves out tools whose plugin or flag is off", () => {
    render(<ToolsHome onNavigate={() => {}} />);
    expect(screen.getAllByRole("button")).toHaveLength(TOOLS.length);
    for (const [title] of OPTIONAL) expect(screen.queryByText(title)).toBeNull();
  });

  it("remembers the order picked for servers", async () => {
    mockInvoke({ list_dev_server_statuses: [], get_project_summaries: [] });
    render(<DevServersOverview onNavigateToProject={() => {}} />);
    const sort = screen.getByLabelText("Sort servers");
    if (ui2) {
      fireEvent.click(sort);
      fireEvent.click(screen.getByRole("option", { name: "Active first" }));
    } else {
      fireEvent.change(sort, { target: { value: "active" } });
    }
    expect(localStorage.getItem(SERVER_SORT_STORAGE_KEY)).toBe("active");
    await waitFor(() => expect(screen.getByText("No servers configured yet")).toBeInTheDocument());
  });

  it("keeps the typed text when the look changes, and counts it", async () => {
    mockInvoke({ estimate_tokens: [] });
    render(<TokenEstimator />);
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "hello there" } });
    act(() => setUi2(!ui2));
    expect(screen.getByRole("textbox")).toHaveValue("hello there");
    fireEvent.click(screen.getByRole("button", { name: "Estimate tokens" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("estimate_tokens", { request: { text: "hello there", file_path: null } }),
    );
  });
});
