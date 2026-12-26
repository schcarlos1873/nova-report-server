import { Fragment, useState } from "react";
import { Link, useSearchParams } from "react-router";
import { api } from "../api/endpoints";
import type { ExecutionStatus } from "../api/types";
import { useMe, useSession } from "../auth/session";
import { Empty, ErrorBox, Loading, PageHeader, Pager, StatusBadge } from "../components/ui";
import { useT } from "../i18n";
import { fmtBytes, fmtDate, fmtDuration } from "../lib/format";
import { useAsync } from "../lib/useAsync";

const LIMIT = 50;

export function ExecutionsPage() {
  const me = useMe();
  const { can } = useSession();
  const t = useT();
  const [search, setSearch] = useSearchParams();
  const reportId = search.get("report_id") ?? "";
  const userId = search.get("user_id") ?? "";
  const status = (search.get("status") ?? "") as ExecutionStatus | "";
  const offset = Math.max(0, Number(search.get("offset") ?? 0) || 0);
  const [expanded, setExpanded] = useState<string | null>(null);

  const users = useAsync(
    () => (can("users.admin") ? api.users() : Promise.resolve([])),
    [me.user.id],
  );
  const names: Record<string, string> = Object.fromEntries(
    (users.data ?? []).map((u) => [u.id, u.display_name || u.username]),
  );
  names[me.user.id] = t("exec.you");

  const list = useAsync(
    () => api.executions({ report_id: reportId || undefined, user_id: userId || undefined, status, limit: LIMIT, offset }),
    [reportId, userId, status, offset],
  );

  function set(key: string, value: string) {
    const next = new URLSearchParams(search);
    if (value) next.set(key, value);
    else next.delete(key);
    if (key !== "offset") next.delete("offset");
    setSearch(next);
  }

  const seeAll = can("executions.read_all");

  return (
    <>
      <PageHeader title={t("nav.executions")}>
        <p className="subtitle">{seeAll ? t("exec.subtitleAll") : t("exec.subtitleOwn")}</p>
      </PageHeader>
      <div className="filters">
        <select value={status} onChange={(e) => set("status", e.target.value)} aria-label={t("exec.status")}>
          <option value="">{t("exec.allStatus")}</option>
          <option value="running">{t("exec.statusRunning")}</option>
          <option value="succeeded">{t("exec.statusSucceeded")}</option>
          <option value="failed">{t("exec.statusFailed")}</option>
        </select>
        {seeAll && can("users.admin") && (
          <select value={userId} onChange={(e) => set("user_id", e.target.value)} aria-label={t("exec.user")}>
            <option value="">{t("exec.allUsers")}</option>
            {(users.data ?? []).map((u) => (
              <option key={u.id} value={u.id}>
                {u.display_name || u.username}
              </option>
            ))}
          </select>
        )}
        {reportId && (
          <button type="button" className="btn-chip" onClick={() => set("report_id", "")}>
            {t("exec.filteredReport")}
          </button>
        )}
        <button type="button" onClick={list.reload}>
          {t("exec.refresh")}
        </button>
      </div>
      <ErrorBox error={list.error} />
      {list.loading && !list.data ? (
        <Loading />
      ) : list.data && list.data.length > 0 ? (
        <>
          <table className="table">
            <thead>
              <tr>
                <th>{t("exec.colStart")}</th>
                <th>{t("exec.colReport")}</th>
                <th>{t("exec.colSource")}</th>
                {seeAll && <th>{t("exec.user")}</th>}
                <th>{t("exec.colFormat")}</th>
                <th>{t("exec.status")}</th>
                <th className="num">{t("exec.colDuration")}</th>
                <th className="num">{t("exec.colSize")}</th>
              </tr>
            </thead>
            <tbody>
              {list.data.map((x) => (
                <Fragment key={x.id}>
                  <tr
                    className={x.error || x.parameters ? "clickable" : undefined}
                    onClick={() => (x.error || x.parameters) && setExpanded(expanded === x.id ? null : x.id)}
                  >
                    <td>{fmtDate(x.started_at)}</td>
                    <td>
                      {x.report_id ? <Link to={`/reports/${x.report_id}`}>{x.report_name}</Link> : x.report_name}
                      {x.report_version && <span className="muted small"> v{x.report_version}</span>}
                    </td>
                    <td>{x.source === "subscription" ? t("exec.sourceSubscription") : t("exec.sourcePortal")}</td>
                    {seeAll && <td>{x.user_id ? names[x.user_id] ?? x.user_id.slice(0, 8) : "—"}</td>}
                    <td>{x.format.toUpperCase()}</td>
                    <td>
                      <StatusBadge status={x.status} />
                    </td>
                    <td className="num">{fmtDuration(x.duration_ms)}</td>
                    <td className="num">{fmtBytes(x.byte_count)}</td>
                  </tr>
                  {expanded === x.id && (
                    <tr className="row-detail">
                      <td colSpan={seeAll ? 8 : 7}>
                        {x.error && <div className="error-text">{x.error}</div>}
                        {x.parameters && <pre className="mono small">{JSON.stringify(x.parameters, null, 2)}</pre>}
                      </td>
                    </tr>
                  )}
                </Fragment>
              ))}
            </tbody>
          </table>
          <Pager offset={offset} limit={LIMIT} count={list.data.length} onChange={(o) => set("offset", String(o))} />
        </>
      ) : (
        <Empty>{t("exec.empty")}</Empty>
      )}
    </>
  );
}
