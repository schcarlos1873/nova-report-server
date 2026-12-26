// Tema da interface: Sistema (segue o SO), Claro ou Escuro — mesmo modelo e mesma chave de armazenamento
// do designer (`novareport.theme`). O CSS usa `data-theme` em <html>: ausente = `prefers-color-scheme`;
// 'light'/'dark' = forçado. As páginas do relatório continuam brancas nos dois temas (papel).
import { useSyncExternalStore } from "react";

export type ThemePref = "system" | "light" | "dark";
const KEY = "novareport.theme";

function stored(): ThemePref {
  try {
    const v = localStorage.getItem(KEY);
    return v === "light" || v === "dark" ? v : "system";
  } catch {
    return "system";
  }
}

let current: ThemePref = stored();
const listeners = new Set<() => void>();

export function applyTheme(pref: ThemePref) {
  const root = document.documentElement;
  if (pref === "system") delete root.dataset.theme;
  else root.dataset.theme = pref;
}

export function setTheme(pref: ThemePref) {
  try {
    localStorage.setItem(KEY, pref);
  } catch {
    /* preferência apenas local */
  }
  current = pref;
  applyTheme(pref);
  listeners.forEach((l) => l());
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};
const get = () => current;

export function useTheme(): ThemePref {
  return useSyncExternalStore(subscribe, get, get);
}

/** Chamado antes do primeiro render, para não piscar no tema errado. */
export function applyInitialTheme() {
  applyTheme(current);
}
