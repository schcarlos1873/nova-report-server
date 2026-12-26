// Formatação e utilidades de navegador.
import { getLocale, t, type Locale } from "../i18n";

/** Um formatador por idioma (criar `Intl.DateTimeFormat` a cada chamada é caro em tabelas grandes). */
const dtfCache = new Map<Locale, Intl.DateTimeFormat>();

function dateTimeFormat(): Intl.DateTimeFormat {
  const locale = getLocale();
  let f = dtfCache.get(locale);
  if (!f) {
    f = new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "short" });
    dtfCache.set(locale, f);
  }
  return f;
}

export function fmtDate(iso: string | null | undefined): string {
  if (!iso) return "—";
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : dateTimeFormat().format(d);
}

export function fmtBytes(n: number | null | undefined): string {
  if (n === null || n === undefined) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KiB`;
  return `${(n / 1024 / 1024).toFixed(1)} MiB`;
}

export function fmtDuration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return "—";
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(1)} s`;
}

/** `/Vendas/Mensal` → ["Vendas", "Mensal"]. */
export function folderParts(folder: string): string[] {
  return folder.split("/").filter(Boolean);
}

/** Junta segmentos em caminho de pasta normalizado (`/` para raiz). */
export function joinFolder(parts: string[]): string {
  return "/" + parts.filter(Boolean).join("/");
}

/** Nome curto de uma subpasta (`/Vendas/Mensal` → `Mensal`). */
export function folderName(folder: string): string {
  const p = folderParts(folder);
  return p.length ? p[p.length - 1] : "/";
}

/** Rota da UI para uma pasta do catálogo (segmentos codificados). */
export function catalogPath(folder: string): string {
  const parts = folderParts(folder).map(encodeURIComponent);
  return parts.length ? "/catalog/" + parts.join("/") : "/catalog";
}

export function saveBlob(blob: Blob, fileName: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = fileName;
  a.rel = "noopener";
  document.body.appendChild(a);
  a.click();
  a.remove();
  // Dá tempo ao navegador de iniciar o download antes de liberar.
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export function readFileText(file: File, maxBytes: number): Promise<string> {
  if (file.size > maxBytes) {
    return Promise.reject(new Error(t("fmt.fileTooLarge", { size: fmtBytes(file.size), max: fmtBytes(maxBytes) })));
  }
  return file.text();
}
