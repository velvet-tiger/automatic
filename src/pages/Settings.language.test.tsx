import { expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { mockInvoke } from "../test/tauriMock";
import { TaskLogProvider } from "../contexts/TaskLogContext";
import { UpdateProvider } from "../contexts/UpdateContext";
import { initialLanguage, setLanguage } from "../lib/i18n";
import Settings from "./Settings";

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("0.0.0-test"),
}));

it("shows the language selector only under Appearance and applies changes in place", async () => {
  mockInvoke({ read_settings: { sync_mode: "copy", default_agents: [] } });
  const view = render(
    <TaskLogProvider>
      <UpdateProvider>
        <Settings initialPage="sync" />
      </UpdateProvider>
    </TaskLogProvider>,
  );
  try {
    const appearance = await screen.findByRole("button", { name: /Appearance/ });
    expect(screen.queryByRole("combobox", { name: /Language/ })).toBeNull();
    fireEvent.click(appearance);
    const picker = screen.getByRole("combobox", { name: /Language/ });
    fireEvent.change(picker, { target: { value: "zh-CN" } });
    expect(screen.getByRole("heading", { name: "外观" })).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: /界面语言/ })).toHaveDisplayValue("简体中文");
    expect(initialLanguage()).toBe("zh-CN");
    fireEvent.change(picker, { target: { value: "en" } });
    expect(screen.getByRole("heading", { name: "Appearance" })).toBeInTheDocument();
    expect(initialLanguage()).toBe("en");
  } finally {
    view.unmount();
    setLanguage("en");
  }
});
