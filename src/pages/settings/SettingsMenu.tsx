import type { ReactNode } from "react";

/** One page of Settings, as the menu shows it. */
export interface SettingsMenuEntry<Id extends string> {
  id: Id;
  label: string;
  icon: ReactNode;
  /** What the page holds. The menu gives it as the entry's title. */
  description: string;
}

/** Pages listed together under a quiet heading. */
export interface SettingsMenuGroup<Id extends string> {
  title: string;
  pages: readonly Id[];
}

/**
 * The side menu of Settings in UI 2.0: one line per page, under headings. It
 * lists only the pages in `entries`, and leaves out a group that has none.
 */
export function SettingsMenu<Id extends string>({
  groups,
  entries,
  active,
  onSelect,
}: {
  groups: readonly SettingsMenuGroup<Id>[];
  entries: readonly SettingsMenuEntry<Id>[];
  active: Id;
  onSelect: (id: Id) => void;
}) {
  const shown = groups
    .map(({ title, pages }) => ({
      title,
      entries: pages.flatMap((id) => entries.filter((entry) => entry.id === id)),
    }))
    .filter((group) => group.entries.length > 0);

  return (
    <nav aria-label="Settings" className="w-52 flex-shrink-0 overflow-y-auto border-r border-line px-2 py-4 custom-scrollbar">
      {shown.map((group) => (
        <section key={group.title} aria-label={group.title} className="mb-4 last:mb-0">
          <h2 className="mb-1 px-2.5 text-[11px] font-medium text-text-subtle">{group.title}</h2>
          {group.entries.map(({ id, label, icon, description }) => (
            <button
              key={id}
              type="button"
              onClick={() => onSelect(id)}
              title={description}
              aria-current={active === id ? "page" : undefined}
              className={`flex h-[30px] w-full items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] transition-colors ${
                active === id ? "bg-selected font-medium text-text-base" : "text-text-muted hover:bg-hovered hover:text-text-base"
              }`}
            >
              <span aria-hidden="true" className="shrink-0 text-text-subtle">
                {icon}
              </span>
              {label}
            </button>
          ))}
        </section>
      ))}
    </nav>
  );
}
