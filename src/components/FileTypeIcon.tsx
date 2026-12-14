import { useEffect, useState, useSyncExternalStore } from "react";
import { BUNDLED_ICON_MANIFEST, resolveFileIcon, type IconVariant } from "../lib/fileIcons";
import { isLightColour } from "./terminal/terminalTheme";

// Each SVG loads on first use, so a reply fetches only the icons it shows.
// The files are bundled with the app; no icon comes from a remote URL. Folder
// icons are left out: no file resolves to one.
const ICON_LOADERS = import.meta.glob<string>(
  ["../../node_modules/material-icon-theme/icons/*.svg", "!../../node_modules/material-icon-theme/icons/folder*.svg"],
  {
    query: "?url",
    import: "default",
  },
);

/** SVG file name, such as `typescript.svg`, to the loader of its bundled URL. */
const LOADERS_BY_FILE = new Map(
  Object.entries(ICON_LOADERS).map(([path, load]) => [path.slice(path.lastIndexOf("/") + 1), load]),
);

/** URLs already loaded, so a chip that mounts again shows its icon at once. */
const loadedUrls = new Map<string, string>();

// ── Light or dark ─────────────────────────────────────────────────────────────
// applyTheme sets `data-theme` on the root element for every theme but the
// default dark one. Themes have no light or dark flag, so the input
// background colour decides, as it does for the terminal.

let currentVariant: IconVariant | null = null;
const variantListeners = new Set<() => void>();
let themeObserver: MutationObserver | null = null;

function readVariant(): IconVariant {
  const background = getComputedStyle(document.documentElement).getPropertyValue("--bg-input").trim();
  return isLightColour(background) ? "light" : "dark";
}

function subscribeVariant(listener: () => void): () => void {
  variantListeners.add(listener);
  if (themeObserver === null) {
    // The theme may have changed while nothing listened.
    currentVariant = readVariant();
    themeObserver = new MutationObserver(() => {
      const next = readVariant();
      if (next === currentVariant) return;
      currentVariant = next;
      variantListeners.forEach((notify) => notify());
    });
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  }
  return () => {
    variantListeners.delete(listener);
    if (variantListeners.size === 0 && themeObserver !== null) {
      themeObserver.disconnect();
      themeObserver = null;
    }
  };
}

function variantSnapshot(): IconVariant {
  if (currentVariant === null) currentVariant = readVariant();
  return currentVariant;
}

/** Whether the current theme is light or dark. One shared observer serves every chip. */
function useIconVariant(): IconVariant {
  return useSyncExternalStore(subscribeVariant, variantSnapshot);
}

// ── Component ─────────────────────────────────────────────────────────────────

const SIZE = 14;

/**
 * The file-type icon for `fileName`, from material-icon-theme, sized to sit
 * inline with 13px text. Decorative: screen readers skip it, because the file
 * name is next to it. An empty box of the same size holds the space while the
 * icon loads, so text does not shift.
 */
export function FileTypeIcon({ fileName }: { fileName: string }) {
  const variant = useIconVariant();
  const iconFile = BUNDLED_ICON_MANIFEST.iconFiles.get(resolveFileIcon(fileName, variant, BUNDLED_ICON_MANIFEST));
  // Bumped when an icon finishes loading, so the chip renders again and reads it from the cache.
  const [, setLoadCount] = useState(0);

  useEffect(() => {
    if (iconFile === undefined || loadedUrls.has(iconFile)) return;
    const load = LOADERS_BY_FILE.get(iconFile);
    if (load === undefined) {
      console.warn(`[file-icons] ${iconFile} is in the manifest but not in the bundled icons`);
      return;
    }
    let live = true;
    load().then(
      (loaded) => {
        loadedUrls.set(iconFile, loaded);
        if (live) setLoadCount((n) => n + 1);
      },
      (e: unknown) => console.warn(`[file-icons] could not load ${iconFile}`, e),
    );
    return () => {
      live = false;
    };
  }, [iconFile]);

  const url = iconFile === undefined ? undefined : loadedUrls.get(iconFile);

  const boxClass = "inline-block shrink-0 align-[-0.15em]";
  if (url === undefined) return <span aria-hidden="true" className={boxClass} style={{ width: SIZE, height: SIZE }} />;
  return <img src={url} alt="" aria-hidden="true" width={SIZE} height={SIZE} className={boxClass} />;
}
