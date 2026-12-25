import { describe, expect, it } from "vitest";
import { profileLockMap } from "./helpers";

describe("profileLockMap", () => {
  it("names the profile or integration that provides each entry", () => {
    const locks = profileLockMap(
      {
        profile_contributions: { base: { skills: ["shared", "tidy"] } },
        integration_contributions: {
          "linear-id": { mcp_servers: ["linear"], skills: ["shared", "triage"] },
          "gone-id": { rules: ["old"] },
        },
      },
      new Map([["linear-id", "Linear"]]),
    );
    expect(locks.skills).toEqual({
      shared: { kind: "profile", name: "base" },
      tidy: { kind: "profile", name: "base" },
      triage: { kind: "integration", name: "Linear" },
    });
    expect(locks.mcp_servers).toEqual({ linear: { kind: "integration", name: "Linear" } });
    // The id is not shown when this computer cannot name the integration.
    expect(locks.rules).toEqual({ old: { kind: "integration", name: null } });
  });
});
