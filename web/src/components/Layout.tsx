// Shell do portal: barra lateral neutra (tokens --sb-* em styles.css, claro/escuro) com navegação por
// ícone + rótulo, preferências de aparência e o cartão do usuário no rodapé.
import { useState } from "react";
import { NavLink, Outlet } from "react-router";
import { useSession } from "../auth/session";
import { useT } from "../i18n";
import { ActivityIcon, CalendarIcon, DatabaseIcon, FolderIcon, LogoutIcon, MenuIcon, UsersIcon } from "./Icons";
import { Prefs } from "./Prefs";

const COLLAPSED_KEY = "novareport.sidebar.collapsed";

function readCollapsed(): boolean {
  try {
    return localStorage.getItem(COLLAPSED_KEY) === "1";
  } catch {
    return false;
  }
}

export function Layout() {
  const { me, can, logout } = useSession();
  const t = useT();
  // menu lateral recolhível (trilho só com ícones), lembrado neste navegador
  const [collapsed, setCollapsedState] = useState(readCollapsed);
  const setCollapsed = (v: boolean) => {
    setCollapsedState(v);
    try {
      localStorage.setItem(COLLAPSED_KEY, v ? "1" : "0");
    } catch {
      /* preferência apenas local */
    }
  };
  if (!me) return null;
  const name = me.user.display_name || me.user.username;
  const admin = can("datasources.read") || can("users.admin");

  return (
    <div className={`shell${collapsed ? " sidebar-collapsed" : ""}`}>
      <aside className={`sidebar${collapsed ? " collapsed" : ""}`}>
        <div className="brand">
          <button
            type="button"
            className="icon-btn menu-toggle"
            onClick={() => setCollapsed(!collapsed)}
            title={collapsed ? t("nav.expand") : t("nav.collapse")}
            aria-label={collapsed ? t("nav.expand") : t("nav.collapse")}
            aria-expanded={!collapsed}
          >
            <MenuIcon />
          </button>
          <span className="brand-mark" aria-hidden="true">
            N
          </span>
          <span className="brand-name">NovaReport</span>
        </div>
        <nav aria-label="NovaReport">
          <NavLink to="/catalog" title={collapsed ? t("nav.catalog") : undefined}>
            <FolderIcon />
            <span className="nav-label">{t("nav.catalog")}</span>
          </NavLink>
          <NavLink to="/subscriptions" title={collapsed ? t("nav.subscriptions") : undefined}>
            <CalendarIcon />
            <span className="nav-label">{t("nav.subscriptions")}</span>
          </NavLink>
          <NavLink to="/executions" title={collapsed ? t("nav.executions") : undefined}>
            <ActivityIcon />
            <span className="nav-label">{t("nav.executions")}</span>
          </NavLink>
          {admin && <div className="nav-section">{t("nav.admin")}</div>}
          {can("datasources.read") && (
            <NavLink to="/admin/data-sources" title={collapsed ? t("nav.dataSources") : undefined}>
              <DatabaseIcon />
              <span className="nav-label">{t("nav.dataSources")}</span>
            </NavLink>
          )}
          {can("users.admin") && (
            <NavLink to="/admin/users" title={collapsed ? t("nav.users") : undefined}>
              <UsersIcon />
              <span className="nav-label">{t("nav.users")}</span>
            </NavLink>
          )}
        </nav>
        <div className="sidebar-foot">
          {!collapsed && <Prefs />}
          <div className="user-row">
            <NavLink to="/profile" className="user-chip" title={t("nav.profile")}>
              <span className="avatar" aria-hidden="true">
                {name.slice(0, 1).toUpperCase()}
              </span>
              <span className="user-text">
                <strong>{name}</strong>
                <small>{me.roles.join(", ") || t("nav.noRole")}</small>
              </span>
            </NavLink>
            <button
              type="button"
              className="icon-btn"
              onClick={() => logout(false)}
              title={t("nav.logout")}
              aria-label={t("nav.logout")}
            >
              <LogoutIcon />
            </button>
          </div>
        </div>
      </aside>
      <main className="content">
        <Outlet />
      </main>
    </div>
  );
}
