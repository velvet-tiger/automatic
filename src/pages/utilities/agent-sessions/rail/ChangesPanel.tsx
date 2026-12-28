import SessionChangesSection from "../changes/SessionChangesSection";
import { useRail } from "./RailContext";

/** The Changes panel: the files this session changed. Opens from its chip, or pins into the sidebar. */
export function ChangesPanel() {
  const { sessionId, projectKey, agent, repositories, turnActive } = useRail();
  return <SessionChangesSection sessionId={sessionId} projectKey={projectKey} agent={agent} repositories={repositories} turnActive={turnActive} />;
}
