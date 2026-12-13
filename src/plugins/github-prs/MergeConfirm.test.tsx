import "../../test/tauriMock";
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { MergeConfirm } from "./PullDetailPane";

describe("MergeConfirm", () => {
  it("names the repository, number and method, and merges only on confirm", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(<MergeConfirm repo="acme/web" number={7} method="rebase" busy={false} onConfirm={onConfirm} onCancel={onCancel} />);

    expect(screen.getByText("Rebase and merge: acme/web #7?")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledOnce();
    expect(onConfirm).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Confirm merge" }));
    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it("blocks both buttons while the merge runs", () => {
    render(<MergeConfirm repo="acme/web" number={7} method="merge" busy onConfirm={vi.fn()} onCancel={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Confirm merge" })).toBeDisabled();
  });
});
