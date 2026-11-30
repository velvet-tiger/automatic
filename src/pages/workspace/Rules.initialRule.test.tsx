/**
 * "Open in Library" from a project's Rules tab passes `initialRule`; the
 * Rules page opens that rule once the list has loaded.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../test/tauriMock";
import { render, screen, waitFor } from "@testing-library/react";
import Rules from "./Rules";

describe("Rules initialRule", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      get_rules: [
        { id: "style-guide", name: "Style guide", bundled: false },
        { id: "other", name: "Other rule", bundled: false },
      ],
      get_project_summaries: [],
      get_projects_referencing_rule: [],
      read_rule: JSON.stringify({ name: "Style guide", content: "Use short sentences." }),
    });
  });

  it("opens the requested rule and reports it consumed", async () => {
    const consumed = vi.fn();
    render(<Rules initialRule="style-guide" onInitialRuleConsumed={consumed} />);

    await waitFor(() => expect(consumed).toHaveBeenCalledTimes(1));
    expect(invokeMock).toHaveBeenCalledWith("read_rule", { machineName: "style-guide" });
    expect(await screen.findByText("Use short sentences.")).toBeInTheDocument();
  });

  it("drops an unknown rule without reading it", async () => {
    const consumed = vi.fn();
    render(<Rules initialRule="gone" onInitialRuleConsumed={consumed} />);

    await waitFor(() => expect(consumed).toHaveBeenCalledTimes(1));
    expect(invokeMock).not.toHaveBeenCalledWith("read_rule", expect.anything());
  });
});
