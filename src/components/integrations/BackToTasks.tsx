import { useCallback, useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { loadProjectSummaries } from "../../lib/projectIdentity";
import { ROW_BUTTON } from "./styles";

/**
 * Whether the project is still registered. A failed read says nothing about
 * the project, so it counts as registered.
 */
async function isRegistered(projectKey: string): Promise<boolean> {
  try {
    return (await loadProjectSummaries()).some((project) => project.local_key === projectKey);
  } catch {
    return true;
  }
}

/**
 * Goes back to the project the user came from to add a key. It shows only
 * while that project exists, and looks again when pressed.
 */
export function BackToTasks({ projectKey, onBack }: { projectKey: string; onBack: () => void }) {
  const [exists, setExists] = useState(false);
  const look = useCallback(async () => {
    const found = await isRegistered(projectKey);
    setExists(found);
    return found;
  }, [projectKey]);
  useEffect(() => void look(), [look]);

  if (!exists) return null;
  return (
    <button
      type="button"
      onClick={() => void look().then((found) => found && onBack())}
      className={`flex items-center gap-1.5 ${ROW_BUTTON}`}
    >
      <ArrowLeft size={12} /> Back to Tasks
    </button>
  );
}
