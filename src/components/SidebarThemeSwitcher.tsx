import { useCallback, useEffect, useRef, useState } from "react";
import { ChevronDown, Palette } from "lucide-react";
import { availableThemes, getStoredTheme, onThemeChanged, setStoredTheme, Theme } from "../lib/theme";
import { useDismiss } from "../lib/useDismiss";
import { useUi2 } from "../lib/ui2";

/** "System" follows the OS and is not in THEMES, so it gets its own entry. */
const SYSTEM_OPTION = {
  id: "system" as Theme,
  name: "System",
  colors: { primary: "#71717a" },
};

/**
 * The theme picker at the foot of the sidebar. Its list opens upwards.
 *
 * UI 2.0 shows a palette icon button instead of the full-width row. The list
 * then opens over the nearest positioned parent, the footer row, because the
 * button is too narrow to hold it.
 */
export function SidebarThemeSwitcher() {
  const ui2 = useUi2();
  const root = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [activeTheme, setActiveTheme] = useState<Theme>(getStoredTheme);

  useEffect(() => onThemeChanged(setActiveTheme), []);

  const close = useCallback(() => setOpen(false), []);
  useDismiss(root, ui2 && open, close);

  // Worked out on each render so seasonal themes appear and drop out as the month changes.
  const options: { id: Theme; name: string; colors: { primary: string } }[] = [
    SYSTEM_OPTION,
    ...availableThemes(new Date()),
  ];
  const current = options.find((t) => t.id === activeTheme) ?? SYSTEM_OPTION;

  return (
    <div ref={root} className={ui2 ? "ml-auto font-normal" : "px-3 pt-3 pb-1 relative"}>
      {ui2 ? (
        <button
          type="button"
          onClick={() => setOpen((o) => !o)}
          aria-label={`Theme: ${current.name}`}
          aria-expanded={open}
          title={`Theme: ${current.name}`}
          className={`flex h-[26px] w-[26px] items-center justify-center rounded-md transition-colors hover:bg-hovered hover:text-text-base ${
            open ? "bg-selected text-text-base" : "text-text-subtle"
          }`}
        >
          <Palette size={14} />
        </button>
      ) : (
        <button
          onClick={() => setOpen((o) => !o)}
          className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors"
        >
          <span
            className="w-2.5 h-2.5 rounded-full shrink-0"
            style={{ backgroundColor: current.colors.primary }}
          />
          <span className="flex-1 text-left">{current.name}</span>
          <ChevronDown size={12} className={`transition-transform ${open ? "rotate-180" : ""}`} />
        </button>
      )}
      {open && (
        <div className="absolute bottom-full left-3 right-3 mb-1 rounded-md overflow-hidden bg-bg-input border border-border-strong/40 ui2:left-2 ui2:right-2 ui2:mb-0 ui2:border-line ui2:shadow-lg">
          {options.map((t) => (
            <button
              key={t.id}
              onClick={() => {
                setStoredTheme(t.id);
                setOpen(false);
              }}
              className={`w-full flex items-center gap-2.5 px-3 py-1.5 text-[13px] transition-colors ${
                t.id === activeTheme
                  ? "text-text-base bg-bg-sidebar ui2:bg-selected"
                  : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:hover:bg-hovered"
              }`}
            >
              <span
                className="w-2.5 h-2.5 rounded-full shrink-0"
                style={{ backgroundColor: t.colors.primary }}
              />
              {t.name}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
