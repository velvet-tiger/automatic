/** A small on/off switch. With `labelShown`, the label is written beside it, so it gets no hover title. */
export default function Switch({
  on,
  label,
  labelShown = false,
  disabled = false,
  onToggle,
}: {
  on: boolean;
  label: string;
  labelShown?: boolean;
  disabled?: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      title={labelShown ? undefined : label}
      disabled={disabled}
      onClick={onToggle}
      className={`relative mt-0.5 h-[17px] w-[30px] shrink-0 rounded-full transition-colors disabled:opacity-50 disabled:cursor-default ${on ? "bg-brand" : "bg-text-muted/40"}`}
    >
      <span
        className={`absolute top-[2px] h-[13px] w-[13px] rounded-full bg-white transition-[left] ${on ? "left-[15px]" : "left-[2px]"}`}
      />
    </button>
  );
}
