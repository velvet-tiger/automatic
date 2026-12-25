/** Settings in UI 2.0: a grouped one-line menu with the same pages, and lists that save the same values. */
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
// First, so its mocks are in place before the settings modules read the settings on load.
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { UpdateProvider } from "../contexts/UpdateContext";
import { TaskLogProvider } from "../contexts/TaskLogContext";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../lib/agentSessionsSetting";
import { setUi2 } from "../lib/ui2";
import SettingsAgents from "./settings/Agents";
import Settings from "./Settings";

// On, so the menu has the Account page. The page list reads the flag once, on load.
vi.mock("../lib/flags", () => ({ flag: (name: string) => name === "authentication" }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("0.0.0-test") }));
vi.mock("../components/terminal/TerminalContext", () => ({
  useTerminal: () => ({ runCommand: vi.fn(), tabs: [] }),
}));

const SETTINGS = { sync_mode: "symlink", analytics_enabled: true, default_agents: [] };

function renderSettings(page?: string) {
  render(
    <TaskLogProvider>
      <UpdateProvider>
        <Settings initialPage={page} />
      </UpdateProvider>
    </TaskLogProvider>,
  );
}

async function openWith(agentsOn: boolean, page?: string) {
  mockInvoke({ read_settings: { ...SETTINGS, agent_sessions_enabled: agentsOn }, list_agents: [], list_app_plugins: [] });
  await act(() => loadAgentSessionsEnabled());
  renderSettings(page);
  return screen.findByRole("navigation");
}

beforeEach(() => {
  resetInvokeMock();
  resetAgentSessionsEnabledForTests();
  localStorage.clear();
  setUi2(true);
});
afterEach(() => act(() => setUi2(false)));

describe("the Settings menu in UI 2.0", () => {
  it("lists every page once, under its group", async () => {
    const menu = await openWith(true);
    const groups = within(menu)
      .getAllByRole("region")
      .map((group) => [group.getAttribute("aria-label"), within(group).getAllByRole("button").map((b) => b.textContent)]);
    expect(groups).toEqual([
      ["General", ["Account", "Appearance", "App", "Plugins"]],
      ["Projects", ["Sync", "Providers"]],
      ["Agents", ["Agents", "Workspace", "Coding agents", "Work types"]],
      ["Help and tools", ["Command Line", "Support"]],
    ]);
  });

  it("leaves out Coding agents while agents are off", async () => {
    const menu = await openWith(false);
    expect(within(menu).queryByRole("button", { name: "Coding agents" })).toBeNull();
    expect(within(menu).getByRole("button", { name: "Workspace" })).toBeInTheDocument();
  });

  it("starts on Sync, says what each page holds, and opens the page picked", async () => {
    const menu = await openWith(false);
    expect(within(menu).getByRole("button", { name: "Sync" })).toHaveAttribute("aria-current", "page");
    const appearance = within(menu).getByRole("button", { name: "Appearance" });
    expect(appearance).toHaveAccessibleDescription("Theme & color scheme");
    fireEvent.click(appearance);
    expect(appearance).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("checkbox", { name: "UI 2.0" })).toBeChecked();
  });

  it("stays on the open page when UI 2.0 is turned off from it", async () => {
    await openWith(false, "appearance");
    fireEvent.click(await screen.findByRole("checkbox", { name: "UI 2.0" }));
    expect(screen.getByRole("checkbox", { name: "UI 2.0" })).not.toBeChecked();
    // The old menu writes the description under each page.
    expect(screen.getByText("Theme & color scheme")).toBeInTheDocument();
  });
});

describe("the page groups", () => {
  const names = () => within(screen.getByRole("navigation")).getAllByRole("button").map((b) => b.textContent);

  it("list every page the old menu lists, with every condition met", async () => {
    await openWith(true);
    const grouped = names();
    expect(grouped[0]).toBe("Account");
    expect(new Set(grouped).size).toBe(grouped.length);

    act(() => setUi2(false));
    const flat = names();
    expect(flat).toHaveLength(grouped.length);
    // The old entries hold the description after the name.
    for (const name of grouped) expect(flat.some((entry) => entry!.startsWith(name!))).toBe(true);
  });
});

describe("lists on the Agents page in UI 2.0", () => {
  it("saves the model picked", async () => {
    mockInvoke({
      read_settings: { agent_models: {} },
      has_api_key: true,
      list_agent_models: ["model-a", "model-b"],
      write_settings: null,
    });
    render(<SettingsAgents />);
    const [picker] = await screen.findAllByRole("button", { name: /model$/i });
    fireEvent.click(picker!);
    fireEvent.click(screen.getByRole("option", { name: "model-b" }));
    await waitFor(() => {
      const saved = invokeMock.mock.calls.filter(([c]) => c === "write_settings").map(([, args]) => JSON.stringify(args));
      expect(saved.some((s) => s.includes("model-b"))).toBe(true);
    });
  });

  it("saves the gateway's credential type picked", async () => {
    mockInvoke({
      read_settings: {},
      has_api_key: false,
      get_custom_gateway_status: { configured: false, base_url: null, credential_kind: null, orphaned_token: false },
      save_custom_gateway: null,
    });
    render(<SettingsAgents />);
    fireEvent.click(await screen.findByRole("button", { name: /Custom gateway/ }));
    fireEvent.change(screen.getByLabelText("Gateway URL"), { target: { value: "https://gateway.example.com" } });
    fireEvent.change(screen.getByLabelText("Gateway token"), { target: { value: "token" } });
    fireEvent.click(screen.getByLabelText("Credential type"));
    fireEvent.click(screen.getByRole("option", { name: "API key" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("save_custom_gateway", {
        baseUrl: "https://gateway.example.com",
        credentialKind: "api_key",
        token: "token",
      }),
    );
  });
});
