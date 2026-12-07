import { useState } from "react";
import { setAgentSessionsEnabled, useAgentSessionsEnabled } from "../../lib/agentSessionsSetting";

/**
 * Settings > Workspace: the beta switch that turns on agent sessions and
 * the Workspace section that holds them.
 */
export default function SettingsWorkspace() {
  const enabled = useAgentSessionsEnabled();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggle = async (value: boolean) => {
    setError(null);
    setSaving(true);
    try {
      await setAgentSessionsEnabled(value);
    } catch (e: unknown) {
      setError(`Could not save the setting: ${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div>
      <h2 className="text-lg font-medium mb-1 text-text-base">Workspace</h2>
      <p className="text-[13px] text-text-muted mb-6">
        Chat with coding agents in your projects, from inside Automatic.
      </p>

      <label className="flex items-start gap-3 p-4 rounded-lg border border-border-strong/40 bg-bg-input cursor-pointer">
        <input
          type="checkbox"
          checked={enabled === true}
          disabled={saving || enabled === null}
          onChange={(e) => void toggle(e.target.checked)}
          className="mt-0.5 h-4 w-4 accent-brand cursor-pointer disabled:cursor-not-allowed"
        />
        <span className="flex-1 min-w-0">
          <span className="flex flex-wrap items-center gap-2">
            <span className="text-[13px] font-medium text-text-base">Enable agents</span>
            <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-brand/15 text-brand border border-brand/30">
              Beta
            </span>
            <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-warning/15 text-warning border border-warning/30">
              Experimental
            </span>
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Adds the Workspace section, where you can chat with Claude Code or Codex in a project's folder. Sessions run
            through the CLI you installed and signed in to, so they use your own Claude or ChatGPT plan. This feature is
            still changing and may not work as expected.
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Turning it off hides Workspace. Your saved sessions are kept.
          </span>
        </span>
      </label>

      {error && <p className="mt-3 text-[13px] text-danger">{error}</p>}
    </div>
  );
}
