import { setUi2, useUi2 } from "../../lib/ui2";
import { UI2_SETTING_ROW } from "../../lib/ui2Classes";

/** The UI 2.0 checkbox of Settings > Appearance. It applies at once and is kept on this machine. */
export default function Ui2Setting() {
  const on = useUi2();
  return (
    <label className={`flex items-start gap-3 p-4 mb-4 rounded-lg border border-border-strong/40 bg-bg-input-dark cursor-pointer ${UI2_SETTING_ROW} ui2:mb-1 ui2:flex-row-reverse ui2:justify-between ui2:gap-6`}>
      <input
        type="checkbox"
        checked={on}
        onChange={(e) => setUi2(e.target.checked)}
        aria-describedby="ui2-description"
        aria-label="UI 2.0"
        className="mt-0.5 accent-brand"
      />
      <span>
        <span className="block text-[13px] font-medium text-text-base">UI 2.0</span>
        <span id="ui2-description" className="block text-[12px] text-text-muted">
          Preview the new look of Automatic. It is off by default, and you can switch back at any time.
        </span>
      </span>
    </label>
  );
}
