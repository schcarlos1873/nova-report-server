import { useEffect, useState, type FormEvent } from "react";
import { useSearchParams } from "react-router";
import { ConnectionTest } from "../components/ConnectionTest";
import { PencilIcon, TrashIcon } from "../components/Icons";
import { api } from "../api/endpoints";
import type { ConnectionProfile, DataSource } from "../api/types";
import { useSession } from "../auth/session";
import { Empty, ErrorBox, Field, Loading, Modal, Notice, PageHeader, Rich } from "../components/ui";
import { t as translateNow, useT } from "../i18n";
import { fmtDate } from "../lib/format";
import { useAsync } from "../lib/useAsync";

/** Providers com driver registrado no nova-connectors. */
const PROVIDERS: { id: string; label: string; kind: "server" | "file" | "rest"; defaultPort?: number }[] = [
  { id: "postgres", label: "PostgreSQL", kind: "server", defaultPort: 5432 },
  { id: "mysql", label: "MySQL / MariaDB", kind: "server", defaultPort: 3306 },
  { id: "mssql", label: "SQL Server", kind: "server", defaultPort: 1433 },
  { id: "sqlite", label: "SQLite", kind: "file" },
  { id: "csv", label: "CSV", kind: "file" },
  { id: "json", label: "JSON", kind: "file" },
  { id: "rest", label: "REST / HTTP", kind: "rest" },
];

/** Rótulo do provider no idioma atual (fontes de arquivo ganham o sufixo "(arquivo)"). */
function providerLabel(id: string): string {
  const p = PROVIDERS.find((x) => x.id === id);
  if (!p) return id;
  return p.kind === "file" ? `${p.label} ${translateNow("ds.fileKind")}` : p.label;
}

/** Porta padrão do provider (texto vazio para providers sem porta). */
export function defaultPort(provider: string): string {
  const port = PROVIDERS.find((x) => x.id === provider)?.defaultPort;
  return port ? String(port) : "";
}

/** Porta após trocar de provider: vazia ou igual à padrão do anterior → padrão do novo; personalizada → mantida. */
export function nextPortFor(current: string, from: string, to: string): string {
  const c = current.trim();
  return c === "" || c === defaultPort(from) ? defaultPort(to) : current;
}

/** Opção do driver SQL Server: aceita certificado autoassinado/antigo sem validar a cadeia. */
const TRUST_CERT = "trustServerCertificate";

/** Marcador exibido no campo quando já existe senha salva (não é a senha). */
const SECRET_MASK = "\u2022".repeat(8);

