import SessionChangesSection from "../changes/SessionChangesSection";
import { useRail } from "./RailContext";

/** The Changes panel: the files this session changed. Opens from its chip, or pins into the sidebar. */
export function ChangesPanel() {
  const { sessionId, projectKey, repositories, turnActive } = useRail();
  return <SessionChangesSection sessionId={sessionId} projectKey={projectKey} repositories={repositories} turnActive={turnActive} />;
}
