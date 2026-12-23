// Controls for the experimental rules folder mode (VEL-77). With the mode
// on, sync writes each rule to `.automatic/rules/` and the instruction files
// list those files instead of holding the rules.

import {
  UI2_SETTING_HEADING,
  UI2_SETTING_ROW,
  UI2_SETTING_SECTION,
  UI2_SETTING_TEXT,
  UI2_SWITCH_OFF,
} from "../lib/ui2Classes";

/** The badge that marks a setting as experimental. */
export function ExperimentalBadge() {
  return (
    <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-warning/15 text-warning border border-warning/30 ui2:text-warning-text">
      Experimental
    </span>
  );
}

interface RulesFolderDefaultToggleProps {
  enabled: boolean;
  onChange: (enabled: boolean) => void;
}

/** The global default, shown on the Settings page. */
export function RulesFolderDefaultToggle({ enabled, onChange }: RulesFolderDefaultToggleProps) {
  return (
    <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
      <div className="flex items-center gap-2 mb-2">
        <h3 className={`text-sm font-medium text-text-base ${UI2_SETTING_HEADING}`}>Rules Folder</h3>
        <ExperimentalBadge />
      </div>
      <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
        Save each rule as its own file in the project&apos;s <code>.automatic/rules/</code> folder.
        Instruction files such as <code>AGENTS.md</code> then list those files and tell the agent to
        always read them. Claude Code keeps using <code>.claude/rules/</code> when that option is on.
        A project can choose its own setting in its Settings tab. Projects that use this default change
        on their next sync.
      </p>

      <button
        role="switch"
        aria-checked={enabled}
        aria-label="Write rules to a rules folder by default"
        onClick={() => onChange(!enabled)}
        className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${UI2_SETTING_ROW} ${
          enabled
            ? "border-brand bg-brand/10"
            : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
        }`}
      >
        <div>
          <div className="text-[13px] font-medium text-text-base">Write rules to a rules folder</div>
          <div className="text-[12px] text-text-muted">
            {enabled
              ? "On. Rules are saved in .automatic/rules/ and listed in instruction files."
              : "Off. Rules are written into the instruction files."}
          </div>
        </div>

        <div
          className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors ${
            enabled ? "bg-brand" : `bg-surface-active ${UI2_SWITCH_OFF}`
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

interface RulesFolderProjectSettingProps {
  /** The project's own setting. `undefined` follows the global default. */
  value: boolean | undefined;
  /** The global default, or `null` while it is loading or unknown. */
  globalDefault: boolean | null;
  disabled?: boolean;
  onChange: (value: boolean | undefined) => void;
}

interface Choice {
  label: string;
  value: boolean | undefined;
}

/** The per-project choice, shown in the project's Settings tab. */
export function RulesFolderProjectSetting({
  value,
  globalDefault,
  disabled = false,
  onChange,
}: RulesFolderProjectSettingProps) {
  const defaultLabel =
    globalDefault === null ? "Use default" : `Use default (${globalDefault ? "On" : "Off"})`;
  const choices: Choice[] = [
    { label: defaultLabel, value: undefined },
    { label: "On", value: true },
    { label: "Off", value: false },
  ];

  return (
    <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
      <div className="px-4 py-3 flex items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-[13px] font-medium text-text-base">
            Rules folder
            <ExperimentalBadge />
          </div>
          <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
            Save each rule as its own file in{" "}
            <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic/rules/</code>. Instruction
            files list those files and tell the agent to always read them. Claude Code keeps using{" "}
            <code className="bg-bg-sidebar px-1 rounded text-[10px]">.claude/rules/</code> when that option
            is on. Saved in{" "}
            <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic.json</code>.
          </div>
        </div>
        <div className="flex gap-1.5 flex-shrink-0" role="radiogroup" aria-label="Rules folder">
          {choices.map((choice) => {
            const selected = value === choice.value;
            return (
              <button
                key={choice.label}
                role="radio"
                aria-checked={selected}
                disabled={disabled}
                onClick={() => {
                  if (!selected) onChange(choice.value);
                }}
                className={`px-3 py-1.5 rounded text-[12px] font-medium border transition-colors whitespace-nowrap disabled:opacity-50 disabled:cursor-not-allowed ${
                  selected
                    ? "bg-brand/10 border-brand/30 text-brand"
                    : "bg-bg-sidebar border-border-strong/30 text-text-muted hover:text-text-base"
                }`}
              >
                {choice.label}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
