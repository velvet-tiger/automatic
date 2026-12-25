import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { FooterSelect, sectionRuns } from "./FooterSelect";

const OPTIONS = [
  { value: "app", label: "App", section: "Favourites" },
  { value: "app", label: "App", section: "Team" },
  { value: "web", label: "Web", section: "Team" },
  { value: "docs", label: "Docs", section: "Other Projects" },
];

describe("sectionRuns", () => {
  it("splits options where the section changes", () => {
    expect(sectionRuns(OPTIONS).map((r) => [r.section, r.options.length])).toEqual([
      ["Favourites", 1],
      ["Team", 2],
      ["Other Projects", 1],
    ]);
  });

  it("keeps options without a section in one untitled run", () => {
    expect(sectionRuns([{ value: "a", label: "A" }, { value: "b", label: "B" }])).toEqual([
      { section: undefined, options: [{ value: "a", label: "A" }, { value: "b", label: "B" }] },
    ]);
  });
});

describe("FooterSelect sections", () => {
  it("lists choices under section titles that are not choices", () => {
    const onChange = vi.fn();
    render(<FooterSelect label="Project" value="web" options={OPTIONS} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Project" }));

    const team = screen.getByRole("group", { name: "Team" });
    expect(within(team).getAllByRole("option").map((o) => o.textContent)).toEqual(["App", "Web"]);
    expect(screen.getAllByRole("option")).toHaveLength(4);
    expect(screen.getByRole("group", { name: "Favourites" })).toHaveTextContent("Favourites");

    // Arrow keys move between choices and skip the titles.
    const web = screen.getAllByRole("option")[2];
    expect(web).toHaveFocus();
    fireEvent.keyDown(web, { key: "ArrowDown" });
    expect(screen.getAllByRole("option")[3]).toHaveFocus();

    fireEvent.click(screen.getAllByRole("option")[0]);
    expect(onChange).toHaveBeenCalledWith("app");
  });
});

describe("FooterSelect list placement", () => {
  const openList = (overPage?: boolean) => {
    render(<FooterSelect label="Project" value="web" options={OPTIONS} onChange={vi.fn()} overPage={overPage} />);
    fireEvent.click(screen.getByRole("button", { name: "Project" }));
    return screen.getByRole("listbox").parentElement!;
  };

  it("is drawn over the page when asked, so a dialog cannot cut it off", () => {
    expect(openList(true).style.position).toBe("fixed");
  });

  it("stays in its box otherwise", () => {
    expect(openList().style.position).toBe("");
  });
});
