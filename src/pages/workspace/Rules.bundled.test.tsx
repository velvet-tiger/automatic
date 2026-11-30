/**
 * A rule is locked only when the backend reports it as bundled. A user rule
 * whose machine name starts with "automatic-" stays selectable and deletable.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { render, screen } from "@testing-library/react";
import Rules from "./Rules";

describe("Rules bundled lock", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      get_rules: [
        { id: "automatic-service", name: "Shipped rule", bundled: true },
        { id: "automatic-my-own", name: "My own rule", bundled: false },
      ],
      get_project_summaries: [],
    });
  });

  it("locks the bundled rule and leaves the automatic-* user rule editable", async () => {
    render(<Rules />);

    expect(await screen.findByLabelText("Select My own rule")).toBeInTheDocument();
    expect(screen.queryByLabelText("Select Shipped rule")).not.toBeInTheDocument();

    const shippedRow = screen.getByText("Shipped rule").closest("tr")!;
    expect(shippedRow.querySelector('[title^="Default rule provided by Automatic"]')).not.toBeNull();

    const ownRow = screen.getByText("My own rule").closest("tr")!;
    expect(ownRow.querySelector('button[title="Delete rule"]')).not.toBeNull();
    expect(ownRow.textContent).toContain("Local");
  });
});
