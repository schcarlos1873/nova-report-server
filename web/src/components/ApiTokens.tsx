// Tokens de API (automação, ex.: nova-report-print). O valor aparece uma única vez, na criação.
import { useState } from "react";
import { api } from "../api/endpoints";
import type { ApiToken, UserWithRoles } from "../api/types";
import { useT } from "../i18n";
import { fmtDate } from "../lib/format";
import { useAsync } from "../lib/useAsync";
import { Empty, ErrorBox, Field, Loading, Modal, Notice } from "./ui";

export function ApiTokensSection({ users }: { users: UserWithRoles[] }) {
  const t = useT();
  const tokens = useAsync(() => api.apiTokens(), []);
  const [creating, setCreating] = useState(false);
  const [created, setCreated] = useState<(ApiToken & { token: string }) | null>(null);
  const [toRevoke, setToRevoke] = useState<ApiToken | null>(null);
  const [error, setError] = useState<unknown>(null);

  async function revoke() {
    if (!toRevoke) return;
    setError(null);
    try {
      await api.revokeApiToken(toRevoke.id);
      tokens.reload();
    } catch (err) {
      setError(err);
    }
    setToRevoke(null);
  }

  const status = (k: ApiToken) =>
    k.revoked_at
      ? t("tokens.revoked")
      : k.expires_at && new Date(k.expires_at) <= new Date()
        ? t("tokens.expired")
        : t("tokens.active");

  return (
    <section className="tokens-section">
      <div className="section-head">
        <h2 className="section-title">{t("tokens.title")}</h2>
        <button type="button" onClick={() => setCreating(true)}>
          {t("tokens.new")}
        </button>
      </div>
      <p className="muted">{t("tokens.intro")}</p>
      <ErrorBox error={tokens.error ?? error} />
      {tokens.loading && !tokens.data ? (
        <Loading />
      ) : tokens.data && tokens.data.length > 0 ? (
        <table className="table">
          <thead>
            <tr>
              <th>{t("tokens.colName")}</th>
              <th>{t("tokens.colPrefix")}</th>
              <th>{t("tokens.colUser")}</th>
              <th>{t("tokens.colStatus")}</th>
              <th>{t("tokens.colExpires")}</th>
              <th>{t("tokens.colLastUsed")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {tokens.data.map((k) => (
              <tr key={k.id} className={k.revoked_at ? "row-disabled" : undefined}>
                <td>{k.name}</td>
                <td>
                  <code>{k.prefix}…</code>
                </td>
                <td>
                  <code>{k.username}</code>
                </td>
                <td>{status(k)}</td>
                <td>{k.expires_at ? fmtDate(k.expires_at) : t("tokens.never")}</td>
                <td>{fmtDate(k.last_used_at)}</td>
                <td className="row-actions">
                  {!k.revoked_at && (
                    <button type="button" className="btn-link danger" onClick={() => setToRevoke(k)}>
                      {t("tokens.revoke")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <Empty>{t("tokens.empty")}</Empty>
      )}

      <Modal title={t("tokens.new")} open={creating} onClose={() => setCreating(false)}>
        {creating && (
          <TokenForm
            users={users.filter((u) => u.is_active)}
            onCancel={() => setCreating(false)}
            onCreated={(c) => {
              setCreating(false);
              setCreated(c);
              tokens.reload();
            }}
          />
        )}
      </Modal>
      <Modal title={t("tokens.createdTitle")} open={!!created} onClose={() => setCreated(null)}>
        {created && <CreatedToken token={created.token} onClose={() => setCreated(null)} />}
      </Modal>
      <Modal title={t("tokens.revokeTitle")} open={!!toRevoke} onClose={() => setToRevoke(null)}>
        <p>{t("tokens.revokeConfirm", { name: toRevoke?.name ?? "" })}</p>
        <div className="form-actions">
          <button type="button" onClick={() => setToRevoke(null)}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn-danger" onClick={revoke}>
            {t("tokens.revoke")}
          </button>
        </div>
      </Modal>
    </section>
  );
}

function TokenForm({
  users,
  onCancel,
  onCreated,
}: {
  users: UserWithRoles[];
  onCancel: () => void;
  onCreated: (t: ApiToken & { token: string }) => void;
}) {
  const t = useT();
  const [name, setName] = useState("");
  const [userId, setUserId] = useState(users[0]?.id ?? "");
  const [days, setDays] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const daysNum = days.trim() ? Number(days) : undefined;
  const invalid = !name.trim() || !userId || (daysNum !== undefined && !(Number.isInteger(daysNum) && daysNum >= 1 && daysNum <= 3650));
  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        if (invalid) return;
        setBusy(true);
        setError(null);
        try {
          onCreated(await api.createApiToken({ name: name.trim(), user_id: userId, expires_in_days: daysNum }));
        } catch (err) {
          setError(err);
        } finally {
          setBusy(false);
        }
      }}
    >
      <ErrorBox error={error} />
      <Field label={t("tokens.name")} hint={t("tokens.nameHint")}>
        <input autoFocus required maxLength={100} value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={t("tokens.user")} hint={t("tokens.userHint")}>
        <select value={userId} onChange={(e) => setUserId(e.target.value)}>
          {users.map((u) => (
            <option key={u.id} value={u.id}>
              {u.username} ({u.roles.join(", ") || "—"})
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("tokens.expiresInDays")} hint={t("tokens.expiresHint")}>
        <input type="number" min={1} max={3650} value={days} onChange={(e) => setDays(e.target.value)} />
      </Field>
      <div className="form-actions">
        <button type="button" onClick={onCancel}>
          {t("common.cancel")}
        </button>
        <button type="submit" className="btn-primary" disabled={invalid || busy}>
          {busy ? t("common.saving") : t("tokens.create")}
        </button>
      </div>
    </form>
  );
}

function CreatedToken({ token, onClose }: { token: string; onClose: () => void }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  return (
    <div>
      <Notice kind="warning">{t("tokens.showOnce")}</Notice>
      <div className="token-value">
        <code>{token}</code>
        <button
          type="button"
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(token);
              setCopied(true);
            } catch {
              setCopied(false);
            }
          }}
        >
          {copied ? t("tokens.copied") : t("tokens.copy")}
        </button>
      </div>
      <p className="muted">{t("tokens.usage")}</p>
      <div className="form-actions">
        <button type="button" className="btn-primary" onClick={onClose}>
          {t("common.close")}
        </button>
      </div>
    </div>
  );
}
