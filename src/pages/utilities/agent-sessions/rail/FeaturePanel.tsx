import { uiText } from "../../../../lib/i18n";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { featureInstruction, FEATURE_STATES, featureStateLabel } from "../../../../lib/contextRail";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { FooterSelect } from "../../../../components/FooterSelect";
import { useRail } from "./RailContext";
import { Act, Actions, Item, List, Muted, Note, Sub } from "./ui";

/** States whose features the panel offers to switch to. */
const OPEN_STATES = new Set(["todo", "in_progress", "review"]);

/**
 * The feature this session works on, from the Build plugin. "Tell the
 * agent" asks the agent to read it with its MCP tool. The user can move it
 * to another state, add an update, or switch to another open feature.
 */
export function FeaturePanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const [update, setUpdate] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (rail.features.status === "loading") return <Muted>{uiText("Loading the features")}</Muted>;
  if (rail.features.status === "failed") return <Note tone="error">{uiText("Could not read the features:")} {rail.features.error}</Note>;
  const feature = rail.feature;
  const others = rail.features.value
    .filter((f) => f.id !== feature?.id && OPEN_STATES.has(f.state))
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at));

  const act = async (what: string, action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
      await rail.reloadFeatures();
      return true;
    } catch (e: unknown) {
      setError(uiText("Could not {0}: {1}", what, checkErrorText(e)));
      return false;
    } finally {
      setBusy(false);
    }
  };

  // Acting on the feature keeps it as this session's choice, so moving it
  // out of In Progress does not switch the chip to another feature.
  const move = (state: string) => {
    if (!feature) return;
    rail.chooseFeature(feature.id);
    void act("move the feature", () =>
      invoke("move_feature", { project: rail.projectKey, featureId: feature.id, newState: state, newPosition: 0 }),
    );
  };

  const addUpdate = async () => {
    const content = update.trim();
    if (!feature || content === "") return;
    rail.chooseFeature(feature.id);
    const ok = await act("add the update", () =>
      invoke("add_feature_update", { project: rail.projectKey, featureId: feature.id, content, author: "user" }),
    );
    if (ok) {
      setUpdate("");
      rail.notify("Update added to the feature");
    }
  };

  return (
    <>
      {feature ? (
        <>
          <List label={uiText("Current feature")}>
            <Item title={feature.title} detail={`${featureStateLabel(feature.state)} · ${feature.id}`} />
          </List>
          <Actions>
            <Act
              onClick={() => {
                rail.insert(featureInstruction(feature));
                onDone?.();
              }}
            >
              {uiText("Tell the agent")}
            </Act>
            <FooterSelect
              label={uiText("Feature state")}
              value={feature.state}
              options={FEATURE_STATES.map((st) => ({ value: st.id, label: st.label }))}
              onChange={(state) => move(state)}
              disabled={busy}
              className="text-[11px] text-text-base"
            />
          </Actions>
          <div className="flex gap-1.5 px-2 pb-1.5">
            <input
              value={update}
              onChange={(e) => setUpdate(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void addUpdate();
              }}
              placeholder={uiText("Add an update")}
              aria-label={uiText("Feature update")}
              className="min-w-0 flex-1 px-2 py-1 rounded-md border border-border-strong/40 bg-bg-input text-[12px] text-text-base outline-none placeholder:text-text-muted focus:border-brand"
            />
            <Act onClick={() => void addUpdate()} disabled={busy || update.trim() === ""}>{uiText("Add update")}</Act>
          </div>
        </>
      ) : (
        <Muted>{uiText("No feature is in progress. Pick one below or start one in the project.")}</Muted>
      )}
      {others.length > 0 && (
        <>
          <Sub>{uiText("Other features")}</Sub>
          <List label={uiText("Other features")}>
            {others.map((f) => (
              <Item key={f.id} title={f.title} detail={featureStateLabel(f.state)}>
                <Act aria-label={uiText("Switch to {0}", f.title)} onClick={() => rail.chooseFeature(f.id)}>{uiText("Switch")}</Act>
              </Item>
            ))}
          </List>
        </>
      )}
      {error && <Note tone="error">{error}</Note>}
    </>
  );
}
