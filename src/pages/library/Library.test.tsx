import { expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { mockInvoke } from "../../test/tauriMock";
import { setLanguage } from "../../lib/i18n";
import Library from "./Library";

it("translates library counts and actions without changing navigation IDs", async () => {
  const onNavigate = vi.fn();
  mockInvoke({ get_project_profiles: ["first", "second"] });
  setLanguage("zh-CN");
  const view = render(<Library onNavigate={onNavigate} />);
  try {
    const card = await screen.findByRole("button", { name: /环境配置 2 套环境配置.*管理环境配置/ });
    fireEvent.click(card);
    expect(onNavigate).toHaveBeenCalledWith("profiles");
  } finally {
    view.unmount();
    setLanguage("en");
  }
});
