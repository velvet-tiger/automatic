import { uiText } from "../lib/i18n";
// Controls for committing Automatic's changes after a sync. The global
// default lives in settings (`auto_commit_default`); a project can choose its
// own, stored only on this machine (`local_auto_commit`).

import { FooterSelect } from "./FooterSelect";

interface AutoCommitDefaultToggleProps {
  enabled: boolean;
  onChange: (enabled: boolean) => void;
}

/** The global default, shown on the Settings page. */
export function AutoCommitDefaultToggle({ enabled, onChange }: AutoCommitDefaultToggleProps) {
  return (
    <div className="mb-8">
      <h3 className="text-sm font-medium mb-2 text-text-base">{uiText("Commit Automatic's Changes")}</h3>
      <p className="text-[13px] text-text-muted mb-4 leading-relaxed">
        {uiText("After a sync, commit the files Automatic changed in the project's git repository. Files you changed yourself are left out, except")} <code>.automatic.json</code>{uiText(", which Automatic owns. Git hooks do not run. A project can choose its own setting in its Settings tab.")}
      </p>

      <button
        role="switch"
        aria-checked={enabled}
        aria-label={uiText("Commit Automatic's changes by default")}
        onClick={() => onChange(!enabled)}
        className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${
          enabled
            ? "border-brand bg-brand/10"
            : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
        }`}
      >
        <div>
          <div className="text-[13px] font-medium text-text-base">{uiText("Commit Automatic's changes")}</div>
          <div className="text-[12px] text-text-muted">
            {enabled
              ? uiText("On. Each sync commits the files it changed.")
              : uiText("Off. Automatic leaves its changes for you to commit.")}
          </div>
        </div>

        <div
          className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors ${
            enabled ? "bg-brand" : "bg-surface-active"
          }`}
        >
          <div
            className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
              enabled ? "left-5" : "left-0.5"
            }`}
          />
        </div>
      </button>
    </div>
  );
}

type Choice = "default" | "on" | "off";

function choiceOf(value: boolean | null | undefined): Choice {
  if (value === true) return "on";
  if (value === false) return "off";
  return "default";
}

function valueOf(choice: Choice): boolean | null {
  if (choice === "on") return true;
  if (choice === "off") return false;
  return null;
}

interface AutoCommitProjectSettingProps {
  /** The project's own choice. `null` or `undefined` follows the global default. */
  value: boolean | null | undefined;
  /** The global default, or `null` while it is loading or unknown. */
  globalDefault: boolean | null;
  disabled?: boolean;
  onChange: (value: boolean | null) => void;
}

/** The per-project choice, shown in the project's Settings tab. */
export function AutoCommitProjectSetting({
  value,
  globalDefault,
  disabled = false,
  onChange,
}: AutoCommitProjectSettingProps) {
  const defaultLabel =
    globalDefault === null ? "Follow global setting" : `Follow global setting (${globalDefault ? "On" : "Off"})`;
  const options: { value: Choice; label: string }[] = [
    { value: "default", label: defaultLabel },
    { value: "on", label: uiText("On") },
    { value: "off", label: uiText("Off") },
  ];

  return (
    <div className="bg-bg-input border border-border-strong/40 rounded-lg">
      <div className="px-4 py-3 flex items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="text-[13px] font-medium text-text-base">{uiText("Commit Automatic's changes")}</div>
          <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
            {uiText("After a sync, commit the files Automatic changed. Files you changed yourself are left out, except")}{" "}
            <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic.json</code>{uiText(", which Automatic owns. Git hooks do not run. This applies on this computer only.")}
          </div>
        </div>
        <div className="flex-shrink-0 rounded border border-border-strong/30 bg-bg-sidebar text-[12px] text-text-base">
          <FooterSelect<Choice>
            label={uiText("Commit Automatic's changes")}
            value={choiceOf(value)}
            options={options}
            disabled={disabled}
            align="end"
            onChange={(choice) => onChange(valueOf(choice))}
          />
        </div>
      </div>
    </div>
  );
}
