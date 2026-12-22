import { invoke } from "@tauri-apps/api/core";
import { FolderOpen } from "lucide-react";
import { UI2_QUIET_BUTTON } from "../lib/ui2Classes";

/** Library item kinds the backend `reveal_library_item` command accepts. */
export type RevealableKind = "skill" | "subagent" | "command";

/**
 * The name of the system file manager action on this platform: "Show in
 * Finder" on macOS, "Show in Explorer" on Windows, and "Show in folder"
 * elsewhere. Reads the webview's user agent, which names the host OS.
 */
export function showOnDiskLabel(userAgent: string = navigator.userAgent): string {
  if (userAgent.includes("Mac")) return "Show in Finder";
  if (userAgent.includes("Windows")) return "Show in Explorer";
  return "Show in folder";
}

interface ShowOnDiskButtonProps {
  kind: RevealableKind;
  /** The item's library name or machine id. The backend resolves the path. */
  name: string;
  /** Called with a readable message when the file manager cannot be opened. */
  onError: (message: string) => void;
}

/**
 * Header action that shows a library item's file or folder in the system file
 * manager. Only the kind and name cross to the backend, which builds the path
 * and refuses anything outside the library folders.
 */
export function ShowOnDiskButton({ kind, name, onError }: ShowOnDiskButtonProps) {
  const label = showOnDiskLabel();
  const reveal = async () => {
    try {
      await invoke("reveal_library_item", { kind, name });
    } catch (err: unknown) {
      onError(`Could not show '${name}' on disk: ${String(err)}`);
    }
  };
  return (
    <button
      type="button"
      onClick={() => void reveal()}
      className={`flex items-center gap-1.5 px-3 py-1.5 hover:bg-bg-sidebar text-text-muted hover:text-text-base rounded text-[12px] font-medium transition-colors ${UI2_QUIET_BUTTON}`}
      title={`${label}: open the file manager at this item`}
    >
      <FolderOpen size={12} /> {label}
    </button>
  );
}
