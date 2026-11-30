/**
 * The `groups-updated` window event tells every page that groups changed.
 * A rename adds `detail.renamed`, so a page that holds a group name (the
 * Projects filter, the sidebar's collapsed groups) can follow the group.
 */

export interface GroupRenamed {
  from: string;
  to: string;
}

/** Announce that groups changed. Pass `renamed` after a rename. */
export function emitGroupsUpdated(renamed?: GroupRenamed): void {
  window.dispatchEvent(new CustomEvent("groups-updated", renamed ? { detail: { renamed } } : undefined));
}

/** The rename a `groups-updated` event carries, or null for any other change. */
export function groupRenamedIn(event: Event): GroupRenamed | null {
  if (!(event instanceof CustomEvent)) return null;
  const renamed: unknown = event.detail?.renamed;
  if (typeof renamed !== "object" || renamed === null) return null;
  const { from, to } = renamed as Record<string, unknown>;
  return typeof from === "string" && typeof to === "string" ? { from, to } : null;
}
