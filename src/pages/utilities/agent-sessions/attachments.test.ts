import { describe, expect, it } from "vitest";
import { addAttachments, fileName } from "./attachments";

describe("attachments", () => {
  it("names a file by the last part of its path", () => {
    expect(fileName("/Users/me/shot.png")).toBe("shot.png");
    expect(fileName("C:\\Users\\me\\notes.txt")).toBe("notes.txt");
    expect(fileName("/Users/me/folder/")).toBe("folder");
  });

  it("adds each path once, in order", () => {
    const one = addAttachments([], ["/a/x.txt", "/b/y.png", "/a/x.txt"]);
    expect(one).toEqual([
      { path: "/a/x.txt", name: "x.txt" },
      { path: "/b/y.png", name: "y.png" },
    ]);
    expect(addAttachments(one, ["/b/y.png"])).toBe(one);
  });
});
