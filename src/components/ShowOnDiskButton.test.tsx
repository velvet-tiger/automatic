import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { ShowOnDiskButton, showOnDiskLabel } from "./ShowOnDiskButton";

describe("showOnDiskLabel", () => {
  it("names the file manager of each platform", () => {
    expect(showOnDiskLabel("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")).toBe("Show in Finder");
    expect(showOnDiskLabel("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/120")).toBe("Show in Explorer");
    expect(showOnDiskLabel("Mozilla/5.0 (X11; Linux x86_64)")).toBe("Show in folder");
  });
});

describe("ShowOnDiskButton", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({});
  });

  it("sends only the kind and name to the backend", async () => {
    render(<ShowOnDiskButton kind="command" name="deploy" onError={vi.fn()} />);
    await userEvent.click(screen.getByRole("button", { name: /Show in/ }));
    expect(invokeMock).toHaveBeenCalledWith("reveal_library_item", { kind: "command", name: "deploy" });
  });

  it("reports a backend refusal through onError", async () => {
    invokeMock.mockImplementation(() => Promise.reject("Command 'deploy' was not found on disk"));
    const onError = vi.fn();
    render(<ShowOnDiskButton kind="command" name="deploy" onError={onError} />);
    await userEvent.click(screen.getByRole("button", { name: /Show in/ }));
    expect(onError).toHaveBeenCalledWith(
      "Could not show 'deploy' on disk: Command 'deploy' was not found on disk",
    );
  });
});
