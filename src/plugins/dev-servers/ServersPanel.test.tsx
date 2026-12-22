import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import ServersPanel from "./ServersPanel";
import type { LogLine, ServerConfig } from "./types";

const CONFIG: ServerConfig = {
  id: "s1",
  name: "",
  package_manager: "pnpm",
  script: "dev",
  subdirectory: "apps/web",
  port: null,
  created_at: "2026-12-01T00:00:00Z",
};

/** Show the panel with one server, its log open, holding `log`. */
async function renderOpenLog(log: LogLine[], onSendToAgent?: (message: string) => void) {
  mockInvoke({ list_dev_server_configs: [CONFIG], list_dev_server_statuses: [], get_dev_server_log: log });
  render(<ServersPanel projectKey="key-a" projectDirectory="/work/a" onSendToAgent={onSendToAgent} />);
  fireEvent.click(await screen.findByRole("button", { name: "Expand log" }));
}

describe("ServersPanel Send to agent", () => {
  afterEach(() => resetInvokeMock());

  it("hands over the log with its command and folder", async () => {
    const send = vi.fn();
    await renderOpenLog(
      [
        { stream: "stdout", text: "starting" },
        { stream: "stderr", text: "Command failed with exit code 1." },
      ],
      send,
    );
    const button = screen.getByRole("button", { name: "Send to agent" });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    expect(send).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenCalledWith(
      "Output from this command, run in /work/a/apps/web:\npnpm run dev\n\n```text\nstarting\nCommand failed with exit code 1.\n```",
    );
  });

  it("is disabled while the log is empty", async () => {
    await renderOpenLog([], vi.fn());
    expect(await screen.findByText("No output captured yet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Send to agent" })).toBeDisabled();
  });

  it("is hidden when the project cannot take a session", async () => {
    await renderOpenLog([{ stream: "stdout", text: "starting" }]);
    expect(screen.getByRole("button", { name: "Copy output" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send to agent" })).toBeNull();
  });
});
