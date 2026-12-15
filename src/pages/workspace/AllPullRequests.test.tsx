import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { PullScope } from "../../plugins/github-prs/logic";

vi.mock("../../plugins/github-prs/PullRequests", () => ({
  default: ({ scope }: { scope?: PullScope }) => (
    <div data-testid="pulls-pane">
      {scope === undefined ? "every" : scope.kind === "keys" ? [...scope.keys].join(",") || "none" : scope.key}
    </div>
  ),
}));

import AllPullRequests from "./AllPullRequests";

describe("AllPullRequests", () => {
  it("shows every pull request with no scope, and the switcher with Pull Requests pressed", () => {
    const onShowScopeSessions = vi.fn();
    const onOpenScopeSettings = vi.fn();
    render(
      <AllPullRequests
        scope={null}
        scopeKeys={null}
        onShowScopeSessions={onShowScopeSessions}
        onOpenScopeSettings={onOpenScopeSettings}
        onOpenSession={() => {}}
      />,
    );
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent("every");
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Settings", "Pull Requests"]);
    expect(within(switcher).getByRole("button", { name: "Pull Requests" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(switcher).getByRole("button", { name: "Sessions" }));
    expect(onShowScopeSessions).toHaveBeenCalled();
    fireEvent.click(within(switcher).getByRole("button", { name: "Settings" }));
    expect(onOpenScopeSettings).toHaveBeenCalled();
  });

  it("limits a group to its projects and leaves out Sessions with agents off", () => {
    render(
      <AllPullRequests
        scope="Core"
        scopeKeys={new Set(["key-app", "key-docs"])}
        onOpenScopeSettings={() => {}}
        onOpenSession={() => {}}
      />,
    );
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent("key-app,key-docs");
    const switcher = screen.getByRole("group", { name: "Group area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Settings", "Pull Requests"]);
  });

  it("shows no pull requests for a scope whose projects are not read yet", () => {
    render(<AllPullRequests scope="__ungrouped__" scopeKeys={new Set()} onOpenScopeSettings={() => {}} onOpenSession={() => {}} />);
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent("none");
    expect(screen.getByRole("group", { name: "Workspace area" })).toBeInTheDocument();
  });
});
