import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import DevServersOverview from "./DevServersOverview";
import { SERVER_SORT_STORAGE_KEY } from "./sortServers";
import type { DevServerStatus } from "./types";

function status(project: string, name: string, extra: Partial<DevServerStatus> = {}): DevServerStatus {
  return {
    id: `${project}-${name}`,
    project,
    local_key: project,
    name,
    package_manager: "npm",
    script: name,
    subdirectory: "",
    running: false,
    ...extra,
  };
}

const STATUSES: DevServerStatus[] = [
  status("helix", "dev", { created_at: "2026-11-15T00:00:00Z" }),
  status("automatic-website", "dev", { created_at: "2026-11-01T00:00:00Z" }),
  status("job-applications", "start", { running: true, started_at: "2026-11-29T00:00:00Z" }),
];

function tileTitles(): string[] {
  return screen.getAllByTestId("dev-servers-tile").map((tile) => within(tile).getAllByRole("button")[0].textContent ?? "");
}

describe("DevServersOverview", () => {
  afterEach(() => {
    resetInvokeMock();
    localStorage.removeItem(SERVER_SORT_STORAGE_KEY);
  });

  it("lays project tiles out in a grid, keeping each server row", async () => {
    mockInvoke({ list_dev_server_statuses: STATUSES, get_project_summaries: [] });
    render(<DevServersOverview onNavigateToProject={() => {}} />);

    const grid = await screen.findByTestId("dev-servers-grid");
    expect(grid.className).toContain("grid");
    expect(grid.className).toContain("lg:grid-cols-2");
    expect(within(grid).getAllByTestId("dev-servers-tile")).toHaveLength(3);
    expect(screen.getByText("npm run start")).toBeTruthy();
    expect(screen.getByLabelText("Stop server")).toBeTruthy();
    expect(screen.getAllByLabelText("Start server")).toHaveLength(2);
  });

  it("sorts tiles by each order and remembers the choice", async () => {
    mockInvoke({ list_dev_server_statuses: STATUSES, get_project_summaries: [] });
    const { unmount } = render(<DevServersOverview onNavigateToProject={() => {}} />);
    await screen.findByTestId("dev-servers-grid");

    expect(tileTitles()).toEqual(["automatic-website", "helix", "job-applications"]);

    const select = screen.getByLabelText("Sort servers");
    fireEvent.change(select, { target: { value: "recent" } });
    expect(tileTitles()).toEqual(["job-applications", "helix", "automatic-website"]);

    fireEvent.change(select, { target: { value: "active" } });
    expect(tileTitles()).toEqual(["job-applications", "automatic-website", "helix"]);
    expect(localStorage.getItem(SERVER_SORT_STORAGE_KEY)).toBe("active");

    unmount();
    render(<DevServersOverview onNavigateToProject={() => {}} />);
    await screen.findByTestId("dev-servers-grid");
    expect((screen.getByLabelText("Sort servers") as HTMLSelectElement).value).toBe("active");
  });
});
