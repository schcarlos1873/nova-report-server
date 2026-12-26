import type { ReactNode } from "react";
import { Navigate, Route, Routes, useLocation } from "react-router";
import type { Permission } from "./api/types";
import { useSession } from "./auth/session";
import { Layout } from "./components/Layout";
import { useT } from "./i18n";
import { Loading, Notice, PageHeader } from "./components/ui";
import { CatalogPage } from "./pages/CatalogPage";
import { DataSourcesPage } from "./pages/DataSourcesPage";
import { ExecutionsPage } from "./pages/ExecutionsPage";
import { LoginPage } from "./pages/LoginPage";
import { ProfilePage } from "./pages/ProfilePage";
import { ReportPage } from "./pages/ReportPage";
import { SubscriptionEditPage, SubscriptionsPage } from "./pages/SubscriptionsPage";
import { UsersPage } from "./pages/UsersPage";

function RequireAuth({ children }: { children: ReactNode }) {
  const { me } = useSession();
  const location = useLocation();
  const t = useT();
  if (me === undefined) return <Loading label={t("nav.checkingSession")} />;
  if (me === null) return <Navigate to="/login" replace state={{ from: location.pathname + location.search }} />;
  return <>{children}</>;
}

/** Só esconde a tela; quem decide é o servidor (RBAC por requisição). */
function RequirePerm({ perm, children }: { perm: Permission; children: ReactNode }) {
  const { can } = useSession();
  const t = useT();
  if (!can(perm)) {
    return (
      <>
        <PageHeader title={t("nav.accessDenied")} />
        <Notice kind="warning">{t("nav.accessDeniedText")}</Notice>
      </>
    );
  }
  return <>{children}</>;
}

export function App() {
  return (
    <Routes>
      <Route path="/login" element={<LoginPage />} />
      <Route
        element={
          <RequireAuth>
            <Layout />
          </RequireAuth>
        }
      >
        <Route index element={<Navigate to="/catalog" replace />} />
        <Route path="catalog/*" element={<CatalogPage />} />
        <Route path="reports/:id" element={<ReportPage />} />
        <Route path="subscriptions" element={<SubscriptionsPage />} />
        <Route path="subscriptions/new" element={<SubscriptionEditPage />} />
        <Route path="subscriptions/:id" element={<SubscriptionEditPage />} />
        <Route path="executions" element={<ExecutionsPage />} />
        <Route path="profile" element={<ProfilePage />} />
        <Route
          path="admin/data-sources"
          element={
            <RequirePerm perm="datasources.read">
              <DataSourcesPage />
            </RequirePerm>
          }
        />
        <Route
          path="admin/users"
          element={
            <RequirePerm perm="users.admin">
              <UsersPage />
            </RequirePerm>
          }
        />
        <Route path="*" element={<NotFound />} />
      </Route>
    </Routes>
  );
}

function NotFound() {
  const t = useT();
  return (
    <>
      <PageHeader title={t("nav.notFound")} />
      <Notice>{t("nav.notFoundText")}</Notice>
    </>
  );
}
