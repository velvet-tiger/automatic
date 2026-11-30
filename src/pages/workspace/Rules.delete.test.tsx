/**
 * Deleting a rule on its own row must also drop it from the bulk selection,
 * or the "selected" bar keeps counting a rule that no longer exists (VEL-445).
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import Rules from "./Rules";

describe("Rules row delete", () => {
  let rules: { id: string; name: string }[];

  beforeEach(() => {
    resetInvokeMock();
    rules = [
      { id: "alpha-rule", name: "Alpha rule" },
      { id: "beta-rule", name: "Beta rule" },
    ];
    mockInvoke({
      get_rules: () => [...rules],
      get_project_summaries: [],
      delete_rule: (args: InvokeArgs) => {
        rules = rules.filter((r) => r.id !== String(args?.machineName));
        return null;
      },
    });
  });

  it("clears the selection bar when the selected rule is deleted on its row", async () => {
    render(<Rules />);
    fireEvent.click(await screen.findByLabelText("Select Beta rule"));
    expect(await screen.findByText("1 rule selected")).toBeInTheDocument();

    const row = screen.getByText("Beta rule").closest("tr")!;
    fireEvent.click(row.querySelector('button[title="Delete rule"]')!);

    await waitFor(() => expect(screen.queryByText("Beta rule")).not.toBeInTheDocument());
    expect(screen.queryByText("1 rule selected")).not.toBeInTheDocument();
    expect(screen.getByText("Alpha rule")).toBeInTheDocument();
  });
});
