// Seletor de valores de parâmetro com lista (simples ou múltiplo), com busca e estados de cascata.
// Porte do ParamPicker do designer (../nova-report/apps/desktop/src/features/preview/ParamPicker.tsx),
// com textos 100% traduzidos e navegação por teclado.
import { useEffect, useRef, useState } from "react";
import type { ParameterDef, ParameterOption } from "../../api/types";
import { useT } from "../../i18n";

export interface ListState {
  status: "loading" | "ready" | "waiting" | "error";
  options: ParameterOption[];
  truncated?: boolean;
  waitingFor?: string[];
  error?: string;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

export function ParamPicker({
  p,
  value,
  list,
  onChange,
  disabled: disabledProp,
}: {
  p: ParameterDef;
  value: unknown;
  list?: ListState;
  onChange: (v: unknown) => void;
  disabled?: boolean;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [filter, setFilter] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const options = list?.options ?? [];
  const selected: unknown[] = p.multiValue
    ? Array.isArray(value)
      ? value
      : []
    : value === null || value === undefined
      ? []
      : [value];
  const isSel = (v: unknown) => selected.some((s) => same(s, v));

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const waiting = list?.status === "waiting";
  const disabled = disabledProp || !list || waiting || list.status === "loading";
  let summary: string;
  if (!list || list.status === "loading") summary = t("pp.loading");
  else if (waiting) summary = t("pp.selectFirst", { names: list.waitingFor?.join(", ") ?? "" });
  else if (list.status === "error") summary = t("pp.loadError");
  else if (!selected.length) summary = p.multiValue ? t("pp.noneSelected") : t("pp.select");
  else if (selected.length === 1)
    summary = options.find((o) => same(o.value, selected[0]))?.label ?? String(selected[0]);
  else if (selected.length === options.length) summary = t("pp.all", { n: selected.length });
  else summary = t("pp.nSelected", { n: selected.length });

  const q = filter.trim().toLowerCase();
  const visible = q
    ? options.filter((o) => o.label.toLowerCase().includes(q) || String(o.value).toLowerCase().includes(q))
    : options;

  const pick = (v: unknown) => {
    if (!p.multiValue) {
      onChange(v);
      setOpen(false);
      return;
    }
    onChange(isSel(v) ? selected.filter((s) => !same(s, v)) : [...selected, v]);
  };

  const selectVisible = () => {
    const merged = new Map<string, unknown>();
    for (const v of [...selected, ...visible.map((o) => o.value)]) merged.set(JSON.stringify(v), v);
    onChange([...merged.values()]);
  };

  const onItemKey = (e: React.KeyboardEvent<HTMLLIElement>, v: unknown) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      pick(v);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const sib = e.key === "ArrowDown" ? e.currentTarget.nextElementSibling : e.currentTarget.previousElementSibling;
      (sib as HTMLElement | null)?.focus();
    }
  };

  return (
    <div className="param-picker" ref={ref}>
      <button
        type="button"
        className={`picker-btn${list?.status === "error" ? " error" : ""}`}
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        title={list?.error ?? summary}
        onClick={() => setOpen((o) => !o)}
      >
        <span className="picker-summary">{summary}</span>
        <span aria-hidden>▾</span>
      </button>
      {open && (
        <div className="picker-pop">
          {options.length > 8 && (
            <input
              autoFocus
              className="picker-search"
              placeholder={t("pp.search")}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
          )}
          {p.multiValue && (
            <div className="picker-actions">
              <button type="button" className="link" onClick={selectVisible}>
                {q ? t("pp.selectFiltered") : t("pp.selectAll")}
              </button>
              <button type="button" className="link" onClick={() => onChange([])}>
                {t("pp.clear")}
              </button>
            </div>
          )}
          <ul role="listbox" aria-multiselectable={!!p.multiValue} aria-label={p.label || p.name}>
            {!p.required && !p.multiValue && (
              <li
                role="option"
                tabIndex={0}
                aria-selected={!selected.length}
                className={!selected.length ? "sel" : ""}
                onClick={() => pick(null)}
                onKeyDown={(e) => onItemKey(e, null)}
              >
                <span className="muted">{t("pp.none")}</span>
              </li>
            )}
            {visible.map((o) => (
              <li
                key={JSON.stringify(o.value)}
                role="option"
                tabIndex={0}
                aria-selected={isSel(o.value)}
                className={isSel(o.value) ? "sel" : ""}
                onClick={() => pick(o.value)}
                onKeyDown={(e) => onItemKey(e, o.value)}
              >
                {p.multiValue && <input type="checkbox" readOnly checked={isSel(o.value)} tabIndex={-1} />}
                <span>{o.label}</span>
              </li>
            ))}
            {!visible.length && <li className="muted">{t("pp.noValues")}</li>}
          </ul>
          {list?.truncated && <p className="muted small picker-note">{t("pp.truncated", { n: options.length })}</p>}
        </div>
      )}
      {list?.status === "error" && (
        <span className="picker-error" title={list.error}>
          ⚠ {list.error}
        </span>
      )}
    </div>
  );
}
