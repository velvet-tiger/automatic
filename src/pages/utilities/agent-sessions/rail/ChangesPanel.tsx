import ChangesSection from "../changes/ChangesSection";
import { useRail } from "./RailContext";

/** The Changes panel: the files this session changed. Opens from its chip, or pins into the sidebar. */
export function ChangesPanel() {
  const { sessionId, turnActive } = useRail();
  return <ChangesSection sessionId={sessionId} turnActive={turnActive} />;
}
