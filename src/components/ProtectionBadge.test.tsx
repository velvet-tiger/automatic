import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { InheritedBadge, LockedRemoveButton } from "./ProtectionBadge";

describe("entries something else provides", () => {
  it("names the profile", () => {
    render(<InheritedBadge by={{ kind: "profile", name: "base" }} />);
    expect(screen.getByText("Profile: base")).toBeInTheDocument();
  });

  it("names the integration, and says how to remove its entry", () => {
    render(
      <>
        <InheritedBadge by={{ kind: "integration", name: "Linear" }} />
        <LockedRemoveButton by={{ kind: "integration", name: "Linear" }} />
      </>,
    );
    expect(screen.getByText("Integration: Linear")).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "Provided by integration Linear. Remove the integration from this project to remove it.",
      }),
    ).toBeDisabled();
  });

  it("shows no id for an integration without a known name", () => {
    render(<InheritedBadge by={{ kind: "integration", name: null }} />);
    expect(screen.getByText("Integration")).toBeInTheDocument();
  });
});
