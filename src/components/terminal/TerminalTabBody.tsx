import { AlertCircle } from "lucide-react";
import { useTerminal, type TerminalTab } from "./TerminalContext";
import TerminalView from "./TerminalView";

/**
 * What one terminal shows: its screen, a note while it starts, or why it
 * could not start. Fills its positioned parent. Keep it mounted while the
 * terminal is out of view, with `visible` false, so its scrollback is kept.
 */
export default function TerminalTabBody({ tab, visible }: { tab: TerminalTab; visible: boolean }) {
  const { focusRequest } = useTerminal();
  if (tab.error !== null) {
    return visible ? (
      <div className="absolute inset-0 flex items-start gap-2 p-4 text-[12px] text-danger">
        <AlertCircle size={14} className="mt-0.5 shrink-0" />
        <span className="min-w-0 break-words">{tab.error}</span>
      </div>
    ) : null;
  }
  if (tab.terminalId === null) {
    return visible ? (
      <p className="absolute inset-0 p-4 text-[12px] text-text-muted">{tab.command === null ? "Starting the shell…" : "Starting the command…"}</p>
    ) : null;
  }
  return (
    <TerminalView terminalId={tab.terminalId} visible={visible} focusNonce={focusRequest?.key === tab.key ? focusRequest.nonce : null} exit={tab.exit} command={tab.command} />
  );
}
