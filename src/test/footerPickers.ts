import { fireEvent, screen } from "@testing-library/react";

/** Open the session footer picker `picker` and click its option `option`. */
export async function choose(picker: string, option: string | RegExp): Promise<void> {
  fireEvent.click(screen.getByRole("button", { name: picker }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

/** The text a footer picker shows for its current value. */
export function shownText(picker: string): string | null {
  return screen.getByRole("button", { name: picker }).textContent;
}
