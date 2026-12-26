import { useState, type FormEvent } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { ApiError } from "../api/client";
import { api } from "../api/endpoints";
import type { DataSourceDecision, Issue, ReportSummary } from "../api/types";
import { useSession } from "../auth/session";
import { Empty, ErrorBox, Field, IssueList, Loading, Modal, Notice, PageHeader, Rich } from "../components/ui";
import { checkSources, DataSourceDecisions, isSourceConflict, type SourceCheck } from "../components/DataSourceDecisions";
import { catalogPath, fmtDate, folderName, folderParts, joinFolder, readFileText } from "../lib/format";
import { useT } from "../i18n";
import { useAsync } from "../lib/useAsync";

/** Limite local para não enviar arquivos que o servidor recusaria (NOVA_MAX_BODY_BYTES padrão 10 MiB). */
export const MAX_NREP_BYTES = 10 * 1024 * 1024;

export function CatalogPage() {
  const params = useParams();
  const folder = joinFolder((params["*"] ?? "").split("/").map(safeDecode));
  const { can } = useSession();
  const navigate = useNavigate();
  const t = useT();
  const [query, setQuery] = useState("");
  const [search, setSearch] = useState("");
  const [publishing, setPublishing] = useState(false);
  const [newFolder, setNewFolder] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [moving, setMoving] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<unknown>(null);
  const canWrite = can("reports.write");

  const catalog = useAsync(() => api.catalog(folder), [folder]);
  const results = useAsync(
    () => (search ? api.searchReports(search, folder) : Promise.resolve<ReportSummary[] | null>(null)),
    [search, folder],
  );

  const parts = folderParts(folder);

  // Seleção e mensagens valem para a pasta/busca atual.
  const [scope, setScope] = useState(`${folder}|${search}`);
  if (scope !== `${folder}|${search}`) {
    setScope(`${folder}|${search}`);
    setSelected(new Set());
    setActionError(null);
    setMessage(null);
  }

  const visible = (search ? results.data : catalog.data?.reports) ?? [];
  const selectedReports = visible.filter((r) => selected.has(r.id));
  const isEmpty = !!catalog.data && catalog.data.folders.length === 0 && catalog.data.reports.length === 0;

  function reloadAll() {
    catalog.reload();
    results.reload();
  }

  async function deleteFolder() {
    if (!window.confirm(t("catalog.deleteFolderConfirm", { folder }))) return;
    setActionError(null);
    try {
      await api.deleteFolder(folder);
      navigate(catalogPath(joinFolder(parts.slice(0, -1))));
    } catch (err) {
      setActionError(err);
    }
  }

  return (
    <>
      <PageHeader
        title={t("nav.catalog")}
        actions={
          canWrite && (
            <>
              {folder !== "/" && isEmpty && !search && (
                <button type="button" className="btn-danger" onClick={deleteFolder}>
                  {t("catalog.deleteFolder")}
                </button>
              )}
              <button type="button" onClick={() => setNewFolder(true)}>
                {t("catalog.newFolder")}
              </button>
              <button type="button" className="btn-primary" onClick={() => setPublishing(true)}>
                {t("catalog.publish")}
              </button>
            </>
          )
        }
      >
        <nav className="breadcrumb" aria-label={t("catalog.currentFolder")}>
          <Link to="/catalog">{t("catalog.home")}</Link>
          {parts.map((p, i) => (
            <span key={i}>
              <span className="sep">/</span>
              <Link to={catalogPath(joinFolder(parts.slice(0, i + 1)))}>{p}</Link>
            </span>
          ))}
        </nav>
      </PageHeader>

      <form
        className="search"
        onSubmit={(e) => {
          e.preventDefault();
          setSearch(query.trim());
        }}
      >
        <input
          type="search"
          placeholder={folder === "/" ? t("catalog.searchAll") : t("catalog.searchIn", { folder })}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            if (!e.target.value) setSearch("");
          }}
        />
        <button type="submit">{t("catalog.search")}</button>
      </form>

      {message && <Notice kind="success">{message}</Notice>}
      <ErrorBox error={actionError} />
      {canWrite && selected.size > 0 && (
        <div className="selection-bar" role="toolbar" aria-label={t("catalog.selected", { count: selected.size })}>
          <span className="strong">{t("catalog.selected", { count: selected.size })}</span>
          <button type="button" className="btn-primary" onClick={() => setMoving(true)}>
            {t("catalog.moveSelected", { count: selected.size })}
          </button>
          <button type="button" onClick={() => setSelected(new Set())}>
            {t("catalog.clearSelection")}
          </button>
        </div>
      )}

      {search ? (
        <section>
          <h2 className="section-title">{t("catalog.resultsFor", { query: search })}</h2>
          <ErrorBox error={results.error} />
          {results.loading ? (
            <Loading />
          ) : results.data && results.data.length > 0 ? (
            <ReportTable
              reports={results.data}
              showFolder
              selected={canWrite ? selected : undefined}
              onSelect={setSelected}
            />
          ) : (
            <Empty>{t("catalog.noResults")}</Empty>
          )}
          {results.data && results.data.length >= 100 && (
            <p className="muted">{t("catalog.first100")}</p>
          )}
        </section>
      ) : (
        <section>
          <ErrorBox error={catalog.error} />
          {catalog.loading && !catalog.data ? (
            <Loading />
          ) : catalog.data ? (
            <>
              {catalog.data.folders.length > 0 && (
                <div className="folder-grid">
                  {catalog.data.folders.map((f) => (
                    <Link key={f} className="folder-card" to={catalogPath(f)}>
                      <span className="folder-icon" aria-hidden>
                        ▤
                      </span>
                      {folderName(f)}
                    </Link>
                  ))}
                </div>
              )}
              {catalog.data.reports.length > 0 ? (
                <ReportTable
                  reports={catalog.data.reports}
                  selected={canWrite ? selected : undefined}
                  onSelect={setSelected}
                />
              ) : catalog.data.folders.length === 0 ? (
                <Empty>
                  {t("catalog.emptyFolder")}
                  {canWrite && " " + t("catalog.emptyFolderHint")}
                </Empty>
              ) : null}
              {catalog.data.reports.length >= 500 && (
                <Notice kind="warning">{t("catalog.max500")}</Notice>
              )}
            </>
          ) : null}
        </section>
      )}

      <Modal title={t("catalog.publish")} open={publishing} onClose={() => setPublishing(false)}>
        <PublishForm folder={folder} onCancel={() => setPublishing(false)} />
      </Modal>
      <Modal title={t("catalog.newFolder")} open={newFolder} onClose={() => setNewFolder(false)}>
        <NewFolderForm folder={folder} onDone={() => setNewFolder(false)} />
      </Modal>
      <Modal title={t("catalog.moveTitle")} open={moving} onClose={() => setMoving(false)}>
        {moving && (
          <MoveForm
            reports={selectedReports}
            from={folder}
            onCancel={() => setMoving(false)}
            onMoved={(to, count) => {
              setMoving(false);
              setSelected(new Set());
              setMessage(t("catalog.moved", { count, folder: to }));
              reloadAll();
            }}
          />
        )}
      </Modal>
    </>
  );
}

