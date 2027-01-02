/** The layout Tasks opens in: Table at first, then the one used last. Kept for the whole app. */

export type TaskLayout = "table" | "list" | "board";

export const LAYOUT_STORAGE_KEY = "automatic.tasksLayout";

export function loadTaskLayout(): TaskLayout {
  try {
    const saved = localStorage.getItem(LAYOUT_STORAGE_KEY);
    return saved === "list" || saved === "board" ? saved : "table";
  } catch (error: unknown) {
    console.warn("[tasks] could not read the saved layout", error);
    return "table";
  }
}

export function saveTaskLayout(layout: TaskLayout): void {
  try {
    localStorage.setItem(LAYOUT_STORAGE_KEY, layout);
  } catch (error: unknown) {
    // The layout still applies for this visit.
    console.warn("[tasks] could not save the layout", error);
  }
}
