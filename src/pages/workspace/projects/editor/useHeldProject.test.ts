import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { emptyProject } from "../helpers";
import { useHeldProject } from "./useHeldProject";

const alpha = { ...emptyProject("alpha"), local_key: "key-alpha" };
const beta = { ...emptyProject("beta"), local_key: "key-beta" };

describe("useHeldProject", () => {
  const open = () => renderHook(({ key }) => useHeldProject(key, () => beta), { initialProps: { key: "key-beta" } });

  it("returns nothing of the old project as soon as another opens", () => {
    const { result, rerender } = open();
    act(() => result.current.setDirty(true));
    expect(result.current).toMatchObject({ project: beta, dirty: true });
    rerender({ key: "key-alpha" });
    expect(result.current).toMatchObject({ project: null, dirty: false });
    // It is still there to be saved under its own key.
    expect(result.current.held).toEqual({ key: "key-beta", project: beta, dirty: true });
  });

  it("ignores changes that slow work makes for a project that is no longer held", () => {
    const { result, rerender } = open();
    const late = result.current;
    rerender({ key: "key-alpha" });
    act(() => result.current.hold({ key: "key-alpha", project: alpha, dirty: true }));
    act(() => {
      late.setProject({ ...beta, description: "late" });
      late.setProject((held) => held && { ...held, description: "late" });
      late.setDirty(false);
    });
    expect(result.current).toMatchObject({ project: alpha, dirty: true });
  });
});