function safeDecode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

function ReportTable({
  reports,
  showFolder = false,
  selected,
  onSelect,
}: {
  reports: ReportSummary[];
  showFolder?: boolean;
  /** Presente = coluna de seleção (quem pode mover). */
  selected?: Set<string>;
  onSelect?: (s: Set<string>) => void;
}) {
  const t = useT();
  const selectable = !!selected && !!onSelect;
  const all = selectable && reports.length > 0 && reports.every((r) => selected.has(r.id));
  const toggle = (id: string) => {
    if (!selected || !onSelect) return;
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    onSelect(next);
  };
  return (
    <table className="table">
      <thead>
        <tr>
          {selectable && (
            <th className="col-check">
              <input
                type="checkbox"
                aria-label={t("catalog.selectAll")}
                checked={all}
                onChange={() => onSelect(all ? new Set() : new Set(reports.map((r) => r.id)))}
              />
            </th>
          )}
          <th>{t("catalog.colReport")}</th>
          {showFolder && <th>{t("catalog.colFolder")}</th>}
          <th>{t("catalog.colDescription")}</th>
          <th className="num">{t("catalog.colVersion")}</th>
          <th>{t("catalog.colUpdated")}</th>
        </tr>
      </thead>
      <tbody>
        {reports.map((r) => (
          <tr key={r.id} className={selected?.has(r.id) ? "row-selected" : undefined}>
            {selectable && (
              <td className="col-check">
                <input
                  type="checkbox"
                  aria-label={t("catalog.selectReport", { name: r.name })}
                  checked={selected.has(r.id)}
                  onChange={() => toggle(r.id)}
                />
              </td>
            )}
            <td>
              <Link to={`/reports/${r.id}`} className="strong">
                {r.name}
              </Link>
            </td>
            {showFolder && (
              <td>
                <Link to={catalogPath(r.folder)}>{r.folder}</Link>
              </td>
            )}
            <td className="muted">{r.description || "—"}</td>
            <td className="num">v{r.version}</td>
            <td>{fmtDate(r.updated_at)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Cria a pasta no servidor (fica gravada mesmo vazia) e abre a pasta criada. */
function NewFolderForm({ folder, onDone }: { folder: string; onDone: () => void }) {
  const navigate = useNavigate();
  const t = useT();
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const invalid = !name.trim() || name.includes("/") || name.trim() === "." || name.trim() === "..";
  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        if (invalid) return;
        setBusy(true);
        setError(null);
        try {
          const r = await api.createFolder(joinFolder([...folderParts(folder), name.trim()]));
          onDone();
          navigate(catalogPath(r.path));
        } catch (err) {
          setError(err);
        } finally {
          setBusy(false);
        }
      }}
    >
      <ErrorBox error={error} />
      <Notice>{t("catalog.newFolderNotice")}</Notice>
      <Field label={t("catalog.folderName", { folder })}>
        <input autoFocus value={name} onChange={(e) => setName(e.target.value)} maxLength={100} />
      </Field>
      <div className="form-actions">
        <button type="button" onClick={onDone}>
          {t("common.cancel")}
        </button>
        <button type="submit" className="btn-primary" disabled={invalid || busy}>
          {busy ? t("catalog.creatingFolder") : t("catalog.openFolder")}
        </button>
      </div>
    </form>
  );
}

/** Move os relatórios selecionados para uma pasta existente ou nova (o servidor cria a pasta). */
function MoveForm({
  reports,
  from,
  onCancel,
  onMoved,
}: {
  reports: ReportSummary[];
  from: string;
  onCancel: () => void;
  onMoved: (folder: string, count: number) => void;
}) {
  const t = useT();
  const folders = useAsync(() => api.folders(), []);
  const [target, setTarget] = useState(from);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const dest = joinFolder(folderParts(target.trim()));
  const same = reports.every((r) => r.folder === dest);
  const options = ["/", ...(folders.data ?? [])];

  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        if (same || reports.length === 0) return;
        setBusy(true);
        setError(null);
        try {
          const r = await api.moveReports(
            reports.map((x) => x.id),
            dest,
          );
          onMoved(r.folder, r.moved);
        } catch (err) {
          setError(err);
        } finally {
          setBusy(false);
        }
      }}
    >
      <ErrorBox error={error} />
      <ErrorBox error={folders.error} />
      <p className="muted">{t("catalog.moveSummary", { count: reports.length, folder: from })}</p>
      <ul className="move-list">
        {reports.slice(0, 8).map((r) => (
          <li key={r.id}>{r.name}</li>
        ))}
        {reports.length > 8 && <li className="muted">…</li>}
      </ul>
      <Field label={t("catalog.moveTo")} hint={t("catalog.moveHint")}>
        <input
          autoFocus
          list="catalog-folders"
          value={target}
          onChange={(e) => setTarget(e.target.value)}
          maxLength={400}
        />
      </Field>
      <datalist id="catalog-folders">
        {options.map((f) => (
          <option key={f} value={f} />
        ))}
      </datalist>
      {same && <p className="muted">{t("catalog.sameFolder")}</p>}
      <div className="form-actions">
        <button type="button" onClick={onCancel}>
          {t("common.cancel")}
        </button>
        <button type="submit" className="btn-primary" disabled={busy || same || reports.length === 0}>
          {busy ? t("catalog.moving") : t("catalog.move")}
        </button>
      </div>
    </form>
  );
}

