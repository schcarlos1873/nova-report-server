import { useState, type FormEvent } from "react";
import { Navigate, useLocation } from "react-router";
import { useSession } from "../auth/session";
import { Prefs } from "../components/Prefs";
import { ErrorBox, Field, Notice } from "../components/ui";
import { useT } from "../i18n";

export function LoginPage() {
  const { me, login, expiredNotice } = useSession();
  const location = useLocation();
  const t = useT();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const from = (location.state as { from?: string } | null)?.from;
  // Só aceita destino interno (evita open redirect via state manipulado).
  const target = from && from.startsWith("/") && !from.startsWith("//") ? from : "/catalog";
  if (me) return <Navigate to={target} replace />;

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await login(username, password);
    } catch (err) {
      setError(err);
      setPassword("");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="login-wrap">
      <form className="login-card" onSubmit={submit}>
        <Prefs className="prefs-inline" />
        <div className="brand brand-lg">
          <span className="brand-mark">N</span>
          <span>NovaReport Server</span>
        </div>
        {expiredNotice && <Notice kind="warning">{t("login.expired")}</Notice>}
        <ErrorBox error={error} />
        <Field label={t("login.username")}>
          <input
            autoFocus
            autoComplete="username"
            required
            value={username}
            onChange={(e) => setUsername(e.target.value)}
          />
        </Field>
        <Field label={t("login.password")}>
          <input
            type="password"
            autoComplete="current-password"
            required
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
        </Field>
        <button type="submit" className="btn-primary" disabled={busy}>
          {busy ? t("login.submitting") : t("login.submit")}
        </button>
      </form>
    </div>
  );
}
