// Loads first, so the imports below get the mocked Tauri modules.
import "../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { comment, detailOf, task } from "./fixtures";
import { TaskDetailPane } from "./TaskDetailPane";

const HOSTILE = [
  '<script>window.pwned = "script"</script>',
  '<img src="https://evil.example/raw.png" onerror="window.pwned = 1">',
  '<iframe src="https://evil.example"></iframe>',
  "![tracker](https://evil.example/pixel.png)",
  "[![nested](https://evil.example/nested.png)](https://ok.example/outer)",
  "[script link](javascript:alert(1))",
  "[file link](file:///etc/passwd)",
  "[data link](data:text/html,<script>1</script>)",
  "[mail link](mailto:a@evil.example)",
  "![mail image](mailto:b@evil.example)",
  "[app link](automatic://install)",
  "[path link](/etc/hosts.ts:12)",
  "`src/App.tsx:42`",
  "<me@evil.example>",
  "[good link](https://ok.example/page)",
].join("\n\n");

function show(where: "description" | "comment") {
  const from = task("A-1");
  const detail =
    where === "description" ? detailOf(from, { description: HOSTILE }) : detailOf(from, { comments: [comment("c1", { body: HOSTILE })] });
  return render(
    <TaskDetailPane
      task={from}
      open={{ id: from.id, detail, loading: false, error: null }}
      otherAccount={false}
      onStep={() => {}}
    />,
  );
}

describe.each(["description", "comment"] as const)("hostile markdown in a %s", (where) => {
  beforeEach(() => vi.mocked(openUrl).mockClear());

  it("runs nothing, embeds nothing and loads no image", () => {
    const { container } = show(where);
    expect(container.querySelector("script, img, iframe, object, embed, picture, video, audio, link, style")).toBeNull();
    const attributes = [...container.querySelectorAll("*")].flatMap((element) => element.getAttributeNames());
    expect(attributes.filter((name) => name.startsWith("on") || name === "src" || name === "srcset")).toEqual([]);
    expect(window).not.toHaveProperty("pwned");
    expect(container.textContent).toContain('<script>window.pwned = "script"</script>');
  });

  it("links only to http and https, and opens those in the system browser", () => {
    const { container } = show(where);
    const links = [...container.querySelectorAll("a")];
    expect(links.map((link) => link.getAttribute("href"))).toEqual([
      "https://evil.example/pixel.png",
      "https://ok.example/outer",
      "https://ok.example/page",
    ]);
    for (const name of ["script link", "file link", "data link", "mail link", "mail image", "app link", "path link", "src/App.tsx:42"]) {
      fireEvent.click(screen.getByText(name));
    }
    expect(openUrl).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("good link"));
    expect(openUrl).toHaveBeenCalledWith("https://ok.example/page");
  });

  it("shows text that is nested too deep as plain text", () => {
    const from = task("A-1");
    const deep = ">".repeat(5000) + " deep";
    const detail = detailOf(from, where === "description" ? { description: deep } : { comments: [comment("c", { body: deep })] });
    render(<TaskDetailPane task={from} open={{ id: from.id, detail, loading: false, error: null }} otherAccount={false} onStep={() => {}} />);
    expect(screen.getByText((text) => text.endsWith("deep"))).toBeInTheDocument();
  });
});
