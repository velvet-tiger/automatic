import { afterEach, describe, expect, it } from "vitest";
import { act, render, waitFor } from "@testing-library/react";
import tomlIconUrl from "material-icon-theme/icons/toml.svg?url";
import tomlLightIconUrl from "material-icon-theme/icons/toml_light.svg?url";
import { FileTypeIcon } from "./FileTypeIcon";

const root = document.documentElement;

describe("FileTypeIcon theme variant", () => {
  afterEach(() => {
    root.style.removeProperty("--bg-input");
    root.removeAttribute("data-theme");
  });

  it("uses the light icon on a light theme and follows a theme change", async () => {
    root.style.setProperty("--bg-input", "#ffffff");
    root.setAttribute("data-theme", "light");
    const { container } = render(<FileTypeIcon fileName="Cargo.toml" />);

    await waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toBe(tomlLightIconUrl));

    act(() => {
      root.style.setProperty("--bg-input", "#2e2e34");
      root.removeAttribute("data-theme");
    });

    await waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toBe(tomlIconUrl));
  });
});
