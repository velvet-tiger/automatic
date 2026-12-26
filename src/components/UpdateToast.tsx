/**
 * UpdateToast — slim banner shown when a background update is ready to apply.
 *
 * Renders inside the main content area (App.tsx) so it is always visible
 * regardless of which tab the user is on. Dismissed automatically when the
 * user restarts or when status changes away from "ready". The user can also
 * dismiss it. The dismissed version is remembered, so the banner returns only
 * when a different version is ready. Settings keeps its own Restart Now button.
 */
import { useState } from "react";
import { RefreshCw, X } from "lucide-react";
import { useUpdate } from "../contexts/UpdateContext";

/** localStorage key holding the version the user last dismissed. */
export const DISMISSED_UPDATE_KEY = "automatic.updateToastDismissedVersion";

/** Reads the dismissed version. Unavailable storage means nothing is dismissed. */
function readDismissedVersion(): string | null {
  try {
    return localStorage.getItem(DISMISSED_UPDATE_KEY);
  } catch {
    // localStorage unavailable: the banner shows again on the next mount.
    return null;
  }
}

/** Saves the dismissed version. Unavailable storage keeps the dismissal for this mount only. */
function writeDismissedVersion(version: string): void {
  try {
    localStorage.setItem(DISMISSED_UPDATE_KEY, version);
  } catch {
    // localStorage unavailable: the in-memory state still hides the banner.
  }
}

export default function UpdateToast() {
  const { status, updateInfo, restartApp } = useUpdate();
  const [dismissed, setDismissed] = useState<string | null>(readDismissedVersion);

  // An unknown version uses an empty key, so it still dismisses.
  const version = updateInfo?.version ?? "";

  if (status !== "ready" || dismissed === version) return null;

  const dismiss = () => {
    writeDismissedVersion(version);
    setDismissed(version);
  };

  return (
    <div className="flex items-center gap-3 px-4 py-2.5 bg-brand/15 border-b border-brand/30 text-[13px]">
      <RefreshCw size={13} className="text-brand flex-shrink-0" />
      <span className="text-text-base flex-1">
        {updateInfo
          ? `Automatic ${updateInfo.version} is ready to install.`
          : "An update is ready to install."}
      </span>
      <button
        onClick={restartApp}
        className="flex-shrink-0 px-3 py-1 rounded text-[12px] font-medium bg-brand text-white hover:bg-brand-hover transition-colors"
      >
        Restart Now
      </button>
      <button
        type="button"
        onClick={dismiss}
        aria-label="Dismiss update notice"
        title="Dismiss"
        className="flex-shrink-0 p-1 rounded text-text-muted hover:text-text-base hover:bg-surface-hover transition-colors"
      >
        <X size={13} />
      </button>
    </div>
  );
}
