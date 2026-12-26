// Sessão no navegador.
//
// Decisão (TASK-002): o JWT fica em memória e é espelhado em `sessionStorage` só para sobreviver a um F5
// na mesma aba. Não usa `localStorage` (persistiria entre abas e reinícios) nem cookie (a API só aceita Bearer).
// Risco residual: um XSS na origem consegue ler o token enquanto a aba está aberta. A mitigação é a CSP do
// servidor (`script-src 'self'`) e o React não usar `dangerouslySetInnerHTML` em nenhum ponto da UI.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { configureClient } from "../api/client";
import { api } from "../api/endpoints";
import type { Me, Permission } from "../api/types";

const STORAGE_KEY = "nova.session";

interface StoredSession {
  token: string;
  /** epoch ms */
  expiresAt: number;
}

function readStored(): StoredSession | null {
  try {
    const raw = sessionStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const s = JSON.parse(raw) as StoredSession;
    if (typeof s.token !== "string" || typeof s.expiresAt !== "number" || s.expiresAt <= Date.now()) {
      sessionStorage.removeItem(STORAGE_KEY);
      return null;
    }
    return s;
  } catch {
    return null;
  }
}

interface SessionValue {
  /** `undefined` = carregando; `null` = sem sessão. */
  me: Me | null | undefined;
  expiredNotice: boolean;
  login: (username: string, password: string) => Promise<void>;
  logout: (expired?: boolean) => void;
  refreshMe: () => Promise<void>;
  can: (p: Permission) => boolean;
}

const SessionContext = createContext<SessionValue | null>(null);

export function SessionProvider({ children }: { children: ReactNode }) {
  const sessionRef = useRef<StoredSession | null>(readStored());
  const [me, setMe] = useState<Me | null | undefined>(sessionRef.current ? undefined : null);
  const [expiredNotice, setExpiredNotice] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  const logout = useCallback((expired = false) => {
    sessionRef.current = null;
    sessionStorage.removeItem(STORAGE_KEY);
    window.clearTimeout(timer.current);
    setExpiredNotice(expired);
    setMe(null);
  }, []);

  const schedule = useCallback(
    (s: StoredSession) => {
      window.clearTimeout(timer.current);
      // setTimeout aceita no máximo ~24,8 dias; TTL do servidor é em minutos.
      const ms = Math.min(s.expiresAt - Date.now(), 2_000_000_000);
      timer.current = window.setTimeout(() => logout(true), Math.max(ms, 0));
    },
    [logout],
  );

  useEffect(() => {
    configureClient(
      () => sessionRef.current?.token ?? null,
      () => {
        if (sessionRef.current) logout(true);
      },
    );
  }, [logout]);

  const refreshMe = useCallback(async () => {
    setMe(await api.me());
  }, []);

  // Sessão restaurada do sessionStorage (F5): revalida no servidor.
  useEffect(() => {
    const s = sessionRef.current;
    if (!s) return;
    schedule(s);
    api.me().then(setMe, () => logout(false));
    return () => window.clearTimeout(timer.current);
  }, [schedule, logout]);

  const login = useCallback(
    async (username: string, password: string) => {
      const r = await api.login(username, password);
      // Margem de 15 s para não usar um token prestes a expirar.
      const s: StoredSession = { token: r.access_token, expiresAt: Date.now() + Math.max(r.expires_in - 15, 1) * 1000 };
      sessionRef.current = s;
      sessionStorage.setItem(STORAGE_KEY, JSON.stringify(s));
      schedule(s);
      setExpiredNotice(false);
      try {
        setMe(await api.me());
      } catch (e) {
        logout(false);
        throw e;
      }
    },
    [schedule, logout],
  );

  const value = useMemo<SessionValue>(
    () => ({
      me,
      expiredNotice,
      login,
      logout,
      refreshMe,
      can: (p) => !!me?.permissions.includes(p),
    }),
    [me, expiredNotice, login, logout, refreshMe],
  );

  return <SessionContext.Provider value={value}>{children}</SessionContext.Provider>;
}

export function useSession(): SessionValue {
  const v = useContext(SessionContext);
  if (!v) throw new Error("useSession fora de SessionProvider");
  return v;
}

/** Usuário autenticado (só usar dentro de rotas protegidas). */
export function useMe(): Me {
  const { me } = useSession();
  if (!me) throw new Error("useMe sem sessão");
  return me;
}
