import { Trash2 } from "lucide-react";
import { ErrorNote } from "../../../../components/integrations/ErrorNote";

/**
 * Shown in place of the editor when a project could not be read. Without its
 * data there is nothing to edit, so the only actions are to read it again and
 * to remove it from Automatic.
 */
export function ProjectReadFailure({
  name,
  error,
  onRetry,
  onRemove,
}: {
  name: string;
  error: string;
  onRetry: () => void;
  onRemove: () => void;
}) {
  return (
    <div className="space-y-4 px-6 pt-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="min-w-0 truncate text-[16px] font-semibold text-text-base">{name}</h1>
        <button
          type="button"
          onClick={onRemove}
          className="flex flex-shrink-0 items-center gap-1.5 rounded bg-bg-input px-3 py-1 text-[12px] font-medium text-text-base transition-colors hover:bg-danger/10 hover:text-danger"
        >
          <Trash2 size={12} aria-hidden="true" /> Remove project
        </button>
      </div>
      <ErrorNote message={`This project could not be read: ${error}`} onRetry={onRetry} />
    </div>
  );
}
