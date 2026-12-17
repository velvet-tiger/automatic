import { describe, expect, it } from "vitest";
import { render } from "@testing-library/react";
import { ProjectNameLabel } from "./ProjectNameLabel";

describe("ProjectNameLabel", () => {
  it("renders a plain name as before", () => {
    const { container } = render(<ProjectNameLabel label={{ name: "app", hint: null }} />);
    expect(container.textContent).toBe("app");
    expect(container.querySelector("[title]")).toBeNull();
  });

  it("adds an Archived tag for an archived project", () => {
    const { container } = render(<ProjectNameLabel label={{ name: "app", hint: null, archived: true }} />);
    expect(container.textContent).toBe("app · Archived");
    expect(container.querySelector("span")?.getAttribute("title")).toBe("app · Archived");
  });

  it("keeps the folder hint before the tag", () => {
    const { container } = render(
      <ProjectNameLabel label={{ name: "site", hint: "work/site", archived: true }} />,
    );
    expect(container.textContent).toBe("site · work/site · Archived");
  });
});
