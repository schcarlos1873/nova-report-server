import { useState, type FormEvent } from "react";
import { api } from "../api/endpoints";
import { useMe, useSession } from "../auth/session";
import { Prefs } from "../components/Prefs";
import { ErrorBox, Field, Notice, PageHeader } from "../components/ui";
import { useT } from "../i18n";
import { MIN_PASSWORD } from "./UsersPage";

export function ProfilePage() {
  const me = useMe();
  const { refreshMe } = useSession();
  const t = useT();
  const [displayName, setDisplayName] = useState(me.user.display_name);
  const [email, setEmail] = useState(me.user.email ?? "");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [saved, setSaved] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setSaved(false);
    if (password && password.length < MIN_PASSWORD) {
      setError(new Error(t("profile.passwordMin", { n: MIN_PASSWORD })));
      return;
    }
    if (password !== confirm) {
      setError(new Error(t("profile.confirmMismatch")));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.updateUser(me.user.id, {
        display_name: displayName,
        email: email.trim() ? email.trim() : null,
        ...(password ? { password } : {}),
      });
      setPassword("");
      setConfirm("");
      setSaved(true);
      await refreshMe();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <PageHeader title={t("nav.profile")}>
        <p className="subtitle">
          <code>{me.user.username}</code> · {t("profile.roles", { roles: me.roles.join(", ") || t("profile.noRoles") })}
        </p>
      </PageHeader>
      <form className="card form-narrow" onSubmit={submit}>
        <ErrorBox error={error} />
        {saved && <Notice kind="success">{t("profile.updated")}</Notice>}
        <Field label={t("profile.displayName")}>
          <input value={displayName} onChange={(e) => setDisplayName(e.target.value)} />
        </Field>
        <Field label={t("profile.email")}>
          <input type="email" value={email} onChange={(e) => setEmail(e.target.value)} />
        </Field>
        <fieldset>
          <legend>{t("profile.changePassword")}</legend>
          <Field label={t("profile.newPassword")} hint={t("profile.newPasswordHint", { n: MIN_PASSWORD })}>
            <input type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} />
          </Field>
          <Field label={t("profile.confirmPassword")}>
            <input type="password" autoComplete="new-password" value={confirm} onChange={(e) => setConfirm(e.target.value)} />
          </Field>
          <p className="muted small">{t("profile.sessionsNote")}</p>
        </fieldset>
        <div className="form-actions">
          <button type="submit" className="btn-primary" disabled={busy}>
            {busy ? t("common.saving") : t("common.save")}
          </button>
        </div>
      </form>
      <section className="card form-narrow" style={{ marginTop: 16 }}>
        <h2 className="card-title">{t("profile.preferences")}</h2>
        <Prefs className="prefs-inline" />
        <p className="muted small">{t("profile.preferencesHint")}</p>
      </section>
    </>
  );
}
