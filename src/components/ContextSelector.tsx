import { BookMarked, Check } from "lucide-react";
import type { Context } from "../pages/workspace/contexts/types";
import { UI2_PANEL_BOX, UI2_PANEL_COUNT, UI2_PANEL_HEADING } from "../lib/ui2Classes";

/**
 * The contexts a profile provides. Projects that use the profile let their
 * agents read these. A slug the Library no longer has stays listed, so it
 * can be removed.
 */
export function ContextSelector({
  selected,
  available,
  onChange,
}: {
  selected: string[];
  available: Context[];
  onChange: (next: string[]) => void;
}) {
  const known = new Set(available.map((c) => c.slug));
  const missing = selected.filter((slug) => !known.has(slug));
  const toggle = (slug: string) =>
    onChange(selected.includes(slug) ? selected.filter((s) => s !== slug) : [...selected, slug]);
  const chip = (slug: string, label: string, isSelected: boolean, title?: string) => (
    <button
      key={slug}
      onClick={() => toggle(slug)}
      title={title}
      aria-pressed={isSelected}
      className={`px-2.5 py-1 text-[12px] rounded border transition-colors flex items-center gap-1.5 ${
        isSelected
          ? "bg-bg-sidebar border-brand/40 font-medium text-text-base ui2-panel:bg-selected"
          : `bg-bg-sidebar border-border-strong/40 text-text-muted hover:text-text-base hover:border-border-strong ${UI2_PANEL_BOX}`
      }`}
    >
      <BookMarked size={10} className={isSelected ? "text-brand ui2-panel:text-text-subtle" : ""} />
      {label}
      {isSelected && <Check size={10} className="text-brand ui2-panel:text-text-subtle" />}
    </button>
  );

  return (
    <div>
      <div className="flex items-center gap-2 mb-2">
        <BookMarked size={12} className="text-accent-hover ui2-panel:text-text-subtle" />
        <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PANEL_HEADING}`}>Contexts</span>
        {selected.length > 0 && (
          <span className={`text-[10px] text-accent-hover bg-accent-hover/10 px-1.5 py-0.5 rounded ${UI2_PANEL_COUNT}`}>
            {selected.length}
          </span>
        )}
      </div>
      {available.length > 0 || missing.length > 0 ? (
        <div className="flex flex-wrap gap-1.5">
          {available.map((c) => chip(c.slug, c.display_name || c.slug, selected.includes(c.slug), c.description || undefined))}
          {missing.map((slug) => chip(slug, slug, true, "This context no longer exists in the Library."))}
        </div>
      ) : (
        <p className="text-[11px] text-text-muted italic">
          No contexts created yet. Create contexts in the Library to attach them here.
        </p>
      )}
    </div>
  );
}
