import { useEffect, useState } from "react";
import { Cpu, Gauge } from "lucide-react";
import {
  effortLabel,
  effortShortLabel,
  effortsFor,
  fitChoice,
  listModels,
  modelShortLabel,
  type AgentId,
  type ModelChoice,
  type ModelOption,
} from "../../../lib/agentSessions";
import { FooterSelect } from "./Composer";

/**
 * The models `agent` offers. Empty until the list arrives, and if it cannot
 * be read: the pickers then offer only the defaults and the current value.
 */
export function useAgentModels(agent: AgentId): ModelOption[] {
  const [models, setModels] = useState<{ agent: AgentId; list: ModelOption[] } | null>(null);

  useEffect(() => {
    let current = true;
    listModels(agent)
      .then((list) => {
        if (current) setModels({ agent, list });
      })
      .catch((e: unknown) => {
        console.warn(`[agent-sessions] could not list the ${agent} models`, e);
      });
    return () => {
      current = false;
    };
  }, [agent]);

  return models?.agent === agent ? models.list : [];
}

/**
 * The model and effort pickers for the message box footer. The effort
 * picker offers only the levels the chosen model accepts, and is hidden
 * when it accepts none. A value the list does not hold, such as a saved
 * model the list has not loaded yet, still shows as itself.
 *
 * `compact` draws the values as short text with no icons, for the footer
 * of a running session: "Opus 5.5 · M". The menus keep the full labels.
 */
export default function ChoiceSelect({
  models,
  value,
  onChange,
  disabled = false,
  compact = false,
  reportedModel = null,
}: {
  models: ModelOption[];
  value: ModelChoice;
  /** Gets the new choice, with an effort the new model lacks reset. */
  onChange: (choice: ModelChoice) => void;
  disabled?: boolean;
  compact?: boolean;
  /** The model the CLI reported, which "no model chosen" runs. */
  reportedModel?: string | null;
}) {
  const reportedLabel = reportedModel ? modelShortLabel(reportedModel) : null;
  const efforts = effortsFor(models, value.model);
  const modelOptions = [
    { value: "", label: reportedLabel ? `Default (${reportedLabel})` : "Default model" },
    ...models.map((m) => ({ value: m.id, label: m.label })),
  ];
  if (value.model !== null && !models.some((m) => m.id === value.model)) {
    modelOptions.push({ value: value.model, label: modelShortLabel(value.model) });
  }
  const effortOptions = [
    { value: "", label: "Default effort" },
    ...efforts.map((e) => ({ value: e, label: effortLabel(e) })),
  ];
  if (value.effort !== null && !efforts.includes(value.effort)) {
    effortOptions.push({ value: value.effort, label: effortLabel(value.effort) });
  }
  // With no list, nothing can be checked, so the choice passes as it is.
  const fit = (next: ModelChoice) => (models.length === 0 ? next : fitChoice(next, models));

  return (
    <>
      <FooterSelect
        label="Model"
        icon={compact ? undefined : <Cpu size={13} className="shrink-0" />}
        display={compact ? (value.model ? modelShortLabel(value.model) : (reportedLabel ?? "Default")) : undefined}
        value={value.model ?? ""}
        options={modelOptions}
        onChange={(model) => onChange(fit({ ...value, model: model === "" ? null : model }))}
        disabled={disabled}
      />
      {effortOptions.length > 1 && (
        <FooterSelect
          label="Effort"
          icon={compact ? undefined : <Gauge size={13} className="shrink-0" />}
          display={compact ? (value.effort ? effortShortLabel(value.effort) : "Default") : undefined}
          value={value.effort ?? ""}
          options={effortOptions}
          onChange={(effort) => onChange(fit({ ...value, effort: effort === "" ? null : effort }))}
          disabled={disabled}
        />
      )}
    </>
  );
}
