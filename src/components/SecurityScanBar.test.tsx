import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import SecurityScanBar from "./SecurityScanBar";
import type { AssetSecurityScanRecord } from "../lib/assetSecurity";

const checks = [
  { code: "remote-shell", title: "Download piped to a shell", description: "curl into sh", can_block: true },
  { code: "prompt-override", title: "Prompt override", description: "ignore instructions", can_block: true },
  { code: "encoded-blob", title: "Long encoded data", description: "base64 blobs", can_block: false },
];

const scan: AssetSecurityScanRecord = {
  scanned_at: "2026-11-28T10:27:55Z",
  blocked: true,
  findings: [{ severity: "error", code: "remote-shell", message: "pipes a download into bash" }],
  checks: ["remote-shell", "prompt-override", "encoded-blob"],
};

function rowFor(title: string): HTMLElement {
  const row = screen.getByText(title).closest("li");
  if (!row) throw new Error(`no row for ${title}`);
  return row;
}

describe("SecurityScanBar", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ list_asset_security_checks: checks });
  });

  it("keeps the check list hidden until it is asked for", () => {
    render(<SecurityScanBar scan={scan} assetName="demo" onRescan={vi.fn()} />);
    expect(screen.getByText("Danger")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows each check with its outcome and finding", async () => {
    render(<SecurityScanBar scan={scan} assetName="demo" onRescan={vi.fn()} />);
    await userEvent.click(screen.getByText("View checks"));

    expect(screen.getByRole("dialog")).toBeTruthy();
    await screen.findByText("Download piped to a shell");
    const blocked = rowFor("Download piped to a shell");
    expect(within(blocked).getByText("Blocked")).toBeTruthy();
    expect(within(blocked).getByText("pipes a download into bash")).toBeTruthy();
    expect(within(rowFor("Prompt override")).getByText("Passed")).toBeTruthy();
    expect(within(rowFor("Long encoded data")).getByText("Passed")).toBeTruthy();
    expect(screen.getByText("Checks that only warn")).toBeTruthy();
  });

  it("marks checks missing from an old record as not run", async () => {
    const oldScan = { ...scan, blocked: false, findings: [], checks: undefined };
    render(<SecurityScanBar scan={oldScan} assetName="demo" onRescan={vi.fn()} />);
    await userEvent.click(screen.getByText("View checks"));

    await screen.findByText("Prompt override");
    expect(within(rowFor("Prompt override")).getByText("Not run")).toBeTruthy();
    expect(screen.getByText(/did not record which checks it ran/)).toBeTruthy();
  });

  it("closes on Escape", async () => {
    render(<SecurityScanBar scan={scan} assetName="demo" onRescan={vi.fn()} />);
    await userEvent.click(screen.getByText("View checks"));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("re-scans on request", async () => {
    const onRescan = vi.fn().mockResolvedValue(undefined);
    render(<SecurityScanBar scan={scan} assetName="demo" onRescan={onRescan} />);
    await userEvent.click(screen.getByText("Re-scan"));
    expect(onRescan).toHaveBeenCalledTimes(1);
  });
});
