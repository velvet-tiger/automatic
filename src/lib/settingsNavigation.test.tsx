import { describe, expect, it, vi } from "vitest";
import { act, render } from "@testing-library/react";
import { openSettingsPage, useOpenSettingsPageEvents } from "./settingsNavigation";

function Listener({ onOpen }: { onOpen: (page: string) => void }) {
  useOpenSettingsPageEvents(onOpen);
  return null;
}

describe("useOpenSettingsPageEvents", () => {
  it("hears openSettingsPage until it unmounts", () => {
    const onOpen = vi.fn();
    const view = render(<Listener onOpen={onOpen} />);
    act(() => openSettingsPage("coding-agents"));
    expect(onOpen).toHaveBeenCalledWith("coding-agents");

    view.unmount();
    act(() => openSettingsPage("workspace"));
    expect(onOpen).toHaveBeenCalledTimes(1);
  });

  it("ignores an event with no page", () => {
    const onOpen = vi.fn();
    render(<Listener onOpen={onOpen} />);
    act(() => {
      window.dispatchEvent(new CustomEvent("open-settings-page", { detail: "" }));
    });
    expect(onOpen).not.toHaveBeenCalled();
  });
});
