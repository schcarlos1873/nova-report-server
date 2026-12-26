import { Fragment, useEffect, useRef, type ReactNode } from "react";
import { ApiError } from "../api/client";
import type { Issue } from "../api/types";
import { useT } from "../i18n";

export function ErrorBox({ error }: { error: unknown }) {
  if (!error) return null;
  const msg = error instanceof Error ? error.message : String(error);
  const issues = error instanceof ApiError ? error.issues : [];
  return (
    <div className="alert alert-error" role="alert">
      <div>{msg}</div>
      {issues.length > 0 && <IssueList issues={issues} />}
    </div>
  );
}

export function IssueList({ issues }: { issues: Issue[] }) {
  const t = useT();
  return (
    <ul className="issues">
      {issues.map((i, n) => (
        <li key={n} className={i.severity === "error" ? "issue-error" : "issue-warning"}>
          <strong>{i.severity === "error" ? t("common.error") : t("common.warning")}</strong>
          {i.code === "server_policy" && <span className="tag">{t("ui.serverPolicy")}</span>}
          {i.code === "data_source" && <span className="tag">{t("ui.dataSource")}</span>}
          {i.path && <code>{i.path}</code>} {i.message}
        </li>
      ))}
    </ul>
  );
}

export function Notice({ kind = "info", children }: { kind?: "info" | "success" | "warning"; children: ReactNode }) {
  return (
    <div className={`alert alert-${kind}`} role="status">
      {children}
    </div>
  );
}

export function Loading({ label }: { label?: string }) {
  const t = useT();
  return (
    <div className="loading" aria-busy="true">
      {label ?? t("common.loading")}
    </div>
  );
}

export function Empty({ children }: { children: ReactNode }) {
  return <div className="empty">{children}</div>;
}

export function PageHeader({ title, actions, children }: { title: ReactNode; actions?: ReactNode; children?: ReactNode }) {
  return (
    <header className="page-header">
      <div>
        <h1>{title}</h1>
        {children}
      </div>
      {actions && <div className="actions">{actions}</div>}
    </header>
  );
}

/** Modal acessível sobre `<dialog>` nativo (foco, Esc e backdrop pelo navegador). */
export function Modal({
  title,
  open,
  onClose,
  children,
  wide = false,
}: {
  title: string;
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}) {
  const t = useT();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) d.showModal();
    if (!open && d.open) d.close();
  }, [open]);
  return (
    <dialog
      ref={ref}
      className={wide ? "modal modal-wide" : "modal"}
      onClose={onClose}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      {open && (
        <>
          <div className="modal-head">
            <h2>{title}</h2>
            <button type="button" className="btn-icon" aria-label={t("common.close")} onClick={onClose}>
              ×
            </button>
          </div>
          <div className="modal-body">{children}</div>
        </>
      )}
    </dialog>
  );
}

export function Field({
  label,
  hint,
  error,
  children,
}: {
  label: string;
  hint?: ReactNode;
  error?: string;
  children: ReactNode;
}) {
  return (
    <label className={error ? "field field-invalid" : "field"}>
      <span className="field-label">{label}</span>
      {children}
      {error ? <span className="field-error">{error}</span> : hint ? <span className="field-hint">{hint}</span> : null}
    </label>
  );
}

export function StatusBadge({ status }: { status: string | null | undefined }) {
  const t = useT();
  if (!status) return <span className="badge">—</span>;
  const label =
    status === "running"
      ? t("ui.statusRunning")
      : status === "succeeded"
        ? t("ui.statusSucceeded")
        : status === "failed"
          ? t("ui.statusFailed")
          : status;
  return <span className={`badge badge-${status}`}>{label}</span>;
}

export function Pager({
  offset,
  limit,
  count,
  onChange,
}: {
  offset: number;
  limit: number;
  count: number;
  onChange: (offset: number) => void;
}) {
  const t = useT();
  if (offset === 0 && count < limit) return null;
  return (
    <div className="pager">
      <button type="button" disabled={offset === 0} onClick={() => onChange(Math.max(0, offset - limit))}>
        {t("ui.prev")}
      </button>
      <span>
        {count === 0 ? offset : offset + 1}–{offset + count}
      </span>
      <button type="button" disabled={count < limit} onClick={() => onChange(offset + limit)}>
        {t("ui.next")}
      </button>
    </div>
  );
}

/**
 * Texto traduzido com marcadores `{nome}` substituídos por elementos (ex.: `<code>`).
 * Usar com `t(chave)` sem parâmetros: os marcadores chegam intactos e são trocados aqui.
 */
export function Rich({ text, values }: { text: string; values: Record<string, ReactNode> }) {
  const parts = text.split(/\{(\w+)\}/);
  return (
    <>
      {parts.map((part, i) =>
        i % 2 === 1 ? <Fragment key={i}>{part in values ? values[part] : `{${part}}`}</Fragment> : part,
      )}
    </>
  );
}
