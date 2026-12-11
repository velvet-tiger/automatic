import { fireEvent, screen, within } from "@testing-library/react";

/** Open the session footer picker `picker` and click its option `option`. */
export async function choose(picker: string, option: string | RegExp): Promise<void> {
  fireEvent.click(screen.getByRole("button", { name: picker }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

/** The text a footer picker shows for its current value. */
export function shownText(picker: string): string | null {
  return screen.getByRole("button", { name: picker }).textContent;
}

/** Open the model picker's panel, unless it is open already. */
export async function openModelPicker(): Promise<void> {
  const trigger = await screen.findByRole("button", { name: "Model" });
  if (trigger.getAttribute("aria-expanded") !== "true") fireEvent.click(trigger);
  await screen.findByRole("dialog", { name: "Model and effort" });
}

/** Pick `option` in the model picker's model list. The panel stays open. */
export async function chooseModel(option: string | RegExp): Promise<void> {
  await openModelPicker();
  fireEvent.click(within(screen.getByRole("listbox", { name: "Model" })).getByRole("option", { name: option }));
}

/** Pick `option` in the model picker's effort column. The panel closes. */
export async function chooseEffort(option: string | RegExp): Promise<void> {
  await openModelPicker();
  fireEvent.click(within(screen.getByRole("listbox", { name: "Effort" })).getByRole("option", { name: option }));
}

/** The agent button `agent` in the model picker's rail. Opens the panel. */
export async function agentInPicker(agent: string): Promise<HTMLElement> {
  await openModelPicker();
  return within(screen.getByRole("group", { name: "Agent" })).getByRole("button", { name: agent });
}

/** Pick `agent` in the model picker's rail. The panel stays open. */
export async function chooseAgent(agent: string): Promise<void> {
  fireEvent.click(await agentInPicker(agent));
}

/** What the model picker's trigger shows: agent, model and effort, such as "Claude Opus XHigh". */
export function shownChoice(): string {
  const trigger = screen.getByRole("button", { name: "Model" });
  const id = trigger.getAttribute("aria-describedby");
  const description = id ? document.getElementById(id) : null;
  return Array.from(description?.children ?? [])
    .map((el) => el.textContent)
    .join(" ");
}
