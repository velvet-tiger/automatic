/**
 * UpdateContext — background auto-update orchestration.
 *
 * Responsibilities:
 *  - Check for updates once per hour while the window is visible.
 *  - Download and install the update silently in the background as soon as
 *    one is found. The Rust `install_app_update` command does the whole flow,
 *    so the app's own signature checks always run before installing.
 *  - Expose `status` so the rest of the UI can react (toast, Settings page).
 *  - When a new update arrives while one is already downloaded, discard the
 *    stale pending object and replace it with the new one.
 *  - Expose `checkAndDownload()` so the Settings page can trigger a manual check.
 *  - Expose `restartApp()` to apply the installed update.
 *
 * States:
 *   "idle"        — no check in progress, no update pending
 *   "checking"    — network call to the update endpoint in progress
 *   "downloading" — update found, download in progress
 *   "ready"       — downloaded and installed, restart needed
 *   "up-to-date"  — check completed, already on latest version
 *   "error"       — check or download failed
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { trackUpdateChecked, trackUpdateInstalled } from "../lib/analytics";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "downloading"
  | "ready"
  | "up-to-date"
  | "error";

export interface UpdateInfo {
  version: string;
  notes?: string;
}

/** Matches `AppUpdateInfo` in src-tauri/src/commands/app_update.rs. */
interface AppUpdateInfo {
  version: string;
  notes: string | null;
}

/** Emitted by `install_app_update` when a newer version is found. */
const UPDATE_FOUND_EVENT = "app-update-found";

function toUpdateInfo(info: AppUpdateInfo): UpdateInfo {
  return { version: info.version, notes: info.notes ?? undefined };
}

interface UpdateContextValue {
  status: UpdateStatus;
  updateInfo: UpdateInfo | null;
  errorMessage: string;
  /** Manually trigger a check + background download. */
  checkAndDownload: () => Promise<void>;
  /** Restart the app to apply an installed update. */
  restartApp: () => void;
}

const CHECK_INTERVAL_MS = 60 * 60 * 1000; // 1 hour

const UpdateContext = createContext<UpdateContextValue | null>(null);

export function useUpdate(): UpdateContextValue {
  const ctx = useContext(UpdateContext);
  if (!ctx) throw new Error("useUpdate must be used inside <UpdateProvider>");
  return ctx;
}

interface UpdateProviderProps {
  children: ReactNode;
}

export function UpdateProvider({ children }: UpdateProviderProps) {
  const [status, setStatus] = useState<UpdateStatus>("idle");
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [errorMessage, setErrorMessage] = useState("");

  // Guard against concurrent calls (e.g. manual + automatic firing together).
  const checkInProgressRef = useRef(false);

  const checkAndDownload = useCallback(async () => {
    if (checkInProgressRef.current) return;
    checkInProgressRef.current = true;

    setStatus("checking");
    setErrorMessage("");

    try {
      // Checks, downloads, verifies and installs. The found event moves the
      // status to "downloading" while the command runs.
      const installed = await invoke<AppUpdateInfo | null>("install_app_update");

      if (!installed) {
        setStatus("up-to-date");
        trackUpdateChecked("not_available");
        return;
      }

      setUpdateInfo(toUpdateInfo(installed));
      setStatus("ready");
      trackUpdateInstalled(installed.version);
    } catch (e) {
      setErrorMessage(String(e));
      setStatus("error");
      trackUpdateChecked("error");
    } finally {
      checkInProgressRef.current = false;
    }
  }, []);

  // A newer version was found and its download has started.
  useEffect(() => {
    const unlisten = listen<AppUpdateInfo>(UPDATE_FOUND_EVENT, (event) => {
      setUpdateInfo(toUpdateInfo(event.payload));
      setStatus("downloading");
      trackUpdateChecked("available");
    });
    return () => {
      unlisten.then((stop) => stop());
    };
  }, []);

  const restartApp = useCallback(() => {
    invoke("restart_app");
  }, []);

  // ── Hourly check while the window is visible ──────────────────────────────

  useEffect(() => {
    // Run an initial check shortly after mount (give the app 5 s to settle).
    const initialTimer = setTimeout(() => {
      checkAndDownload();
    }, 5_000);

    // Then check every hour.
    const interval = setInterval(() => {
      // Only run when the document is visible (app window in foreground).
      if (document.visibilityState === "visible") {
        checkAndDownload();
      }
    }, CHECK_INTERVAL_MS);

    return () => {
      clearTimeout(initialTimer);
      clearInterval(interval);
    };
  }, [checkAndDownload]);

  // Also re-check when the window regains visibility, but only if the last
  // successful check was more than an hour ago.
  const lastCheckTimeRef = useRef<number>(0);

  useEffect(() => {
    function handleVisibilityChange() {
      if (document.visibilityState !== "visible") return;
      if (checkInProgressRef.current) return;
      // Skip if we already checked within the last hour.
      if (Date.now() - lastCheckTimeRef.current < CHECK_INTERVAL_MS) return;
      checkAndDownload();
    }

    document.addEventListener("visibilitychange", handleVisibilityChange);
    return () =>
      document.removeEventListener("visibilitychange", handleVisibilityChange);
  }, [checkAndDownload]);

  // Record the time of the last completed check.
  useEffect(() => {
    if (status === "up-to-date" || status === "ready" || status === "error") {
      lastCheckTimeRef.current = Date.now();
    }
  }, [status]);

  return (
    <UpdateContext.Provider
      value={{ status, updateInfo, errorMessage, checkAndDownload, restartApp }}
    >
      {children}
    </UpdateContext.Provider>
  );
}
