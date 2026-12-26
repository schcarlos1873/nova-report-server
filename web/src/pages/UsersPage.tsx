import { useState, type FormEvent } from "react";
import { api } from "../api/endpoints";
import { ApiTokensSection } from "../components/ApiTokens";
import type { Role, UserWithRoles } from "../api/types";
import { useMe } from "../auth/session";
import { Empty, ErrorBox, Field, Loading, Modal, PageHeader, Rich } from "../components/ui";
import { useT } from "../i18n";
import { fmtDate } from "../lib/format";
import { useAsync } from "../lib/useAsync";

export const MIN_PASSWORD = 10;

export function UsersPage() {
  const me = useMe();
  const t = useT();
  const data = useAsync(async () => {
    const [users, roles] = await Promise.all([api.users(), api.roles()]);
    return { users, roles };
  }, []);
  const [editing, setEditing] = useState<UserWithRoles | "new" | null>(null);
  const [toDelete, setToDelete] = useState<UserWithRoles | null>(null);
  const [error, setError] = useState<unknown>(null);

  async function remove() {
    if (!toDelete) return;
    setError(null);
    try {
      await api.deleteUser(toDelete.id);
      data.reload();
    } catch (err) {
      setError(err);
    }
    setToDelete(null);
  }

  return (
    <>
      <PageHeader
        title={t("nav.users")}
        actions={
          <button type="button" className="btn-primary" onClick={() => setEditing("new")}>
            {t("users.new")}
          </button>
        }
      />
      <ErrorBox error={data.error ?? error} />
      {data.loading && !data.data ? (
        <Loading />
      ) : data.data && data.data.users.length > 0 ? (
        <table className="table">
          <thead>
            <tr>
              <th>{t("users.colUser")}</th>
              <th>{t("users.colName")}</th>
              <th>{t("users.colEmail")}</th>
              <th>{t("users.colRoles")}</th>
              <th>{t("users.colLastLogin")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {data.data.users.map((u) => (
              <tr key={u.id} className={u.is_active ? undefined : "row-disabled"}>
                <td>
                  <code>{u.username}</code> {!u.is_active && <span className="tag">{t("users.inactive")}</span>}
                </td>
                <td>{u.display_name || "—"}</td>
                <td>{u.email ?? "—"}</td>
                <td>{u.roles.join(", ") || "—"}</td>
                <td>{fmtDate(u.last_login_at)}</td>
                <td className="row-actions">
                  <button type="button" className="btn-link" onClick={() => setEditing(u)}>
                    {t("common.edit")}
                  </button>
                  {u.id !== me.user.id && (
                    <button type="button" className="btn-link danger" onClick={() => setToDelete(u)}>
                      {t("common.delete")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <Empty>{t("users.empty")}</Empty>
      )}
      {data.data && data.data.users.length >= 500 && <p className="muted">{t("users.first500")}</p>}
      {data.data && <ApiTokensSection users={data.data.users} />}

      <Modal
        title={editing && editing !== "new" ? t("users.editTitle", { name: editing.username }) : t("users.new")}
        open={!!editing}
        onClose={() => setEditing(null)}
      >
        {editing && data.data && (
          <UserForm
            existing={editing === "new" ? null : editing}
            roles={data.data.roles}
            isSelf={editing !== "new" && editing.id === me.user.id}
            onDone={() => {
              setEditing(null);
              data.reload();
            }}
            onCancel={() => setEditing(null)}
          />
        )}
      </Modal>
      <Modal title={t("users.deleteTitle")} open={!!toDelete} onClose={() => setToDelete(null)}>
        <p>
          <Rich text={t("users.deleteConfirm")} values={{ user: <code>{toDelete?.username}</code> }} />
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

function UserForm({
  existing,
  roles,
  isSelf,
  onDone,
  onCancel,
}: {
  existing: UserWithRoles | null;
  roles: Role[];
  isSelf: boolean;
  onDone: () => void;
  onCancel: () => void;
}) {
  const t = useT();
  const [username, setUsername] = useState(existing?.username ?? "");
  const [displayName, setDisplayName] = useState(existing?.display_name ?? "");
  const [email, setEmail] = useState(existing?.email ?? "");
  const [password, setPassword] = useState("");
  const [selected, setSelected] = useState<string[]>(existing?.roles ?? ["browser"]);
  const [active, setActive] = useState(existing?.is_active ?? true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  function toggle(role: string) {
    setSelected((s) => (s.includes(role) ? s.filter((r) => r !== role) : [...s, role]));
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (password && password.length < MIN_PASSWORD) {
      setError(new Error(t("users.passwordMin", { n: MIN_PASSWORD })));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (existing) {
        await api.updateUser(existing.id, {
          display_name: displayName,
          email: email.trim() ? email.trim() : null,
          is_active: active,
          roles: selected,
          ...(password ? { password } : {}),
        });
      } else {
        await api.createUser({
          username: username.trim(),
          password,
          display_name: displayName || undefined,
          email: email.trim() || undefined,
          roles: selected,
        });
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
      <Field label={t("users.username")} hint={existing ? undefined : t("users.usernameHint")}>
        <input
          required
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          disabled={!!existing}
          maxLength={100}
          pattern="\S+"
        />
      </Field>
      <Field label={t("users.displayName")}>
        <input value={displayName} onChange={(e) => setDisplayName(e.target.value)} />
      </Field>
      <Field label={t("users.email")}>
        <input type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
      </Field>
      <Field
        label={existing ? t("users.newPassword") : t("users.password")}
        hint={existing ? t("users.keepPassword") : t("users.passwordHint", { n: MIN_PASSWORD })}
      >
        <input
          type="password"
          autoComplete="new-password"
          required={!existing}
          minLength={MIN_PASSWORD}
          value={password}
          onChange={(e) => setPassword(e.target.value)}
        />
      </Field>
      <fieldset>
        <legend>{t("users.roles")}</legend>
        {roles.map((r) => (
          <label key={r.id} className="check">
            <input type="checkbox" checked={selected.includes(r.name)} onChange={() => toggle(r.name)} />{" "}
            <strong>{r.name}</strong> <span className="muted small">{r.description}</span>
          </label>
        ))}
      </fieldset>
      {existing && (
        <label className="check">
          <input type="checkbox" checked={active} onChange={(e) => setActive(e.target.checked)} disabled={isSelf} /> {t("users.active")}
          {isSelf && <span className="muted small"> {t("users.cantDeactivateSelf")}</span>}
        </label>
      )}
      <div className="form-actions">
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
