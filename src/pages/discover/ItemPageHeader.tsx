import type { ReactNode } from "react";
import { ArrowLeft } from "lucide-react";

/** Classes that give a Discover item page its width and margins in UI 2.0. */
export const UI2_ITEM_PAGE = "ui2:mx-auto ui2:w-full ui2:max-w-[960px] ui2:px-6 ui2:pt-4 ui2:pb-10";

/**
 * The top of a Discover item page in UI 2.0: the way back, then the item's
 * icon and title, plain facts about it, and its actions on the right.
 * `status` says the item is already in the Library.
 */
export function ItemPageHeader({
  backLabel,
  onBack,
  icon,
  title,
  facts = [],
  status,
  description,
  actions,
}: {
  backLabel: string;
  onBack: () => void;
  icon?: ReactNode;
  title: string;
  facts?: readonly string[];
  status?: string | null;
  description?: string;
  actions?: ReactNode;
}) {
  return (
    <header className="mb-6 border-b border-line pb-5">
      <button
        type="button"
        onClick={onBack}
        className="-ml-1.5 mb-3 flex h-7 items-center gap-1.5 rounded-lg px-1.5 text-[12px] text-text-subtle transition-colors hover:bg-hovered hover:text-text-base"
      >
        <ArrowLeft size={13} aria-hidden="true" />
        {backLabel}
      </button>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
        {icon && <span className="shrink-0">{icon}</span>}
        <div className="min-w-[200px] flex-1">
          <h1 className="break-words text-[19px] font-semibold leading-tight tracking-tight text-text-base">{title}</h1>
          {(facts.length > 0 || status) && (
            <p className="mt-1 text-[12px] text-text-subtle">
              {facts.join(" · ")}
              {status && (
                <>
                  {facts.length > 0 && " · "}
                  <span className="font-medium text-success-text">{status}</span>
                </>
              )}
            </p>
          )}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {description && (
        <p className="mt-4 max-w-[720px] text-[13px] leading-relaxed text-text-muted">{description}</p>
      )}
    </header>
  );
}
