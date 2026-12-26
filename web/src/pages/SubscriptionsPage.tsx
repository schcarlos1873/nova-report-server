import { useEffect, useMemo, useState, type FormEvent } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router";
import { api } from "../api/endpoints";
import type { DeliveryKind, OutputFormat, ParameterDef, ReportSummary, Subscription, SubscriptionBody } from "../api/types";
import { useMe, useSession } from "../auth/session";
import { ParamFields } from "../components/ParamFields";
import { Empty, ErrorBox, Field, Loading, Modal, PageHeader, StatusBadge } from "../components/ui";
import { t as translateNow, useLocale, useT, type MessageKey } from "../i18n";
import { fmtDate } from "../lib/format";
import { buildParameters, formFromValues, type ParamForm } from "../lib/params";
import { useAsync } from "../lib/useAsync";

const CRON_PRESETS: { label: MessageKey; cron: string }[] = [
  { label: "subs.cronDaily", cron: "0 8 * * *" },
  { label: "subs.cronWeekdays", cron: "0 8 * * 1-5" },
  { label: "subs.cronMondays", cron: "0 8 * * 1" },
  { label: "subs.cronMonthly", cron: "0 8 1 * *" },
  { label: "subs.cronHourly", cron: "0 * * * *" },
];

/** Rótulo do preset no idioma atual (traduzido a cada chamada) ou a própria expressão. */
function describeCron(cron: string): string {
  const preset = CRON_PRESETS.find((p) => p.cron === cron.trim());
  return preset ? translateNow(preset.label) : cron;
}

/** Nomes dos relatórios das assinaturas (a API devolve só `report_id`). */
async function loadReportNames(subs: Subscription[]): Promise<Record<string, string>> {
  const ids = [...new Set(subs.map((s) => s.report_id))];
  const results = await Promise.allSettled(ids.map((id) => api.report(id)));
  const names: Record<string, string> = {};
  results.forEach((r, i) => {
    if (r.status === "fulfilled") names[ids[i]] = `${r.value.folder === "/" ? "" : r.value.folder}/${r.value.name}`;
  });
  return names;
}

