import { Briefcase } from "lucide-react";
import { FooterSelect } from "../../../components/FooterSelect";
import { startingWorkType, useWorkTypes } from "../../../lib/workTypes";

/** The row that says why some work types are missing. No work type has this id. */
const PROBLEM = "problem";

/**
 * The work type picker of an open session. `name` is the type the session
 * keeps, as it was called when chosen, or null when it has none, which shows
 * as General. A type renamed or deleted since shows by its old name, with no
 * choice checked.
 */
export default function WorkTypeSelect({
  name,
  onChange,
  disabled,
}: {
  name: string | null;
  /** The user picked another type, by id. */
  onChange: (workType: string) => void;
  disabled: boolean;
}) {
  const { types, problem } = useWorkTypes();
  const current = name === null ? startingWorkType(types, undefined) : types.find((t) => t.name === name);
  return (
    <FooterSelect
      label="Work type"
      icon={<Briefcase size={13} className="shrink-0" />}
      value={current?.id ?? ""}
      display={name ?? current?.name}
      options={[
        ...types.map((t) => ({ value: t.id, label: t.name, help: t.summary })),
        ...(problem ? [{ value: PROBLEM, label: "Some work types are missing", help: problem, disabled: true }] : []),
      ]}
      onChange={onChange}
      disabled={disabled}
      // Also gives the picker its "Work type: …" tooltip.
      valueClassName="min-w-0"
      className="@max-[560px]/composer:hidden"
    />
  );
}
