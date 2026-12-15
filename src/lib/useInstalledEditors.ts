import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** An editor `check_installed_editors` knows about. */
export interface EditorInfo {
  id: string;
  label: string;
  installed: boolean;
}

/** The editors installed on this machine, and their app icons. */
export interface InstalledEditors {
  /** Installed editors only, in the backend's order. */
  editors: EditorInfo[];
  /** Data URIs by editor id. An editor without one draws a fallback icon. */
  iconPaths: Record<string, string>;
}

/**
 * Load the installed editors once, then their app icons, for "Open in"
 * menus. Both start empty. A failed load leaves the menu without editors,
 * and a failed icon leaves that editor on its fallback icon, so neither
 * blocks the screen.
 */
export function useInstalledEditors(): InstalledEditors {
  const [editors, setEditors] = useState<EditorInfo[]>([]);
  const [iconPaths, setIconPaths] = useState<Record<string, string>>({});

  useEffect(() => {
    let cancelled = false;
    invoke<EditorInfo[]>("check_installed_editors")
      .then((all) => {
        if (cancelled) return;
        setEditors(all.filter((e) => e.installed));
        // Icons for every known editor: an installed editor whose CLI was
        // missing can still have its .icns on disk.
        Promise.all(
          all.map((e) =>
            invoke<string>("get_editor_icon", { editorId: e.id })
              .then((path) => ({ id: e.id, path }))
              // No icon file: the editor keeps its fallback icon.
              .catch(() => null),
          ),
        ).then((results) => {
          if (cancelled) return;
          const paths: Record<string, string> = {};
          for (const r of results) {
            if (r) paths[r.id] = r.path;
          }
          setIconPaths(paths);
        });
      })
      .catch((err: unknown) => {
        console.error("[automatic] could not list the installed editors:", err);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return { editors, iconPaths };
}
