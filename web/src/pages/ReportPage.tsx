import { useState, type FormEvent } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { api } from "../api/endpoints";
import type { DataSourceDecision, Issue, Report } from "../api/types";
import { useSession } from "../auth/session";
import { Empty, ErrorBox, Field, IssueList, Loading, Modal, Notice, PageHeader } from "../components/ui";
import { checkSources, DataSourceDecisions, isSourceConflict, type SourceCheck } from "../components/DataSourceDecisions";
import { catalogPath, fmtDate, folderParts, joinFolder, readFileText, saveBlob } from "../lib/format";
import { DataSourcesPanel } from "../features/report/DataSourcesPanel";
import { ReportViewer } from "../features/viewer/ReportViewer";
import { useT } from "../i18n";
import { useAsync } from "../lib/useAsync";
import { MAX_NREP_BYTES } from "./CatalogPage";

type Tab = "run" | "dataSources" | "versions" | "properties";

export function ReportPage() {
  const { id = "" } = useParams();
  const { can } = useSession();
  const t = useT();
  const [tab, setTab] = useState<Tab>("run");
  const report = useAsync(() => api.report(id), [id]);
  const params = useAsync(() => api.parameters(id), [id]);

  if (report.loading && !report.data) return <Loading />;
  if (report.error || !report.data) {
    return (
      <>
        <PageHeader title={t("report.title")} />
        <ErrorBox error={report.error ?? new Error(t("report.notFound"))} />
        <Link to="/catalog">{t("report.backToCatalog")}</Link>
      </>
    );
  }
  const r = report.data;
  // Abas só para quem gerencia o relatório; o perfil "browser" vê apenas o visualizador (como no SSRS).
  const manager = can("reports.write");
  const current: Tab = manager ? tab : "run";
  const folders = folderParts(r.folder);
  // Como no Web Portal do SSRS: a descrição ocupa o lugar do nome (o nome fica na dica).
  const title = r.description.trim() || r.name;

  return (
    <div className="report-page">
      <header className="report-head">
        <nav className="report-crumbs" aria-label={t("report.breadcrumb")}>
          {folders.length === 0 ? (
            <Link to="/catalog">{t("catalog.home")}</Link>
          ) : (
            folders.map((seg, i) => (
              <span key={i} className="crumb">
                <Link to={catalogPath(joinFolder(folders.slice(0, i + 1)))}>{seg}</Link>
                <span className="crumb-sep" aria-hidden="true">
                  ›
                </span>
              </span>
            ))
          )}
          {folders.length === 0 && (
            <span className="crumb-sep" aria-hidden="true">
              ›
            </span>
          )}
          <h1 className="report-title" title={r.name}>
            {title}
          </h1>
          <span className="report-meta">
            v{r.version} · {t("report.updatedAt", { date: fmtDate(r.updated_at) })}
          </span>
        </nav>
        <div className="report-actions">
          {can("subscriptions.own") && can("reports.execute") && (
            <Link className="btn btn-sm" to={`/subscriptions/new?report=${r.id}`}>
              {t("report.newSubscription")}
            </Link>
          )}
          <Link className="btn btn-sm" to={`/executions?report_id=${r.id}`}>
            {t("report.executions")}
          </Link>
        </div>
      </header>

      {manager && (
        <div className="tabs tabs-compact" role="tablist">
          <TabButton current={current} value="run" onSelect={setTab}>
            {t("report.tabView")}
          </TabButton>
          <TabButton current={current} value="dataSources" onSelect={setTab}>
            {t("report.tabDataSources")}
          </TabButton>
          <TabButton current={current} value="properties" onSelect={setTab}>
            {t("report.tabProperties")}
          </TabButton>
          <TabButton current={current} value="versions" onSelect={setTab}>
            {t("report.tabVersions")}
          </TabButton>
        </div>
      )}

      {current === "run" &&
        (can("reports.execute") ? (
          <>
            <ErrorBox error={params.error} />
            {params.loading ? (
              <Loading />
            ) : (
              params.data && <ReportViewer key={`${r.id}:${r.version}`} reportId={r.id} defs={params.data} />
            )}
          </>
        ) : (
          <Notice>{t("report.noExecutePermission")}</Notice>
        ))}
      {current === "dataSources" && <DataSourcesPanel reportId={r.id} version={r.version} />}
      {current === "properties" && (
        <PropertiesPanel
          report={r}
          onSaved={() => {
            report.reload();
            params.reload();
          }}
        />
      )}
      {current === "versions" && <VersionsPanel report={r} />}
    </div>
  );
}

function TabButton({
  current,
  value,
  onSelect,
  children,
}: {
  current: Tab;
  value: Tab;
  onSelect: (t: Tab) => void;
  children: string;
}) {
  return (
    <button
      type="button"
      role="tab"
      aria-selected={current === value}
      className={current === value ? "tab active" : "tab"}
      onClick={() => onSelect(value)}
    >
      {children}
    </button>
  );
}

