import type { ReactNode } from "react";
import { FooterSelect } from "./FooterSelect";
import { useUi2 } from "../lib/ui2";

/** One choice in a {@link ChoiceSelect}. */
export interface ChoiceSelectOption {
  value: string;
  label: string;
  /** Listed, but cannot be picked. */
  disabled?: boolean;
}

interface ChoiceSelectProps {
  value: string;
  options: ChoiceSelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  /** Lets a `<label htmlFor>` point at the control. */
  id?: string;
  /** Accessible name. UI 2.0 needs one, because its list is named separately from the control. */
  label: string;
  /** Puts `label` on the native select. Leave it off when a visible `<label>` already names it. */
  labelNative?: boolean;
  /** Classes of the native select. */
  selectClassName: string;
  /** Classes that size the UI 2.0 picker in its row. */
  className?: string;
  /** Drawn over the native select, such as its own chevron. */
  adornment?: ReactNode;
}

/**
 * A choice from a short list. It draws a native select in the old look and
 * Automatic's own list in UI 2.0. Both report the same values.
 */
export function ChoiceSelect({
  value,
  options,
  onChange,
  disabled = false,
  id,
  label,
  labelNative = true,
  selectClassName,
  className = "w-full",
  adornment,
}: ChoiceSelectProps) {
  if (useUi2()) {
    return (
      <FooterSelect
        size="field"
        id={id}
        label={label}
        value={value}
        options={options}
        onChange={onChange}
        disabled={disabled}
        className={className}
      />
    );
  }
  return (
    <>
      <select
        id={id}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        disabled={disabled}
        aria-label={labelNative ? label : undefined}
        className={selectClassName}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value} disabled={option.disabled}>
            {option.label}
          </option>
        ))}
      </select>
      {adornment}
    </>
  );
}
