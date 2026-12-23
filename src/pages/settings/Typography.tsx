import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { DropdownMenu } from "../../components/DropdownMenu";
import { HighlightedCode } from "../../components/HighlightedCode";
import { fontOptions, setFont, useFont, type FontSlot } from "../../lib/typography";
import {
  UI2_BARE,
  UI2_BOX,
  UI2_BUTTON,
  UI2_SETTING_HEADING,
  UI2_SETTING_SECTION,
  UI2_SETTING_TEXT,
} from "../../lib/ui2Classes";

const PREVIEW_CODE = `export function formatUser(user: User) {
  return \`\${user.name} <\${user.email}>\`; // 0O 1lI
}`;

/**
 * A button that opens a list of fonts for one slot. Each entry is drawn in its
 * own font, so the user can compare them before choosing.
 */
function FontPicker({ slot, label }: { slot: FontSlot; label: string }) {
  const current = useFont(slot);
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div ref={ref} className="relative w-56 flex-shrink-0">
      <button
        type="button"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className={`flex items-center justify-between w-full px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/40 hover:border-border-strong text-[13px] text-text-base transition-colors ${UI2_BUTTON}`}
      >
        <span style={{ fontFamily: current.stack }}>{current.label}</span>
        <ChevronDown size={14} className="text-text-muted" />
      </button>
      {open && (
        <DropdownMenu className="absolute right-0 w-full bg-bg-sidebar border border-border-strong rounded-lg shadow-xl z-50 max-h-72 overflow-y-auto py-1 ui2:border-line">
          <ul role="listbox" aria-label={label}>
            {fontOptions(slot).map((font) => {
              const selected = font.id === current.id;
              return (
                <li key={font.id} role="option" aria-selected={selected}>
                  <button
                    type="button"
                    onClick={() => {
                      setFont(slot, font.id);
                      setOpen(false);
                    }}
                    className="flex items-center justify-between w-full px-3 py-1.5 text-left text-[13px] text-text-base hover:bg-surface-hover"
                  >
                    <span style={{ fontFamily: font.stack }}>{font.label}</span>
                    {selected && <Check size={14} className="text-brand ui2:text-text-subtle" />}
                  </button>
                </li>
              );
            })}
          </ul>
        </DropdownMenu>
      )}
    </div>
  );
}

/** One setting row: a title, a description, a font picker and a preview. */
function FontRow({
  slot,
  title,
  description,
  children,
}: {
  slot: FontSlot;
  title: string;
  description: string;
  children: React.ReactNode;
}) {
  return (
    <div className="p-4 ui2:px-0 ui2:py-3">
      <div className="flex items-start justify-between gap-4 mb-3">
        <div>
          <div className="text-[13px] font-medium text-text-base">{title}</div>
          <div className="text-[12px] text-text-muted">{description}</div>
        </div>
        <FontPicker slot={slot} label={title} />
      </div>
      {children}
    </div>
  );
}

/**
 * The Typography section of Settings > Appearance. Lets the user choose the
 * interface font and the monospace font. Choices apply at once and are kept
 * on this machine.
 */
export default function SettingsTypography() {
  return (
    <div className={`mt-10 ${UI2_SETTING_SECTION}`}>
      <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Typography</h3>
      <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
        Fonts you do not have installed fall back to the default.
      </p>
      <div className={`bg-bg-input border border-border-strong/40 rounded-lg divide-y divide-border-strong/40 ${UI2_BARE} ui2:divide-y-0`}>
        <FontRow slot="interface" title="Interface font" description="Everything outside code.">
          <p className={`px-3 py-2 rounded-md bg-bg-input-dark border border-border-strong/40 text-[13px] text-text-base leading-relaxed ${UI2_BOX}`}>
            Sync the frontend-design skill to every project, then check the Summary tab for drift.
          </p>
        </FontRow>
        <FontRow
          slot="monospace"
          title="Monospace font"
          description="Code blocks, file previews, editors and identifiers."
        >
          <pre className={`px-3 py-2 rounded-md bg-bg-input-dark border border-border-strong/40 font-mono text-[12px] text-text-base leading-relaxed overflow-x-auto whitespace-pre ${UI2_BOX}`}>
            <HighlightedCode code={PREVIEW_CODE} lang="ts" />
          </pre>
        </FontRow>
      </div>
    </div>
  );
}
