import { uiText } from "../../../lib/i18n";
import { Eye } from "lucide-react";
import { VERBOSITIES, verbosityLabel, type Verbosity } from "../../../lib/agentSessions";
import { FooterSelect } from "../../../components/FooterSelect";

/**
 * The verbosity picker for the message box footer: show every message, or
 * hide tool calls. It only changes what the panel draws. Only the eye shows;
 * the current choice appears when the menu opens.
 */
export default function VerbositySelect({
  value,
  onChange,
}: {
  value: Verbosity;
  onChange: (verbosity: Verbosity) => void;
}) {
  return (
    <FooterSelect
      label={uiText("Verbosity")}
      align="end"
      icon={<Eye size={13} className="shrink-0" />}
      value={value}
      options={VERBOSITIES.map((v) => ({ value: v, label: verbosityLabel(v) }))}
      onChange={onChange}
      iconOnly
    />
  );
}
