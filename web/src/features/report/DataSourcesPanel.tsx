// Aba "Fontes de dados" do relatório (equivalente a "Gerenciar → Fontes de dados" do Web Portal do SSRS):
// cada `connectionRef` do .nrep pode ser associado a qualquer fonte cadastrada no servidor. Sem associação,
// o servidor resolve pelo nome (comportamento original). Testar usa a resolução SALVA.
import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { api } from "../../api/endpoints";
import type { DataSourceRef, ReportDataSources } from "../../api/types";
import { useSession } from "../../auth/session";
import { ConnectionTest } from "../../components/ConnectionTest";
import { Empty, ErrorBox, Loading, Notice } from "../../components/ui";
import { useT } from "../../i18n";
import { useAsync } from "../../lib/useAsync";

type Draft = Record<string, string>; // alias → id da fonte ("" = pelo nome)

function draftFrom(d: ReportDataSources): Draft {
  return Object.fromEntries(d.items.map((i) => [i.alias, i.binding?.id ?? ""]));
}

export function DataSourcesPanel({ reportId, version }: { reportId: string; version: number }) {
  const t = useT();
  const { can } = useSession();
  const state = useAsync(() => api.reportDataSources(reportId), [reportId, version]);
  const [data, setData] = useState<ReportDataSources>();
  const [draft, setDraft] = useState<Draft>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [saved, setSaved] = useState<string[] | null>(null);

  useEffect(() => {
    if (state.data) {
      setData(state.data);
      setDraft(draftFrom(state.data));
    }
  }, [state.data]);

  const editable = !!data?.candidates && can("reports.write");
  const canEditSource = can("datasources.write");
  const byId = useMemo(() => new Map((data?.candidates ?? []).map((c) => [c.id, c])), [data]);
  const original = useMemo(() => (data ? draftFrom(data) : {}), [data]);
  const changed = Object.keys(draft).filter((a) => draft[a] !== original[a]);

  if (state.loading && !data) return <Loading />;
  if (state.error && !data) return <ErrorBox error={state.error} />;
  if (!data) return null;
  if (data.items.length === 0) return <Empty>{t("rds.empty")}</Empty>;

  async function save() {
    setBusy(true);
    setError(null);
    setSaved(null);
    try {
      const bindings = Object.fromEntries(changed.map((a) => [a, draft[a] || null]));
      const r = await api.setReportDataSources(reportId, bindings);
      setData(r);
      setDraft(draftFrom(r));
      setSaved(r.warnings ?? []);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  }

  /** Fonte que o alias vai usar com o rascunho atual (para avisos antes de salvar). */
  const effective = (alias: string): DataSourceRef | null => {
    const id = draft[alias];
    if (id) return byId.get(id) ?? null;
    if (data.candidates) return data.candidates.find((c) => c.name === alias) ?? null;
    return data.items.find((i) => i.alias === alias)?.resolved ?? null;
  };

  return (
    <div className="card">
      <p className="muted" style={{ marginTop: 0 }}>
        {t("rds.intro")}
      </p>
      <ErrorBox error={error} />
      {saved && (
        <Notice kind={saved.length ? "warning" : "success"}>
          {t("rds.saved")}
          {saved.length > 0 && (
            <ul className="issues">
              {saved.map((w, i) => (
                <li key={i}>{w}</li>
              ))}
            </ul>
          )}
        </Notice>
      )}
      <table className="table">
        <thead>
          <tr>
            <th>{t("rds.colAlias")}</th>
            <th>{t("rds.colSource")}</th>
            <th>{t("rds.colStatus")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {data.items.map((item) => {
            const eff = effective(item.alias);
            const dirty = draft[item.alias] !== original[item.alias];
            const byName = data.candidates?.find((c) => c.name === item.alias);
            return (
              <tr key={item.alias}>
                <td>
                  <code className="strong">{item.alias}</code>
                  <div className="muted small">{t("rds.declared", { provider: item.provider })}</div>
                </td>
                <td>
                  {editable ? (
                    <select
                      aria-label={t("rds.colSource")}
                      value={draft[item.alias] ?? ""}
                      disabled={busy}
                      onChange={(e) => setDraft({ ...draft, [item.alias]: e.target.value })}
                    >
                      <option value="">
                        {byName ? t("rds.byName", { name: item.alias }) : t("rds.byNameMissing", { name: item.alias })}
                      </option>
                      {data.candidates!.map((c) => (
                        <option key={c.id} value={c.id}>
                          {c.name} · {c.provider}
                          {c.needs_configuration ? ` (${t("ds.needsConfig")})` : ""}
                        </option>
                      ))}
                    </select>
                  ) : item.resolved ? (
                    <span>
                      <code>{item.resolved.name}</code>{" "}
                      <span className="tag">{item.resolved_by === "binding" ? t("rds.associated") : t("rds.sameName")}</span>
                    </span>
                  ) : (
                    <span className="error-text">{t("rds.unresolved")}</span>
                  )}
                </td>
                <td>
                  {!eff && <span className="badge badge-failed">{t("rds.unresolved")}</span>}
                  {eff && eff.provider !== item.provider && (
                    <span className="badge badge-running" title={t("rds.providerMismatchTip")}>
                      {t("rds.providerMismatch", { provider: eff.provider })}
                    </span>
                  )}
                  {eff?.needs_configuration && <span className="badge badge-running">{t("ds.needsConfig")}</span>}
                  {eff && eff.provider === item.provider && !eff.needs_configuration && (
                    <span className="badge badge-succeeded">{t("rds.ready")}</span>
                  )}
                </td>
                <td className="row-actions">
                  {dirty ? (
                    <span className="muted small">{t("rds.saveToTest")}</span>
                  ) : (
                    item.resolved && (
                      <ConnectionTest
                        run={() => api.testReportDataSource(reportId, item.alias)}
                        resetKey={item.resolved.id}
                      />
                    )
                  )}
                  {canEditSource && eff && (
                    <Link className="btn-link" to={`/admin/data-sources?edit=${encodeURIComponent(eff.id)}`}>
                      {t("rds.editSource")}
                    </Link>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {editable && (
        <div className="form-actions">
          <button type="button" disabled={busy || !changed.length} onClick={() => setDraft(original)}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn-primary" disabled={busy || !changed.length} onClick={save}>
            {busy ? t("common.saving") : t("common.save")}
          </button>
        </div>
      )}
    </div>
  );
}
