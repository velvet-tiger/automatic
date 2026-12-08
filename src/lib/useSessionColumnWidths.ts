import { useEffect, useState, type Dispatch, type SetStateAction } from "react";
import { DEFAULT_SESSION_COLUMN_WIDTHS, parseSessionColumnWidths, type SessionColumnWidths } from "./sessionColumns";

/** Where the Workspace sessions column widths are kept between launches. */
export const SESSION_COLUMNS_STORAGE_KEY = "automatic.sessionColumns";

function loadWidths(): SessionColumnWidths {
  try {
    return parseSessionColumnWidths(localStorage.getItem(SESSION_COLUMNS_STORAGE_KEY));
  } catch (err) {
    // Storage that cannot be read only costs the saved widths for this launch.
    console.warn("[agent-sessions] could not read the column widths", err);
    return { ...DEFAULT_SESSION_COLUMN_WIDTHS };
  }
}

/**
 * The Workspace sessions column widths. The widths load from storage on the
 * first render and save again after each change, so a drag survives a restart.
 *
 * @returns the current widths and a setter for them
 */
export function useSessionColumnWidths(): [SessionColumnWidths, Dispatch<SetStateAction<SessionColumnWidths>>] {
  const [widths, setWidths] = useState<SessionColumnWidths>(loadWidths);

  useEffect(() => {
    try {
      localStorage.setItem(SESSION_COLUMNS_STORAGE_KEY, JSON.stringify(widths));
    } catch (err) {
      // The widths still apply for this launch.
      console.warn("[agent-sessions] could not save the column widths", err);
    }
  }, [widths]);

  return [widths, setWidths];
}
