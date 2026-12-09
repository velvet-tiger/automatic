import { describe, expect, it } from "vitest";
import {
  TOOLBAR_FIELD,
  TOOLBAR_SEGMENTED_GROUP,
  toolbarButton,
  toolbarSegment,
  type ToolbarButtonVariant,
} from "./toolbar";

const classes = (value: string): string[] => value.split(/\s+/);

describe("projects overview toolbar classes (VEL-506)", () => {
  const variants: ToolbarButtonVariant[] = ["default", "active", "primary"];
  const outerItems = [TOOLBAR_FIELD, TOOLBAR_SEGMENTED_GROUP, ...variants.map(toolbarButton)];

  it("gives every top bar item the same height, radius, border and text size", () => {
    for (const item of outerItems) {
      expect(classes(item)).toEqual(expect.arrayContaining(["h-7", "rounded-md", "border"]));
    }
    for (const item of [TOOLBAR_FIELD, ...variants.map(toolbarButton)]) {
      expect(classes(item)).toContain("text-[12px]");
    }
  });

  it("keeps a visible keyboard focus ring on every control", () => {
    for (const item of [TOOLBAR_FIELD, ...variants.map(toolbarButton), toolbarSegment(true), toolbarSegment(false)]) {
      expect(classes(item)).toContain("focus-visible:ring-2");
    }
  });

  it("gives plain buttons the same filled surface as fields, so their edges show", () => {
    for (const item of [TOOLBAR_FIELD, toolbarButton("default")]) {
      expect(classes(item)).toContain("bg-bg-input");
    }
  });

  it("marks toggled-on controls with the brand tint", () => {
    expect(classes(toolbarButton("active"))).toContain("bg-brand/15");
    expect(classes(toolbarSegment(true))).toContain("bg-brand/15");
    expect(classes(toolbarSegment(false))).not.toContain("bg-brand/15");
  });
});
