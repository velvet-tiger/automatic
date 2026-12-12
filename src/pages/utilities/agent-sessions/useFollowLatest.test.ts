import { describe, expect, it } from "vitest";
import { FOLLOW_THRESHOLD, isNearBottom, nextFollowing } from "./useFollowLatest";

// A 1000 px conversation in a 400 px view: the bottom is at scrollTop 600.
const at = (scrollTop: number) => ({ scrollTop, scrollHeight: 1000, clientHeight: 400 });

describe("isNearBottom", () => {
  it("counts the bottom and anything within the threshold", () => {
    expect(isNearBottom(at(600))).toBe(true);
    expect(isNearBottom(at(600 - FOLLOW_THRESHOLD))).toBe(true);
    expect(isNearBottom(at(600 - FOLLOW_THRESHOLD - 1))).toBe(false);
  });

  it("counts content shorter than the view as at the bottom", () => {
    expect(isNearBottom({ scrollTop: 0, scrollHeight: 300, clientHeight: 400 })).toBe(true);
  });
});

describe("nextFollowing", () => {
  it("stops following when the user scrolls up", () => {
    expect(nextFollowing(true, 600, at(400))).toBe(false);
  });

  it("stops following on an upward scroll inside the threshold", () => {
    // The first small step of a trackpad scroll up from the bottom.
    expect(nextFollowing(true, 600, at(597))).toBe(false);
  });

  it("keeps following when shrinking content clamps the view to the bottom", () => {
    // The conversation shrank from 1000 to 900 px; the browser moved scrollTop to 500.
    expect(nextFollowing(true, 600, { scrollTop: 500, scrollHeight: 900, clientHeight: 400 })).toBe(true);
  });

  it("follows again on a downward scroll into the threshold", () => {
    expect(nextFollowing(false, 500, at(600 - FOLLOW_THRESHOLD))).toBe(true);
  });

  it("keeps following while a smooth scroll moves down", () => {
    // New content grew the conversation; the scroll toward it is part way.
    expect(nextFollowing(true, 300, at(450))).toBe(true);
  });

  it("does not follow again on a downward scroll short of the bottom", () => {
    expect(nextFollowing(false, 200, at(400))).toBe(false);
  });

  it("follows again once the user reaches the bottom", () => {
    expect(nextFollowing(false, 400, at(590))).toBe(true);
  });
});
