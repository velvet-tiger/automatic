import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import {
  FAVOURITES_STORAGE_KEY,
  loadFavourites,
  parseFavourites,
  saveFavourites,
  useFavouriteProjects,
  withFavourite,
} from "./favouriteProjects";

describe("parseFavourites", () => {
  let warn: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  });
  afterEach(() => warn.mockRestore());

  it("gives an empty list when nothing is saved", () => {
    expect(parseFavourites(null)).toEqual([]);
    expect(warn).not.toHaveBeenCalled();
  });

  it("logs and gives an empty list for text that is not JSON", () => {
    expect(parseFavourites("{not json")).toEqual([]);
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("logs and gives an empty list for JSON that is not an array", () => {
    expect(parseFavourites('{"key-a":true}')).toEqual([]);
    expect(parseFavourites('"key-a"')).toEqual([]);
    expect(parseFavourites("null")).toEqual([]);
    expect(warn).toHaveBeenCalledTimes(3);
  });

  it("drops entries that are not strings and keeps the rest in order", () => {
    expect(parseFavourites('["key-a",3,null,{"key":"key-b"},["key-c"],"key-d"]')).toEqual(["key-a", "key-d"]);
    expect(warn).not.toHaveBeenCalled();
  });

  it("keeps each repeated key once, where it first appears", () => {
    expect(parseFavourites('["key-b","key-a","key-b"]')).toEqual(["key-b", "key-a"]);
  });
});

describe("withFavourite", () => {
  it("adds a key at the end", () => {
    expect(withFavourite(["key-a"], "key-b", true)).toEqual(["key-a", "key-b"]);
  });

  it("removes a key and keeps the others in order", () => {
    expect(withFavourite(["key-a", "key-b", "key-c"], "key-b", false)).toEqual(["key-a", "key-c"]);
  });

  it("gives an equal list when adding a key that is already listed, and keeps its place", () => {
    expect(withFavourite(["key-a", "key-b"], "key-a", true)).toEqual(["key-a", "key-b"]);
  });

  it("gives an equal list when removing a key that is not listed", () => {
    expect(withFavourite(["key-a"], "key-z", false)).toEqual(["key-a"]);
  });

  it("does not change the list it is given", () => {
    // A frozen array throws on any change, so a mutation fails the test.
    const before = Object.freeze(["key-a"]);
    const added = withFavourite(before, "key-b", true);
    const removed = withFavourite(before, "key-a", false);
    expect(added).not.toBe(before);
    expect(added).toEqual(["key-a", "key-b"]);
    expect(removed).toEqual([]);
    expect(before).toEqual(["key-a"]);
  });
});

describe("saveFavourites and loadFavourites", () => {
  beforeEach(() => {
    localStorage.clear();
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("saves the list under the storage key and reads it back", () => {
    saveFavourites(["key-b", "key-a"]);
    expect(localStorage.getItem(FAVOURITES_STORAGE_KEY)).toBe('["key-b","key-a"]');
    expect(loadFavourites()).toEqual(["key-b", "key-a"]);
  });

  it("logs and keeps going when storage cannot be written", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    // restoreAllMocks does not undo this spy on the test localStorage, so
    // it is restored here before later tests read storage.
    const setItem = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new Error("quota exceeded");
    });
    try {
      expect(() => saveFavourites(["key-a"])).not.toThrow();
      expect(warn).toHaveBeenCalledTimes(1);
    } finally {
      setItem.mockRestore();
    }
  });
});

describe("useFavouriteProjects", () => {
  beforeEach(() => localStorage.clear());

  it("reads the saved favourites and follows each save", () => {
    saveFavourites(["a"]);
    const { result } = renderHook(() => useFavouriteProjects());
    expect(result.current).toEqual(["a"]);

    act(() => saveFavourites(["a", "b"]));
    expect(result.current).toEqual(["a", "b"]);
  });
});