export function DataSourcesPage() {
  const { can } = useSession();
  const t = useT();
  const list = useAsync(() => api.dataSources(), []);
  const [editing, setEditing] = useState<DataSource | "new" | null>(null);
  const [toDelete, setToDelete] = useState<DataSource | null>(null);
  const [error, setError] = useState<unknown>(null);
  const writable = can("datasources.write");
  const [search, setSearch] = useSearchParams();

  // `?edit=<id>`: abre o editor direto (link "Editar fonte" da aba Fontes de dados do relatório)
  const editId = search.get("edit");
  useEffect(() => {
    if (!editId || !list.data || !writable) return;
    const found = list.data.find((d) => d.id === editId);
    if (found) setEditing(found);
    setSearch((q) => {
      q.delete("edit");
      return q;
    }, { replace: true });
  }, [editId, list.data, writable, setSearch]);

  async function remove() {
    if (!toDelete) return;
    setError(null);
    try {
      await api.deleteDataSource(toDelete.id);
      list.reload();
    } catch (err) {
      setError(err);
    }
    setToDelete(null);
  }

  return (
    <>
      <PageHeader
        title={t("nav.dataSources")}
        actions={
          writable && (
            <button type="button" className="btn-primary" onClick={() => setEditing("new")}>
              {t("ds.new")}
            </button>
          )
        }
      >
        <p className="subtitle">
          <Rich text={t("ds.subtitle")} values={{ ref: <code>connectionRef</code> }} />
        </p>
      </PageHeader>
      <ErrorBox error={list.error ?? error} />
      {list.loading && !list.data ? (
        <Loading />
      ) : list.data && list.data.length > 0 ? (
        <table className="table">
          <thead>
            <tr>
              <th>{t("ds.colName")}</th>
              <th>{t("ds.colProvider")}</th>
              <th>{t("ds.colTarget")}</th>
              <th>{t("ds.colSecret")}</th>
              <th>{t("ds.colUpdated")}</th>
              {writable && <th />}
            </tr>
          </thead>
          <tbody>
            {list.data.map((d) => (
              <tr key={d.id}>
                <td>
                  <code className="strong">{d.name}</code>
                  {d.needs_configuration && <span className="tag">{t("ds.needsConfig")}</span>}
                  {d.description && <div className="muted small">{d.description}</div>}
                </td>
                <td>{providerLabel(d.provider)}</td>
                <td className="mono small">{target(d.profile) ?? t("ds.connStringTarget")}</td>
                <td>{d.has_secret ? t("ds.secretSet") : "—"}</td>
                <td>{fmtDate(d.updated_at)}</td>
                {writable && (
                  <td className="row-actions">
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => setEditing(d)}
                      title={t("ds.editTitle", { name: d.name })}
                      aria-label={t("ds.editTitle", { name: d.name })}
                    >
                      <PencilIcon />
                    </button>
                    <button
                      type="button"
                      className="icon-btn danger"
                      onClick={() => setToDelete(d)}
                      title={t("ds.deleteNamed", { name: d.name })}
                      aria-label={t("ds.deleteNamed", { name: d.name })}
                    >
                      <TrashIcon />
                    </button>
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <Empty>{t("ds.empty")}</Empty>
      )}

      <Modal
        title={editing && editing !== "new" ? t("ds.editTitle", { name: editing.name }) : t("ds.newTitle")}
        open={!!editing}
        onClose={() => setEditing(null)}
        wide
      >
        {editing && (
          <DataSourceForm
            existing={editing === "new" ? null : editing}
            onDone={() => {
              setEditing(null);
              list.reload();
            }}
            onCancel={() => setEditing(null)}
          />
        )}
      </Modal>
      <Modal title={t("ds.deleteTitle")} open={!!toDelete} onClose={() => setToDelete(null)}>
        <p>
          <Rich text={t("ds.deleteConfirm")} values={{ name: <code>{toDelete?.name}</code> }} />
        </p>
        <div className="form-actions">
          <button type="button" onClick={() => setToDelete(null)}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn-danger" onClick={remove}>
            {t("common.delete")}
          </button>
        </div>
      </Modal>
    </>
  );
}

/** Destino resumido; `null` quando só há connection string (rótulo traduzido por quem chama). */
function target(p: ConnectionProfile): string | null {
  if (p.host) return `${p.host}${p.port ? ":" + p.port : ""}${p.database ? "/" + p.database : ""}`;
  if (p.path) return p.path;
  if (p.connectionString) return null;
  return "—";
}

function DataSourceForm({
  existing,
  onDone,
  onCancel,
}: {
  existing: DataSource | null;
  onDone: () => void;
  onCancel: () => void;
}) {
  const t = useT();
  const p = existing?.profile;
  const [name, setName] = useState(existing?.name ?? "");
  const [description, setDescription] = useState(existing?.description ?? "");
  const [provider, setProvider] = useState(p?.provider ?? "postgres");
  const [host, setHost] = useState(p?.host ?? "");
  const [port, setPort] = useState(p?.port ? String(p.port) : existing ? "" : defaultPort(provider));
  const [database, setDatabase] = useState(p?.database ?? "");
  const [username, setUsername] = useState(p?.username ?? "");
  const [path, setPath] = useState(p?.path ?? "");
  const [connectionString, setConnectionString] = useState(p?.connectionString ?? "");
  const [useTls, setUseTls] = useState(p?.useTls ?? true);
  // `trustServerCertificate` (SQL Server) tem caixa própria; o resto das opções fica no JSON avançado
  const [trustCert, setTrustCert] = useState(String(p?.options?.[TRUST_CERT]) === "true");
  const [options, setOptions] = useState(() => {
    const rest = { ...(p?.options ?? {}) };
    delete rest[TRUST_CERT];
    return Object.keys(rest).length ? JSON.stringify(rest, null, 2) : "";
  });
  // Senha salva nunca volta da API: o campo mostra uma máscara; enquanto ela estiver lá, a senha salva
  // é mantida (e usada no teste de conexão). Digitar substitui.
  const [secret, setSecret] = useState(existing?.has_secret ? SECRET_MASK : "");
  const newSecret = secret !== SECRET_MASK ? secret : "";
  const [clearSecret, setClearSecret] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const kind = PROVIDERS.find((x) => x.id === provider)?.kind ?? "server";

  /** Troca de provider: traz a porta padrão do novo provider, salvo se o usuário digitou outra. */
  function changeProvider(next: string) {
    if (nextPortFor(port, provider, next) !== port) setPort(nextPortFor(port, provider, next));
    setProvider(next);
  }

  /** Perfil a partir do formulário; `null` se as opções avançadas forem JSON inválido (erro já exibido). */
  function buildProfile(): ConnectionProfile | null {
    let parsedOptions: Record<string, unknown> | undefined;
    if (options.trim()) {
      try {
        const v = JSON.parse(options);
        if (typeof v !== "object" || v === null || Array.isArray(v)) throw new Error();
        parsedOptions = v;
      } catch {
        setError(new Error(t("ds.invalidOptions")));
        return null;
      }
    }
    const profile: ConnectionProfile = { provider };
    if (kind === "server") {
      if (host.trim()) profile.host = host.trim();
      if (port.trim()) profile.port = Number(port);
      if (database.trim()) profile.database = database.trim();
      if (username.trim()) profile.username = username.trim();
      if (connectionString.trim()) profile.connectionString = connectionString.trim();
      profile.useTls = useTls;
    } else if (kind === "file") {
      if (path.trim()) profile.path = path.trim();
    } else {
      if (host.trim()) profile.host = host.trim();
      if (username.trim()) profile.username = username.trim();
    }
    const withTrust = { ...(parsedOptions ?? {}) } as Record<string, string>;
    delete withTrust[TRUST_CERT];
    if (provider === "mssql" && useTls && trustCert) withTrust[TRUST_CERT] = "true";
    if (Object.keys(withTrust).length) profile.options = withTrust;
    return profile;
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    const profile = buildProfile();
    if (!profile) return;
    setBusy(true);
    try {
      if (existing) {
        await api.updateDataSource(existing.id, {
          description,
          profile,
          ...(newSecret ? { secret: newSecret } : clearSecret ? { clear_secret: true } : {}),
        });
      } else {
        await api.createDataSource({ name: name.trim(), description, profile, ...(newSecret ? { secret: newSecret } : {}) });
      }
      onDone();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} autoComplete="off">
      <ErrorBox error={error} />
      <div className="row">
        <Field label={t("ds.name")} hint={existing ? t("ds.nameFixed") : t("ds.nameHint")}>
          <input required value={name} onChange={(e) => setName(e.target.value)} disabled={!!existing} maxLength={200} />
        </Field>
        <Field label={t("ds.provider")}>
          <select value={provider} onChange={(e) => changeProvider(e.target.value)}>
            {PROVIDERS.map((x) => (
              <option key={x.id} value={x.id}>
                {providerLabel(x.id)}
              </option>
            ))}
            {!PROVIDERS.some((x) => x.id === provider) && <option value={provider}>{provider}</option>}
          </select>
        </Field>
      </div>
      <Field label={t("ds.description")}>
        <input value={description} onChange={(e) => setDescription(e.target.value)} />
      </Field>

      {kind === "server" && (
        <>
          <div className="row">
            <Field label={t("ds.host")}>
              <input value={host} onChange={(e) => setHost(e.target.value)} />
            </Field>
            <Field label={t("ds.port")}>
              <input inputMode="numeric" pattern="\d*" value={port} onChange={(e) => setPort(e.target.value)} />
            </Field>
          </div>
          <div className="row">
            <Field label={t("ds.database")}>
              <input value={database} onChange={(e) => setDatabase(e.target.value)} />
            </Field>
            <Field label={t("ds.username")}>
              <input value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="off" />
            </Field>
          </div>
          <Field label={t("ds.connectionString")} hint={t("ds.connectionStringHint")}>
            <input className="mono" value={connectionString} onChange={(e) => setConnectionString(e.target.value)} />
          </Field>
          <label className="check">
            <input type="checkbox" checked={useTls} onChange={(e) => setUseTls(e.target.checked)} /> {t("ds.useTls")}
          </label>
          {provider === "mssql" && useTls && (
            <>
              <label className="check">
                <input type="checkbox" checked={trustCert} onChange={(e) => setTrustCert(e.target.checked)} />{" "}
                {t("ds.trustCert")}
              </label>
              {trustCert && <p className="field-hint">{t("ds.trustCertHint")}</p>}
            </>
          )}
        </>
      )}
      {kind === "file" && (
        <Field label={t("ds.filePath")} hint={t("ds.filePathHint")}>
          <input className="mono" value={path} onChange={(e) => setPath(e.target.value)} />
        </Field>
      )}
      {kind === "rest" && (
        <>
          <Field label={t("ds.baseUrl")}>
            <input className="mono" value={host} onChange={(e) => setHost(e.target.value)} />
          </Field>
          <Field label={t("ds.username")}>
            <input value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="off" />
          </Field>
        </>
      )}

      <Field label={t("ds.secret")} hint={existing?.has_secret ? t("ds.secretKeep") : t("ds.secretNew")}>
        <input
          type="password"
          autoComplete="new-password"
          value={clearSecret ? "" : secret}
          // ao focar a máscara, seleciona tudo: digitar já substitui a senha salva
          onFocus={(e) => secret === SECRET_MASK && e.currentTarget.select()}
          onChange={(e) => setSecret(e.target.value)}
          disabled={clearSecret}
        />
      </Field>
      {existing?.has_secret && (
        <label className="check">
          <input type="checkbox" checked={clearSecret} onChange={(e) => setClearSecret(e.target.checked)} />{" "}
          {t("ds.clearSecret")}
        </label>
      )}
      <details>
        <summary>{t("ds.advanced")}</summary>
        <textarea className="mono" rows={4} value={options} onChange={(e) => setOptions(e.target.value)} placeholder="{}" />
      </details>
      {kind === "file" && (
        <Notice kind="warning">{t("ds.fileWarning")}</Notice>
      )}
      <div className="form-actions">
        <ConnectionTest
          className=""
          label={t("conn.testForm")}
          disabled={busy}
          run={async () => {
            setError(null);
            const profile = buildProfile();
            if (!profile) throw new Error(t("ds.invalidOptions"));
            return api.testDataSourceDraft({
              // "remover senha" marcado: não envia o id, para o servidor não reaproveitar a senha salva
              ...(existing && !clearSecret ? { id: existing.id } : {}),
              name: (existing?.name ?? name.trim()) || undefined,
              profile,
              ...(newSecret && !clearSecret ? { secret: newSecret } : {}),
            });
          }}
        />
        <span className="spacer" />
        <button type="button" onClick={onCancel}>
          {t("common.cancel")}
        </button>
        <button type="submit" className="btn-primary" disabled={busy}>
          {busy ? t("common.saving") : t("common.save")}
        </button>
      </div>
    </form>
  );
}