function VersionsPanel({ report }: { report: Report }) {
  const t = useT();
  const versions = useAsync(() => api.versions(report.id), [report.id, report.version]);
  const [error, setError] = useState<unknown>(null);

  async function download(v: number) {
    setError(null);
    try {
      const out = v === report.version ? await api.downloadContent(report.id) : await api.downloadVersion(report.id, v);
      saveBlob(out.blob, out.fileName);
    } catch (err) {
      setError(err);
    }
  }

  return (
    <div className="card">
      <ErrorBox error={versions.error ?? error} />
      {versions.loading ? (
        <Loading />
      ) : versions.data && versions.data.length > 0 ? (
        <table className="table">
          <thead>
            <tr>
              <th>{t("report.version")}</th>
              <th>{t("report.publishedAt")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {versions.data.map((v) => (
              <tr key={v.version}>
                <td>
                  v{v.version} {v.version === report.version && <span className="tag">{t("report.current")}</span>}
                </td>
                <td>{fmtDate(v.created_at)}</td>
                <td className="row-actions">
                  <button type="button" className="btn-link" onClick={() => download(v.version)}>
                    {t("report.downloadNrep")}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <Empty>{t("report.noVersions")}</Empty>
      )}
    </div>
  );
}

function PropertiesPanel({ report, onSaved }: { report: Report; onSaved: () => void }) {
  const navigate = useNavigate();
  const t = useT();
  const [name, setName] = useState(report.name);
  const [folder, setFolder] = useState(report.folder);
  const [description, setDescription] = useState(report.description);
  const [file, setFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [result, setResult] = useState<{ version: number; warnings: Issue[] } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [pending, setPending] = useState<{ check: SourceCheck; body: Parameters<typeof api.updateReport>[1] } | null>(
    null,
  );

  async function send(body: Parameters<typeof api.updateReport>[1]) {
    try {
      const r = await api.updateReport(report.id, body);
      setPending(null);
      setResult({ version: r.version, warnings: r.warnings });
      setFile(null);
      onSaved();
    } catch (err) {
      const again = isSourceConflict(err) && body.content ? await checkSources(body.content).catch(() => null) : null;
      if (again) setPending({ check: again, body });
      else setError(err);
    }
  }

  async function confirmSources(decisions: Record<string, DataSourceDecision>) {
    if (!pending) return;
    setBusy(true);
    setError(null);
    await send({ ...pending.body, data_sources: decisions });
    setBusy(false);
  }

  async function save(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const body: Parameters<typeof api.updateReport>[1] = {};
      if (name.trim() !== report.name) body.name = name.trim();
      if (folder.trim() !== report.folder) body.folder = folder.trim() || "/";
      if (description !== report.description) body.description = description;
      if (file) {
        body.content = await readFileText(file, MAX_NREP_BYTES);
        // Concorrência otimista: falha com 409 se outra pessoa publicou antes.
        body.expected_version = report.version;
      }
      if (Object.keys(body).length === 0) {
        setBusy(false);
        return;
      }
      const check = body.content ? await checkSources(body.content) : null;
      if (check) setPending({ check, body });
      else await send(body);
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    setBusy(true);
    setError(null);
    try {
      await api.deleteReport(report.id);
      navigate(catalogPath(report.folder), { replace: true });
    } catch (err) {
      setError(err);
      setBusy(false);
      setConfirmDelete(false);
    }
  }

  if (pending) {
    return (
      <div className="card form-narrow">
        <ErrorBox error={error} />
        <DataSourceDecisions
          check={pending.check}
          busy={busy}
          onConfirm={confirmSources}
          onCancel={() => setPending(null)}
        />
      </div>
    );
  }

  return (
    <>
      <form className="card form-narrow" onSubmit={save}>
        <ErrorBox error={error} />
        {result && (
          <Notice kind="success">
            {t("report.saved", { version: result.version })}
            {result.warnings.length > 0 && <IssueList issues={result.warnings} />}
          </Notice>
        )}
        <Field label={t("report.name")}>
          <input required maxLength={200} value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        <Field label={t("report.folder")}>
          <input value={folder} onChange={(e) => setFolder(e.target.value)} maxLength={400} />
        </Field>
        <Field label={t("report.description")}>
          <textarea rows={3} value={description} onChange={(e) => setDescription(e.target.value)} />
        </Field>
        <Field label={t("report.newVersion")} hint={t("report.newVersionHint", { version: report.version + 1 })}>
          <input type="file" accept=".nrep,application/json" onChange={(e) => setFile(e.target.files?.[0] ?? null)} />
        </Field>
        <div className="form-actions">
          <button type="button" className="btn-danger" onClick={() => setConfirmDelete(true)} disabled={busy}>
            {t("report.delete")}
          </button>
          <span className="spacer" />
          <button type="submit" className="btn-primary" disabled={busy}>
            {busy ? t("common.saving") : t("common.save")}
          </button>
        </div>
      </form>
      <Modal title={t("report.delete")} open={confirmDelete} onClose={() => setConfirmDelete(false)}>
        <p>{t("report.deleteConfirm", { name: report.name })}</p>
        <div className="form-actions">
          <button type="button" onClick={() => setConfirmDelete(false)}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn-danger" onClick={remove} disabled={busy}>
            {t("common.delete")}
          </button>
        </div>
      </Modal>
    </>
  );
}
