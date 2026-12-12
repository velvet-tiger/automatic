import { useCallback, useEffect, useRef, useState } from "react";
import { areaToOpen, DEFAULT_PROJECT_AREA, loadLastAreas, saveLastArea, type AreaRequest, type ProjectArea } from "./projectAreas";

/** The open project in the Workspace and the area it shows. */
export interface ProjectAreaControl {
  /** The local_key of the open project, or null on the front page. It keeps its value while another section is in front. */
  openKey: string | null;
  /** The area chosen for the open project. See `shownArea` for what shows while agents are off. */
  area: ProjectArea;
  /** The project page reports the project it opened, or null when it shows the front page. */
  projectOpened: (key: string | null) => void;
  /**
   * Show `area` for the project `key`. When that project is already open on
   * a showing project page, the area changes now. Otherwise it applies when
   * the project page next reports that project open.
   */
  requestArea: (key: string, area: ProjectArea) => void;
}

/**
 * Tracks the open project and its area. A project opens on a requested
 * area, else on the area last used for it (Settings for a new project).
 * The area is saved per project while agents are on. When agents are
 * turned off the area goes back to Settings.
 *
 * @param projectPageShown whether the project page is the tab in front
 * @param agentsEnabled the Enable agents setting, or null while it loads
 */
export function useProjectArea(projectPageShown: boolean, agentsEnabled: boolean | null): ProjectAreaControl {
  const [openKey, setOpenKey] = useState<string | null>(null);
  const [area, setArea] = useState<ProjectArea>(DEFAULT_PROJECT_AREA);
  const requested = useRef<AreaRequest | null>(null);
  // Read inside callbacks, so the callbacks keep one identity.
  const pageShown = useRef(projectPageShown);
  pageShown.current = projectPageShown;
  const openKeyRef = useRef(openKey);
  openKeyRef.current = openKey;

  const projectOpened = useCallback((key: string | null) => {
    setOpenKey(key);
    if (key === null) return;
    setArea(areaToOpen(key, requested.current, loadLastAreas()));
    requested.current = null;
  }, []);

  const requestArea = useCallback((key: string, next: ProjectArea) => {
    if (pageShown.current && key === openKeyRef.current) {
      requested.current = null;
      setArea(next);
    } else {
      requested.current = { key, area: next };
    }
  }, []);

  useEffect(() => {
    if (openKey !== null && agentsEnabled === true) saveLastArea(openKey, area);
  }, [openKey, area, agentsEnabled]);

  useEffect(() => {
    if (agentsEnabled === false) setArea("settings");
  }, [agentsEnabled]);

  return { openKey, area, projectOpened, requestArea };
}