export function SubscriptionsPage() {
  const me = useMe();
  const { can } = useSession();
  const t = useT();
  const data = useAsync(async () => {
    const subs = await api.subscriptions();
    const [names, users] = await Promise.all([
      loadReportNames(subs),
      can("users.admin") ? api.users().catch(() => []) : Promise.resolve([]),
    ]);
    const owners: Record<string, string> = Object.fromEntries(users.map((u) => [u.id, u.display_name || u.username]));
    return { subs, names, owners };
  }, []);
  const [toDelete, setToDelete] = useState<Subscription | null>(null);
  const [error, setError] = useState<unknown>(null);

  async function remove() {
    if (!toDelete) return;
    setError(null);
    try {
      await api.deleteSubscription(toDelete.id);
      setToDelete(null);
      data.reload();
    } catch (err) {
      setError(err);
      setToDelete(null);
    }
  }

  const showOwner = can("subscriptions.admin");

  return (
    <>
      <PageHeader
        title={t("nav.subscriptions")}
        actions={
          can("reports.execute") && (
            <Link className="btn btn-primary" to="/subscriptions/new">
              {t("subs.new")}
            </Link>
          )
        }
      >
        <p className="subtitle">
          {showOwner ? t("subs.subtitleAll") : t("subs.subtitleOwn")}
        </p>
      </PageHeader>
      <ErrorBox error={data.error ?? error} />
      {data.loading && !data.data ? (
        <Loading />
      ) : data.data && data.data.subs.length > 0 ? (
        <table className="table">
          <thead>
            <tr>
              <th>{t("subs.colReport")}</th>
              <th>{t("subs.colSchedule")}</th>
              <th>{t("subs.colDelivery")}</th>
              {showOwner && <th>{t("subs.colOwner")}</th>}
              <th>{t("subs.colNext")}</th>
              <th>{t("subs.colLast")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {data.data.subs.map((s) => (
              <tr key={s.id} className={s.enabled ? undefined : "row-disabled"}>
                <td>
                  <Link to={`/subscriptions/${s.id}`} className="strong">
                    {data.data!.names[s.report_id] ?? s.report_id}
                  </Link>
                  {s.description && <div className="muted small">{s.description}</div>}
                </td>
                <td>
                  {describeCron(s.cron_expression)}
                  <div className="muted small">{s.timezone}</div>
                </td>
                <td>
                  {s.format.toUpperCase()} ·{" "}
                  {s.delivery_kind === "email"
                    ? t("subs.deliveryEmail", { n: s.delivery_config.to?.length ?? 0 })
                    : t("subs.deliveryFile", { path: s.delivery_config.path ?? "" })}
                </td>
                {showOwner && <td>{s.owner_id === me.user.id ? t("subs.you") : data.data!.owners[s.owner_id] ?? s.owner_id.slice(0, 8)}</td>}
                <td>{s.enabled ? fmtDate(s.next_run_at) : <span className="tag">{t("subs.disabled")}</span>}</td>
                <td>
                  <StatusBadge status={s.last_status} /> {fmtDate(s.last_run_at)}
                  {s.last_error && (
                    <div className="small error-text" title={s.last_error}>
                      {s.last_error.length > 80 ? s.last_error.slice(0, 80) + "…" : s.last_error}
                    </div>
                  )}
                </td>
                <td className="row-actions">
                  <button type="button" className="btn-link danger" onClick={() => setToDelete(s)}>
                    {t("common.delete")}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <Empty>{t("subs.empty")}</Empty>
      )}
      <Modal title={t("subs.deleteTitle")} open={!!toDelete} onClose={() => setToDelete(null)}>
        <p>{t("subs.deleteConfirm")}</p>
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

const TIMEZONES: string[] = (() => {
  try {
    return (Intl as unknown as { supportedValuesOf(k: string): string[] }).supportedValuesOf("timeZone");
  } catch {
    return ["America/Sao_Paulo", "UTC"];
  }
})();

export function SubscriptionEditPage() {
  const { id } = useParams();
  const [search] = useSearchParams();
  const isNew = !id;
  const t = useT();
  const existing = useAsync(() => (id ? api.subscription(id) : Promise.resolve(null)), [id]);
  // Para escolher o relatório numa assinatura nova (até 500, recursivo a partir da raiz).
  const reports = useAsync(
    () => (isNew ? api.searchReports("", undefined, 500) : Promise.resolve<ReportSummary[]>([])),
    [isNew],
  );

  if (existing.loading || reports.loading) return <Loading />;
  if (existing.error) {
    return (
      <>
        <PageHeader title={t("subs.title")} />
        <ErrorBox error={existing.error} />
      </>
    );
  }
  return (
    <SubscriptionForm
      key={id ?? "new"}
      existing={existing.data ?? null}
      initialReportId={existing.data?.report_id ?? search.get("report") ?? ""}
      reports={reports.data ?? []}
    />
  );
}

function SubscriptionForm({
  existing,
  initialReportId,
  reports,
}: {
  existing: Subscription | null;
  initialReportId: string;
  reports: ReportSummary[];
}) {
  const navigate = useNavigate();
  const t = useT();
  const locale = useLocale();
  const [reportId, setReportId] = useState(initialReportId);
  const [description, setDescription] = useState(existing?.description ?? "");
  const [cron, setCron] = useState(existing?.cron_expression ?? "0 8 * * 1-5");
  const [timezone, setTimezone] = useState(
    existing?.timezone ?? (TIMEZONES.includes("America/Sao_Paulo") ? "America/Sao_Paulo" : "UTC"),
  );
  const [format, setFormat] = useState<OutputFormat>(existing?.format ?? "pdf");
  const [kind, setKind] = useState<DeliveryKind>(existing?.delivery_kind ?? "email");
  const [to, setTo] = useState((existing?.delivery_config.to ?? []).join(", "));
  const [subject, setSubject] = useState(existing?.delivery_config.subject ?? "");
  const [path, setPath] = useState(existing?.delivery_config.path ?? "");
  const [enabled, setEnabled] = useState(existing?.enabled ?? true);
  const [form, setForm] = useState<ParamForm>({});
  const [paramErrors, setParamErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const reportName = useAsync(
    () => (reportId && !reports.some((r) => r.id === reportId) ? api.report(reportId) : Promise.resolve(null)),
    [reportId],
  );
  const defs = useAsync<ParameterDef[]>(() => (reportId ? api.parameters(reportId) : Promise.resolve([])), [reportId]);

  // Ao carregar os parâmetros, preenche com os valores salvos na assinatura.
  useEffect(() => {
    if (defs.data) setForm(formFromValues(defs.data, existing?.report_id === reportId ? existing?.parameters : null));
  }, [defs.data, existing, reportId]);

  const options = useMemo(
    () =>
      [...reports].sort((a, b) => (a.folder + "/" + a.name).localeCompare(b.folder + "/" + b.name, locale)),
    [reports, locale],
  );

  async function submit(e: FormEvent) {
    e.preventDefault();
    const built = buildParameters(defs.data ?? [], form);
    setParamErrors(built.errors);
    if (Object.keys(built.errors).length > 0) return;
    const body: SubscriptionBody = {
      report_id: reportId,
      description: description.trim(),
      cron_expression: cron.trim(),
      timezone: timezone.trim(),
      format,
      parameters: built.values,
      delivery_kind: kind,
      delivery_config:
        kind === "email"
          ? {
              to: to
                .split(/[,;\s]+/)
                .map((x) => x.trim())
                .filter(Boolean),
              ...(subject.trim() ? { subject: subject.trim() } : {}),
            }
          : { path: path.trim() },
      enabled,
    };
    setBusy(true);
    setError(null);
    try {
      if (existing) await api.replaceSubscription(existing.id, body);
      else await api.createSubscription(body);
      navigate("/subscriptions");
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <PageHeader title={existing ? t("subs.editTitle") : t("subs.new")} />
      <form className="card form-narrow" onSubmit={submit}>
        <ErrorBox error={error} />
        {existing?.last_error && (
          <div className="alert alert-warning">
            {t("subs.lastFailed", { date: fmtDate(existing.last_run_at), error: existing.last_error })}
          </div>
        )}
        <Field label={t("subs.report")} hint={existing ? t("subs.reportFixed") : undefined}>
          {existing ? (
            <input value={reportName.data ? `${reportName.data.folder}/${reportName.data.name}` : reportId} disabled />
          ) : (
            <select required value={reportId} onChange={(e) => setReportId(e.target.value)}>
              <option value="">{t("subs.select")}</option>
              {reportId && !options.some((r) => r.id === reportId) && (
                <option value={reportId}>{reportName.data ? reportName.data.name : reportId}</option>
              )}
              {options.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.folder === "/" ? "" : r.folder}/{r.name}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Field label={t("subs.description")}>
          <input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={500} />
        </Field>

        <fieldset>
          <legend>{t("subs.schedule")}</legend>
          <div className="row">
            <Field label={t("subs.frequency")}>
              <select
                value={CRON_PRESETS.some((p) => p.cron === cron) ? cron : "custom"}
                onChange={(e) => e.target.value !== "custom" && setCron(e.target.value)}
              >
                {CRON_PRESETS.map((p) => (
                  <option key={p.cron} value={p.cron}>
                    {t(p.label)}
                  </option>
                ))}
                <option value="custom">{t("subs.custom")}</option>
              </select>
            </Field>
            <Field label={t("subs.cron")} hint={t("subs.cronHint")}>
              <input required value={cron} onChange={(e) => setCron(e.target.value)} className="mono" />
            </Field>
          </div>
          <Field label={t("subs.timezone")}>
            <input required list="tz-list" value={timezone} onChange={(e) => setTimezone(e.target.value)} />
            <datalist id="tz-list">
              {TIMEZONES.map((tz) => (
                <option key={tz} value={tz} />
              ))}
            </datalist>
          </Field>
        </fieldset>

        <fieldset>
          <legend>{t("subs.delivery")}</legend>
          <div className="row">
            <Field label={t("subs.format")}>
              <select value={format} onChange={(e) => setFormat(e.target.value as OutputFormat)}>
                <option value="pdf">PDF</option>
                <option value="xlsx">Excel (XLSX)</option>
                <option value="csv">CSV</option>
              </select>
            </Field>
            <Field label={t("subs.kind")}>
              <select value={kind} onChange={(e) => setKind(e.target.value as DeliveryKind)}>
                <option value="email">{t("subs.kindEmail")}</option>
                <option value="file">{t("subs.kindFile")}</option>
              </select>
            </Field>
          </div>
          {kind === "email" ? (
            <>
              <Field label={t("subs.recipients")} hint={t("subs.recipientsHint")}>
                <textarea required rows={2} value={to} onChange={(e) => setTo(e.target.value)} />
              </Field>
              <Field label={t("subs.subject")} hint={t("subs.subjectHint")}>
                <input value={subject} onChange={(e) => setSubject(e.target.value)} maxLength={200} />
              </Field>
            </>
          ) : (
            <Field label={t("subs.subfolder")} hint={t("subs.subfolderHint")}>
              <input required value={path} onChange={(e) => setPath(e.target.value)} />
            </Field>
          )}
        </fieldset>

        {reportId && (
          <fieldset>
            <legend>{t("subs.parameters")}</legend>
            <ErrorBox error={defs.error} />
            {defs.loading ? (
              <Loading />
            ) : (
              <ParamFields defs={defs.data ?? []} form={form} errors={paramErrors} onChange={setForm} />
            )}
            <p className="muted small">{t("subs.dynamicNote")}</p>
          </fieldset>
        )}

        <label className="check">
          <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} /> {t("subs.enabled")}
        </label>

        <div className="form-actions">
          <button type="button" onClick={() => navigate("/subscriptions")}>
            {t("common.cancel")}
          </button>
          <button type="submit" className="btn-primary" disabled={busy || !reportId}>
            {busy ? t("common.saving") : t("common.save")}
          </button>
        </div>
      </form>
    </>
  );
}
