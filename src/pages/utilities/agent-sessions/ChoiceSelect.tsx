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
 *
 * With no model or effort chosen, the footer shows the one the CLI will use
 * (`reportedModel`, `defaultEffort`) when known, and "Default" otherwise.
 */
export default function ChoiceSelect({
  models,
  value,
  onChange,
  disabled = false,
  compact = false,
  reportedModel = null,
  defaultEffort = null,
}: {
  models: ModelOption[];
  value: ModelChoice;
  /** Gets the new choice, with an effort the new model lacks reset. */
  onChange: (choice: ModelChoice) => void;
  disabled?: boolean;
  compact?: boolean;
  /** The model the CLI reported, or will use, when no model is chosen. */
  reportedModel?: string | null;
  /** The effort the CLI will use when no effort is chosen. */
  defaultEffort?: string | null;
}) {
  const reportedLabel = reportedModel
    ? (models.find((m) => m.id === reportedModel)?.label ?? modelShortLabel(reportedModel))
    : null;
  const efforts = effortsFor(models, value.model);
  const modelOptions = [
    { value: "", label: reportedLabel ? `Default (${reportedLabel})` : "Default model" },
    ...models.map((m) => ({ value: m.id, label: m.label })),
  ];
  if (value.model !== null && !models.some((m) => m.id === value.model)) {
    modelOptions.push({ value: value.model, label: modelShortLabel(value.model) });
  }
  const effortOptions = [
    { value: "", label: defaultEffort ? `Default (${effortLabel(defaultEffort)})` : "Default effort" },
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
        align="end"
        icon={compact ? undefined : <Cpu size={13} className="shrink-0" />}
        display={value.model ? (compact ? modelShortLabel(value.model) : undefined) : (reportedLabel ?? "Default")}
        value={value.model ?? ""}
        options={modelOptions}
        onChange={(model) => onChange(fit({ ...value, model: model === "" ? null : model }))}
        disabled={disabled}
      />
      {effortOptions.length > 1 && (
        <FooterSelect
          label="Effort"
          align="end"
          icon={compact ? undefined : <Gauge size={13} className="shrink-0" />}
          display={effortDisplay(value.effort ?? defaultEffort, compact)}
          value={value.effort ?? ""}
          options={effortOptions}
          onChange={(effort) => onChange(fit({ ...value, effort: effort === "" ? null : effort }))}
          disabled={disabled}
        />
      )}
    </>
  );
}

/** The footer text for `effort`: short when `compact`, "Default" when unknown. */
function effortDisplay(effort: string | null, compact: boolean): string {
  if (effort === null) return "Default";
  return compact ? effortShortLabel(effort) : effortLabel(effort);
}
