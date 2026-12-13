import { describe, it, expect } from "vitest";
import { render } from "@testing-library/react";
import { GithubMark } from "./GithubMark";

function renderedSvg(ui: React.ReactElement): SVGSVGElement {
  const { container } = render(ui);
  const svg = container.querySelector("svg");
  if (!svg) throw new Error("GithubMark rendered no <svg>");
  return svg;
}

describe("GithubMark", () => {
  it("sizes the icon like a lucide icon", () => {
    const svg = renderedSvg(<GithubMark size={12} />);
    expect(svg.getAttribute("width")).toBe("12");
    expect(svg.getAttribute("height")).toBe("12");
  });

  it("defaults to lucide's 24 pixels", () => {
    const svg = renderedSvg(<GithubMark />);
    expect(svg.getAttribute("width")).toBe("24");
  });

  it("draws in the surrounding text colour and keeps the caller's classes", () => {
    const svg = renderedSvg(<GithubMark size={10} className="flex-shrink-0" />);
    expect(svg.getAttribute("fill")).toBe("currentColor");
    expect(svg.getAttribute("class")).toBe("flex-shrink-0");
  });

  it("accepts strokeWidth without drawing a stroke", () => {
    const svg = renderedSvg(<GithubMark strokeWidth={3} />);
    expect(svg.getAttribute("stroke-width")).toBeNull();
    expect(svg.getAttribute("stroke")).toBeNull();
  });

  it("is hidden from screen readers, as the text beside it names the link", () => {
    const svg = renderedSvg(<GithubMark />);
    expect(svg.getAttribute("aria-hidden")).toBe("true");
  });
});
