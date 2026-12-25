import type { ReactNode } from "react";
import { ErrorNote } from "../../../../../components/integrations/ErrorNote";
import type { ProjectDocs } from "../useProjectDocs";

/**
 * Holds a Documentation tab. The tab shows only once the open project's docs
 * have loaded, because a change made without them would replace the stored
 * ones. While a change is saved, the tab's controls are off.
 *
 * @param hasFolder Without a folder there are no docs, and the tab says so itself.
 * @param onRetry Loads the docs again after a failure.
 */
export function DocsArea({
  projectDocs,
  hasFolder,
  onRetry,
  children,
}: {
  projectDocs: ProjectDocs;
  hasFolder: boolean;
  onRetry: () => void;
  children: ReactNode;
}) {
  const { docs, loadError, saveError, saving, dismissSaveError } = projectDocs;
  if (!hasFolder) return children;
  if (loadError !== null) {
    return <ErrorNote message={`The documentation could not be loaded: ${loadError}`} onRetry={onRetry} />;
  }
  if (docs === null) {
    return (
      <p role="status" className="text-[12px] text-text-muted">
        Loading documentation…
      </p>
    );
  }
  return (
    <div className="space-y-4">
      {saveError !== null && (
        <ErrorNote message={`The documentation could not be saved: ${saveError}`} onDismiss={dismissSaveError} />
      )}
      <fieldset disabled={saving} className="m-0 min-w-0 border-0 p-0">
        {children}
      </fieldset>
    </div>
  );
}
