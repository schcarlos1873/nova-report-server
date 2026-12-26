// Pergunta o que fazer com fontes de dados do .nrep que já existem no servidor e diferem dele.
// O servidor cria sozinho as que não existem (esboço) e exige decisão para as que diferem.
import { useState } from "react";
import { ApiError } from "../api/client";
import { api } from "../api/endpoints";
import type { DataSourceDecision, DataSourcePlan } from "../api/types";
import { useT } from "../i18n";
import { Notice } from "./ui";

export interface SourceCheck {
  content: string;
  plans: DataSourcePlan[];
  canManage: boolean;
}

/** Analisa o .nrep; devolve `null` quando não há nada a perguntar. */
export async function checkSources(content: string): Promise<SourceCheck | null> {
  const r = await api.analyzeReport(content);
  const ask = r.can_manage_data_sources && r.data_sources.some((p) => p.status === "conflict");
  return ask ? { content, plans: r.data_sources, canManage: r.can_manage_data_sources } : null;
}

export function isSourceConflict(err: unknown): boolean {
  return err instanceof ApiError && err.code === "data_source_conflict";
}

function show(v: unknown): string {
  if (v === undefined || v === null || v === "") return "—";
  return String(v);
}

/** Valor de `host`, `port`... ou `options.<chave>` num perfil. */
export function fieldValue(profile: Record<string, unknown> | null | undefined, field: string): unknown {
  if (!profile) return undefined;
  if (field.startsWith("options.")) {
    const opts = profile.options as Record<string, unknown> | undefined;
    return opts?.[field.slice("options.".length)];
  }
  return profile[field];
}

export function DataSourceDecisions({
  check,
  busy,
  onConfirm,
  onCancel,
}: {
  check: SourceCheck;
  busy: boolean;
  onConfirm: (decisions: Record<string, DataSourceDecision>) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const conflicts = check.plans.filter((p) => p.status === "conflict");
  const missing = check.plans.filter((p) => p.status === "missing");
  const [choice, setChoice] = useState<Record<string, DataSourceDecision>>({});
  const complete = conflicts.every((p) => choice[p.name]);

  return (
    <div>
      <Notice kind="warning">
        {conflicts.length === 1 ? t("ds.conflictOne") : t("ds.conflictMany", { n: conflicts.length })}
      </Notice>
      {conflicts.map((p) => (
        <fieldset key={p.name} className="card">
          <legend>
            <strong>{p.name}</strong> <span className="muted">({p.provider})</span>
          </legend>
          <table className="table small">
            <thead>
              <tr>
                <th>{t("ds.colField")}</th>
                <th>{t("ds.colCurrent")}</th>
                <th>{t("ds.colProposed")}</th>
              </tr>
            </thead>
            <tbody>
              {p.changes.map((f) => (
                <tr key={f}>
                  <td className="mono">{f}</td>
                  <td className="mono">{show(fieldValue(p.current, f))}</td>
                  <td className="mono">{show(fieldValue(p.proposed, f))}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {p.clears_secret && (
            <p className="issue-warning">{t("ds.clearsSecret")}</p>
          )}
          <label className="check">
            <input
              type="radio"
              name={`ds-${p.name}`}
              checked={choice[p.name] === "overwrite"}
              onChange={() => setChoice({ ...choice, [p.name]: "overwrite" })}
            />{" "}
            {t("ds.overwrite")}
          </label>
          <label className="check">
            <input
              type="radio"
              name={`ds-${p.name}`}
              checked={choice[p.name] === "keep"}
              onChange={() => setChoice({ ...choice, [p.name]: "keep" })}
            />{" "}
            {t("ds.keep")}
          </label>
        </fieldset>
      ))}
      {missing.length > 0 && (
        <p className="muted">
          {t("ds.missing", { names: missing.map((p) => p.name).join(", ") })}
        </p>
      )}
      <div className="form-actions">
        <button type="button" onClick={onCancel} disabled={busy}>
          {t("common.back")}
        </button>
        <button type="button" className="btn-primary" disabled={busy || !complete} onClick={() => onConfirm(choice)}>
          {busy ? t("ds.publishing") : t("ds.confirmPublish")}
        </button>
      </div>
    </div>
  );
}
