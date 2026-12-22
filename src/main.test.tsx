import { afterEach, expect, it, vi } from "vitest";

vi.mock("./App", () => ({ default: () => null }));
vi.mock("./plugins", () => ({ initPlugins: () => undefined }));

afterEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("data-ui");
  document.body.innerHTML = "";
  vi.resetModules();
});

/** Runs the app's entry point, as a restart does. */
async function start(): Promise<void> {
  document.body.innerHTML = '<div id="root"></div>';
  await import("./main");
}

it("restores UI 2.0 at startup when the user turned it on", async () => {
  localStorage.setItem("automatic.ui2", "on");
  await start();
  expect(document.documentElement).toHaveAttribute("data-ui", "2");
});

it("starts in the current look by default", async () => {
  await start();
  expect(document.documentElement).not.toHaveAttribute("data-ui");
});
