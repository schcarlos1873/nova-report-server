// Internacionalização da interface (pt-BR, en-US, es-ES), no mesmo modelo do designer
// (../nova-report/apps/desktop/src/i18n): dicionários tipados (en-US/es-ES precisam ter todas as chaves do
// pt-BR), `{param}` interpolado e idioma salvo em localStorage (`novareport.locale`, mesma chave do desktop).
// Sem dependência externa: o estado é um store mínimo lido com `useSyncExternalStore`.
// O idioma do *relatório* (números/datas no PDF) é definido no .nrep e não depende deste módulo.
import { useSyncExternalStore } from "react";
import { enUS } from "./en-US";
import { esES } from "./es-ES";
import { ptBR, type MessageKey, type Messages } from "./pt-BR";

export type Locale = "pt-BR" | "en-US" | "es-ES";
export type { MessageKey };
export type TParams = Record<string, string | number>;

export const LOCALES: { value: Locale; label: string }[] = [
  { value: "pt-BR", label: "Português (Brasil)" },
  { value: "en-US", label: "English (US)" },
  { value: "es-ES", label: "Español (España)" },
];

const DICTS: Record<Locale, Messages> = { "pt-BR": ptBR, "en-US": enUS, "es-ES": esES };
const KEY = "novareport.locale";

/** Idioma salvo ou, na primeira vez, o mais próximo dos idiomas do navegador (padrão pt-BR). */
export function detectLocale(stored?: string | null, languages: readonly string[] = navigator.languages ?? []): Locale {
  if (stored && stored in DICTS) return stored as Locale;
  for (const l of languages) {
    const lang = l.toLowerCase();
    if (lang.startsWith("pt")) return "pt-BR";
    if (lang.startsWith("en")) return "en-US";
    if (lang.startsWith("es")) return "es-ES";
  }
  return "pt-BR";
}

function stored(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

let current: Locale = detectLocale(stored());
const listeners = new Set<() => void>();

export function getLocale(): Locale {
  return current;
}

export function setLocale(locale: Locale) {
  try {
    localStorage.setItem(KEY, locale);
  } catch {
    /* preferência apenas local */
  }
  current = locale;
  if (typeof document !== "undefined") document.documentElement.lang = locale;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

/** Traduz uma chave no idioma dado, com `{param}` substituídos. */
export function translate(locale: Locale, key: MessageKey, params?: TParams): string {
  const text = DICTS[locale][key] ?? ptBR[key] ?? key;
  return params ? text.replace(/\{(\w+)\}/g, (m, p: string) => (p in params ? String(params[p]) : m)) : text;
}

/** Tradução fora de componentes (mensagens de erro, utilitários). */
export const t = (key: MessageKey, params?: TParams) => translate(current, key, params);

/** Idioma atual; re-renderiza o componente quando muda. */
export function useLocale(): Locale {
  return useSyncExternalStore(subscribe, getLocale, getLocale);
}

/** Hook: função de tradução que re-renderiza quando o idioma muda. */
export function useT() {
  const locale = useLocale();
  return (key: MessageKey, params?: TParams) => translate(locale, key, params);
}

/** Aplica o idioma inicial ao documento (atributo `lang`, usado por leitores de tela). */
export function applyInitialLocale() {
  document.documentElement.lang = current;
}
