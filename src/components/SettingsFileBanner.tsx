import { uiText } from "../lib/i18n";
/**
 * SettingsFileBanner — shown when Automatic cannot read its settings file.
 *
 * The backend refuses to save settings over a file it cannot parse, so every
 * settings change fails until the file is fixed or reset. Without this banner
 * those failures reach only the console. Reset replaces the file with defaults
 * and keeps a copy beside it as `settings.json.damaged`.
 *
 * The file is checked on mount and whenever the window regains focus, so a
 * hand edit that fixes it clears the banner.
 */
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { AlertTriangle } from "lucide-react";

interface SettingsFileBannerProps {
  /** Called after a successful reset, so the app can reload what it read from settings. */
  onReset: () => void;
}

export default function SettingsFileBanner({ onReset }: SettingsFileBannerProps) {
  const [readError, setReadError] = useState<string | null>(null);
  const [resetError, setResetError] = useState<string | null>(null);
  const [resetting, setResetting] = useState(false);

  const check = useCallback(async () => {
    try {
      await invoke("read_settings");
      setReadError(null);
      setResetError(null);
    } catch (e) {
      setReadError(String(e));
    }
  }, []);

  useEffect(() => {
    void check();
    const onFocus = () => void check();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [check]);

  async function reset() {
    const confirmed = await ask(
      uiText("Reset all app settings to their defaults? Automatic keeps a copy of the current file as settings.json.damaged."),
      { title: uiText("Reset App Settings"), kind: "warning" }
    );
    if (!confirmed) return;

    setResetting(true);
    try {
      await invoke("reset_settings");
      setReadError(null);
      setResetError(null);
      onReset();
    } catch (e) {
      setResetError(uiText("Automatic could not reset your settings. {0}", String(e)));
    } finally {
      setResetting(false);
    }
  }

  if (readError === null) return null;

  return (
    <div
      role="alert"
      className="flex items-start gap-3 px-4 py-2.5 bg-danger/10 border-b border-danger/30 text-[13px]"
    >
      <AlertTriangle size={13} className="text-danger flex-shrink-0 mt-0.5" />
      <div className="flex-1 min-w-0 text-text-base">
        <p>{uiText("Settings changes cannot be saved until the settings file is fixed or reset.")}</p>
        <p className="text-text-muted break-words">{readError}</p>
        {resetError !== null && <p className="text-danger break-words">{resetError}</p>}
      </div>
      <button
        onClick={reset}
        disabled={resetting}
        className="flex-shrink-0 px-3 py-1 rounded text-[12px] font-medium bg-danger text-white hover:bg-danger-hover transition-colors disabled:opacity-50"
      >
        {uiText("Reset Settings")}
      </button>
    </div>
  );
}
