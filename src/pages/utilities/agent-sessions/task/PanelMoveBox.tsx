import { MoveBoxRow } from "../../../../plugins/tasks/MoveBoxRow";
import type { SessionGitOrigin } from "../git/SessionGit";
import { useOptionalTaskMoves } from "./useTaskMoves";

export { useOptionalTaskMoves };

/** The box in a merge panel. One that the Next Step bar opened has the bar's own box right above it. */
export function PanelMoveBox({ origin }: { origin: SessionGitOrigin }) {
  const moves = useOptionalTaskMoves();
  if (moves === null || moves.box === null || origin === "bar") return null;
  return <MoveBoxRow box={moves.box} trigger="merge" taskKey={moves.link.key} />;
}