function PublishForm({ folder, onCancel }: { folder: string; onCancel: () => void }) {
  const navigate = useNavigate();
  const t = useT();
  const [name, setName] = useState("");
  const [target, setTarget] = useState(folder);
  const [description, setDescription] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [warnings, setWarnings] = useState<{ id: string; list: Issue[] } | null>(null);
  const [pending, setPending] = useState<SourceCheck | null>(null);

  async function publish(content: string, decisions?: Record<string, DataSourceDecision>) {
    try {
      const r = await api.publish({
        name: name.trim(),
        folder: target.trim() || "/",
        description,
        content,
        data_sources: decisions,
      });
      setPending(null);
      if (r.warnings.length > 0) setWarnings({ id: r.id, list: r.warnings });
      else navigate(`/reports/${r.id}`);
    } catch (err) {
      // Outra pessoa alterou uma fonte entre a análise e a publicação: pergunta de novo.
      const again = isSourceConflict(err) ? await checkSources(content).catch(() => null) : null;
      if (again) setPending(again);
      else setError(err);
    }
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!file) return;
    setBusy(true);
    setError(null);
    try {
      const content = await readFileText(file, MAX_NREP_BYTES);
      const check = await checkSources(content);
      if (check) setPending(check);
      else await publish(content);
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  async function confirm(decisions: Record<string, DataSourceDecision>) {
    if (!pending) return;
    setBusy(true);
    setError(null);
    await publish(pending.content, decisions);
    setBusy(false);
  }

  if (warnings) {
    return (
      <div>
        <Notice kind="success">{t("catalog.publishedWithWarnings")}</Notice>
        <IssueList issues={warnings.list} />
        <div className="form-actions">
          <button type="button" className="btn-primary" onClick={() => navigate(`/reports/${warnings.id}`)}>
            {t("catalog.openReport")}
          </button>
        </div>
      </div>
    );
  }

  if (pending) {
    return (
      <>
        <ErrorBox error={error} />
        <DataSourceDecisions check={pending} busy={busy} onConfirm={confirm} onCancel={() => setPending(null)} />
      </>
    );
  }

  return (
    <form onSubmit={submit}>
      <ErrorBox error={error} />
      {error instanceof ApiError && error.code === "invalid_report" && (
        <p className="muted">
          <Rich text={t("catalog.connectionRefNote")} values={{ ref: <code>connectionRef</code> }} />
        </p>
      )}
      <Field label={t("catalog.file")}>
        <input
          type="file"
          accept=".nrep,application/json"
          required
          onChange={(e) => {
            const f = e.target.files?.[0] ?? null;
            setFile(f);
            if (f && !name) setName(f.name.replace(/\.nrep$/i, ""));
          }}
        />
      </Field>
      <Field label={t("catalog.name")} hint={t("catalog.nameHint")}>
        <input required maxLength={200} value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={t("catalog.folder")} hint={t("catalog.folderHint")}>
        <input value={target} onChange={(e) => setTarget(e.target.value)} maxLength={400} />
      </Field>
      <Field label={t("catalog.description")}>
        <textarea rows={2} value={description} onChange={(e) => setDescription(e.target.value)} />
      </Field>
      <div className="form-actions">
        <button type="button" onClick={onCancel}>
          {t("common.cancel")}
        </button>
        <button type="submit" className="btn-primary" disabled={busy || !file}>
          {busy ? t("catalog.publishing") : t("catalog.publishSubmit")}
        </button>
      </div>
    </form>
  );
}
