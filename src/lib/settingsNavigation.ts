import { useEffect, useRef } from "react";

/**
 * Open a Settings page from anywhere in the app, without passing a
 * navigation callback down through every screen. App listens for the
 * event and shows the page, the same way its own `navigateToSettings` does.
 */

/** The window event App listens for. Its detail is the Settings page id. */
export const OPEN_SETTINGS_PAGE_EVENT = "open-settings-page";

/** Show Settings at `page`, such as "coding-agents". */
export function openSettingsPage(page: string): void {
  window.dispatchEvent(new CustomEvent<string>(OPEN_SETTINGS_PAGE_EVENT, { detail: page }));
}

/** The page an {@link OPEN_SETTINGS_PAGE_EVENT} names, or null for any other event. */
export function settingsPageIn(event: Event): string | null {
  if (!(event instanceof CustomEvent)) return null;
  return typeof event.detail === "string" && event.detail !== "" ? event.detail : null;
}

/**
 * Call `onOpen` with the page each time something asks to open a Settings
 * page with {@link openSettingsPage}. App uses it to show Settings.
 */
export function useOpenSettingsPageEvents(onOpen: (page: string) => void): void {
  const latest = useRef(onOpen);
  latest.current = onOpen;
  useEffect(() => {
    const handler = (event: Event) => {
      const page = settingsPageIn(event);
      if (page !== null) latest.current(page);
    };
    window.addEventListener(OPEN_SETTINGS_PAGE_EVENT, handler);
    return () => window.removeEventListener(OPEN_SETTINGS_PAGE_EVENT, handler);
  }, []);
}
