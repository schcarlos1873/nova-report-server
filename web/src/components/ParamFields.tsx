import type { ParameterDef } from "../api/types";
import { useT } from "../i18n";
import { describeDefault, paramLabel, type ParamForm } from "../lib/params";
import { Field } from "./ui";

/** Campos de parâmetros de um relatório. Valores sempre em texto (ver lib/params.ts). */
export function ParamFields({
  defs,
  form,
  errors,
  onChange,
  disabled,
}: {
  defs: ParameterDef[];
  form: ParamForm;
  errors: Record<string, string>;
  onChange: (form: ParamForm) => void;
  disabled?: boolean;
}) {
  const t = useT();
  if (defs.length === 0) return <p className="muted">{t("pv.noParams")}</p>;
  const set = (name: string, v: string) => onChange({ ...form, [name]: v });

  return (
    <div className="param-grid">
      {defs.map((p) => {
        const value = form[p.name] ?? "";
        const def = describeDefault(p);
        const hints: string[] = [];
        if (def) hints.push(t("params.hintDefault", { value: def }));
        if (p.multiValue) hints.push(t("params.hintMulti"));
        if (p.availableValues) hints.push(t("params.hintNoList"));
        const label = paramLabel(p) + (p.required ? " *" : "");
        const common = {
          id: `param-${p.name}`,
          name: p.name,
          value,
          disabled,
          "aria-invalid": !!errors[p.name],
        };

        let input;
        if (p.type === "bool" && !p.multiValue) {
          input = (
            <select {...common} onChange={(e) => set(p.name, e.target.value)}>
              <option value="">{def ? t("params.defaultOption", { value: def }) : t("params.emptyOption")}</option>
              <option value="true">{t("common.yes")}</option>
              <option value="false">{t("common.no")}</option>
            </select>
          );
        } else if ((p.type === "date" || p.type === "datetime") && !p.multiValue) {
          input = (
            <input
              {...common}
              type={p.type === "date" ? "date" : "datetime-local"}
              step={p.type === "datetime" ? 1 : undefined}
              onChange={(e) => set(p.name, e.target.value)}
            />
          );
        } else {
          input = (
            <input
              {...common}
              type="text"
              inputMode={!p.multiValue && (p.type === "int" || p.type === "float") ? "decimal" : undefined}
              placeholder={def ? def : undefined}
              onChange={(e) => set(p.name, e.target.value)}
            />
          );
        }
        return (
          <Field key={p.name} label={label} hint={hints.join(" · ")} error={errors[p.name]}>
            {input}
          </Field>
        );
      })}
    </div>
  );
}
