import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { Shield } from "lucide-react";
import {
  modeLabel,
  modesFor,
  modeToneClass,
  PERMISSION_MODES,
  type AgentId,
  type PermissionMode,
} from "../../../lib/agentSessions";
import { FooterSelect } from "../../../components/FooterSelect";

const ALLOW_ALL_WARNING =
  "Allow all lets the agent run any command and change any file without asking. " +
  "Claude Code's permission checks and Codex's sandbox are both off. " +
  "Use it only in a folder you can restore.";

const CURSOR_ALLOW_ALL_WARNING =
  "Allow all lets Cursor run any command and change any file without asking. " +
  "Cursor still asks, and Automatic answers Allow for you and notes each one in the chat. " +
  "Use it only in a folder you can restore.";

/** The modes offered when no agent is given: every mode an agent shares, so not Read only. */
const SHARED_MODES = PERMISSION_MODES.filter((m) => m !== "readOnly");

/**
 * The permission mode picker for the message box footer. Auto shows in the
 * warning colour and Allow all in the danger colour. The first time Allow
 * all is picked, the user confirms it; `onChange` runs only after that.
 * With `offerAllowAll` false, Allow all is not in the list, as for a
 * default that every new session would start with. With `agent` set, only
 * that agent's modes are offered; without it, the modes every agent shares.
 */
export default function ModeSelect({
  value,
  onChange,
  disabled = false,
  confirmed = false,
  offerAllowAll = true,
  agent,
}: {
  value: PermissionMode;
  onChange: (mode: PermissionMode) => void;
  disabled?: boolean;
  /** Allow all was already confirmed for this session. */
  confirmed?: boolean;
  /** Offer Allow all. Off for defaults, which must never start with checks off. */
  offerAllowAll?: boolean;
  /** The agent whose modes to offer. */
  agent?: AgentId;
}) {
  const [allowAllConfirmed, setAllowAllConfirmed] = useState(confirmed);

  const pick = async (mode: PermissionMode) => {
    if (mode === "allowAll" && !allowAllConfirmed) {
      let ok = false;
      try {
        ok = await ask(agent === "cursor" ? CURSOR_ALLOW_ALL_WARNING : ALLOW_ALL_WARNING, {
          title: "Allow all?",
          kind: "warning",
          okLabel: "Allow all",
          cancelLabel: "Cancel",
        });
      } catch (e: unknown) {
        // Without an answer the mode stays as it is.
        console.warn("[agent-sessions] could not ask to confirm Allow all", e);
      }
      if (!ok) return;
      setAllowAllConfirmed(true);
    }
    onChange(mode);
  };

  return (
    <FooterSelect
      label="Permission mode"
      align="end"
      icon={<Shield size={13} className="shrink-0" />}
      value={value}
      options={(agent ? modesFor(agent) : SHARED_MODES).filter((m) => offerAllowAll || m !== "allowAll").map((m) => ({
        value: m,
        label: modeLabel(m),
      }))}
      onChange={(mode) => void pick(mode)}
      disabled={disabled}
      // In a narrow message box the shield and its colour stand for the mode.
      valueClassName="@max-[440px]/composer:sr-only @max-[340px]/composer:[&+svg]:hidden"
      // The mode is short and its colour carries meaning, so it never truncates.
      className={`shrink-0 ${modeToneClass(value)} ${value === "auto" ? "ui2:text-warning-text" : ""}`}
    />
  );
}
