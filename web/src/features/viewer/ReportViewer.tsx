// Visualizador de relatório do portal: porte do PreviewPane do designer
// (../nova-report/apps/desktop/src/features/preview/PreviewPane.tsx) sobre a API do servidor.
//
// Diferenças deliberadas em relação ao desktop:
// - Páginas SVG exibidas com <img src="blob:..."> em vez de innerHTML: o portal é multiusuário e guarda o
//   token na aba (ver auth/session.tsx); <img> não executa script nem segue links contidos no SVG.
// - Sem "Ao vivo": no desktop ele re-renderiza a cada edição de layout; aqui o layout é o publicado.
// - Exportação baixa o arquivo pelo navegador (POST /render), em vez do diálogo "Salvar como".
// - Imprimir usa `window.print()` do navegador (no desktop, o comando nativo do webview); ver lib/print.ts.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ApiError } from "../../api/client";
import { api } from "../../api/endpoints";
import type { ExportFormat, ParameterDef, PreviewResult } from "../../api/types";
import { useT, type MessageKey } from "../../i18n";
import { saveBlob } from "../../lib/format";
import { hasDefault } from "../../lib/params";
import { defaultCandidates, dependentsOf, emptyValue, keepValid, topoOrder } from "./cascade";
import { ParamPicker, type ListState } from "./ParamPicker";
import { ChevronDownIcon, ChevronUpIcon } from "../../components/Icons";
import { printPages } from "../../lib/print";
import { ExportIcon, PrintIcon } from "./ExportIcons";

export const EXPORTS: { format: ExportFormat; label: string }[] = [
  { format: "pdf", label: "PDF" },
  { format: "xlsx", label: "Excel" },
  { format: "csv", label: "CSV" },
  { format: "typst", label: "Typst" },
];

type Values = Record<string, unknown>;

const PARAMS_KEY = "novareport.viewer.paramsOpen";
function readParamsOpen(): boolean {
  try {
    return localStorage.getItem(PARAMS_KEY) !== "0";
  } catch {
    return true;
  }
}

/** Valor preenchido? (lista vazia/nulo/texto vazio = não). */
export function isFilled(v: unknown): boolean {
  if (v === undefined || v === null || v === "") return false;
  return !Array.isArray(v) || v.length > 0;
}

/** Pode renderizar sem o usuário clicar em Aplicar (regra do Web Portal do SSRS): todo obrigatório tem valor ou padrão. */
export function canAutoRun(defs: ParameterDef[], values: Values): boolean {
  return defs.every((p) => !p.required || isFilled(values[p.name]) || hasDefault(p));
}

/** Corpo `parameters`: omite os não informados (o servidor aplica o `defaultValue` do .nrep). */
export function requestParams(values: Values): Values {
  return Object.fromEntries(Object.entries(values).filter(([, v]) => v !== undefined));
}

function errorMessage(e: unknown, t: (k: MessageKey) => string): string {
  if (e instanceof ApiError && e.code === "busy") return t("pv.busyServer");
  const base = e instanceof Error ? e.message : String(e);
  const issues = e instanceof ApiError ? e.issues.map((i) => `• ${i.path ? i.path + ": " : ""}${i.message}`) : [];
  return [base, ...issues].join("\n");
}

const isAbort = (e: unknown) => (e as Error)?.name === "AbortError";

export function ReportViewer({ reportId, defs }: { reportId: string; defs: ParameterDef[] }) {
  const t = useT();
  const [values, setValues] = useState<Values>({});
  const valuesRef = useRef<Values>({});
  const [result, setResult] = useState<PreviewResult>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [exporting, setExporting] = useState<ExportFormat | null>(null);
  const [flash, setFlash] = useState<string>();
  const [page, setPage] = useState(1);
  const [zoom, setZoom] = useState(1);
  // barra de parâmetros recolhível (mais área para o relatório); lembrada neste navegador
  const [paramsOpen, setParamsOpenState] = useState(() => readParamsOpen());
  const setParamsOpen = (open: boolean) => {
    setParamsOpenState(open);
    try {
      localStorage.setItem(PARAMS_KEY, open ? "1" : "0");
    } catch {
      /* preferência apenas local */
    }
  };
  const scrollRef = useRef<HTMLDivElement>(null);
  const seq = useRef(0);
  const runAbort = useRef<AbortController | null>(null);

  const update = useCallback((next: Values) => {
    valuesRef.current = next;
    setValues(next);
  }, []);

  // cancela requisições pendentes ao sair da página
  useEffect(() => () => runAbort.current?.abort(), []);

  const run = useCallback(async () => {
    const id = ++seq.current;
    runAbort.current?.abort();
    const ctrl = (runAbort.current = new AbortController());
    setBusy(true);
    try {
      const r = await api.preview(reportId, requestParams(valuesRef.current), ctrl.signal);
      if (id !== seq.current) return; // resposta obsoleta
      setResult(r);
      setError(undefined);
      setPage((p) => Math.min(Math.max(1, p), Math.max(1, r.pageCount)));
    } catch (e) {
      if (id === seq.current && !isAbort(e)) setError(errorMessage(e, t));
    } finally {
      if (id === seq.current) setBusy(false);
    }
    // `t` muda com o idioma; a mensagem de erro já exibida não precisa ser retraduzida
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reportId]);

  // ---- listas de valores e filtros em cascata
  const [lists, setLists] = useState<Record<string, ListState>>({});
  const listSeq = useRef<Record<string, number>>({});
  const parentTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [initialDone, setInitialDone] = useState(false);

  /** Carrega as listas de `targets` em ordem; cada filho vê os valores já ajustados dos pais. */
  const loadLists = useCallback(
    async (targets: ParameterDef[], initial: boolean) => {
      for (const p of targets) {
        if (!p.availableValues) continue;
        const my = (listSeq.current[p.name] = (listSeq.current[p.name] ?? 0) + 1);
        setLists((l) => ({ ...l, [p.name]: { status: "loading", options: l[p.name]?.options ?? [] } }));
        try {
          const res = await api.parameterValues(reportId, p.name, requestParams(valuesRef.current));
          if (my !== listSeq.current[p.name]) return; // outra mudança já disparou nova carga
          const options = res.values;
          const state: ListState = res.waitingFor.length
            ? { status: "waiting", options: [], waitingFor: res.waitingFor }
            : { status: "ready", options, truncated: res.truncated };
          setLists((l) => ({ ...l, [p.name]: state }));
          const cur = valuesRef.current[p.name];
          const allowed = options.map((o) => o.value);
          let next: unknown;
          if (cur === undefined && initial) {
            // primeira carga: aplica o padrão do .nrep se ele existir na lista
            const wanted = defaultCandidates(p).map(String);
            const picked = allowed.filter((v) => wanted.includes(String(v)));
            next = p.multiValue ? picked : (picked[0] ?? null);
          } else {
            next = keepValid(p, cur ?? emptyValue(p), allowed);
          }
          update({ ...valuesRef.current, [p.name]: next });
        } catch (e) {
          if (my === listSeq.current[p.name])
            setLists((l) => ({ ...l, [p.name]: { status: "error", options: [], error: errorMessage(e, t) } }));
        }
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [reportId, update],
  );

  // carga inicial das listas; depois, renderiza sozinho se nada obrigatório estiver faltando
  useEffect(() => {
    let alive = true;
    loadLists(topoOrder(defs), true).finally(() => alive && setInitialDone(true));
    return () => {
      alive = false;
    };
  }, [defs, loadLists]);

  const autoRan = useRef(false);
  useEffect(() => {
    if (!initialDone || autoRan.current) return;
    autoRan.current = true;
    if (canAutoRun(defs, valuesRef.current)) run();
  }, [initialDone, defs, run]);

  /** Mudança feita pelo usuário: limpa os dependentes e recarrega suas listas. */
  const changeParam = (p: ParameterDef, v: unknown) => {
    const deps = dependentsOf(defs, p.name);
    const next = { ...valuesRef.current, [p.name]: v };
    for (const d of deps) next[d.name] = emptyValue(d);
    update(next);
    if (!deps.length) return;
    clearTimeout(parentTimer.current);
    // campos digitados (texto, data, número) esperam a digitação parar
    parentTimer.current = setTimeout(() => loadLists(deps, false), p.availableValues ? 0 : 400);
  };
  useEffect(() => () => clearTimeout(parentTimer.current), []);

  // ---- páginas: SVG → blob URL (liberadas quando o resultado muda ou ao sair)
  const pageUrls = useMemo(
    () => result?.pagesSvg.map((svg) => URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }))) ?? [],
    [result],
  );
  useEffect(() => () => pageUrls.forEach((u) => URL.revokeObjectURL(u)), [pageUrls]);

  const pageCount = result?.pageCount ?? 0;
  const shown = pageUrls.length;

  const goTo = (n: number) => {
    const p = Math.min(Math.max(1, n || 1), Math.max(1, shown));
    setPage(p);
    scrollRef.current?.querySelector(`[data-page="${p}"]`)?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const pages = Array.from(el.querySelectorAll<HTMLElement>("[data-page]"));
    const mid = el.scrollTop + el.clientHeight / 3;
    const current = pages.find((p) => p.offsetTop + p.offsetHeight > mid);
    if (current) setPage(Number(current.dataset.page));
  };

  const doExport = async (format: ExportFormat, label: string) => {
    setExporting(format);
    setFlash(undefined);
    try {
      const out = await api.render(reportId, format, requestParams(valuesRef.current));
      saveBlob(out.blob, out.fileName);
      setFlash(t("pv.exported", { file: out.fileName, kb: (out.blob.size / 1024).toFixed(0) }));
      setError(undefined);
    } catch (e) {
      setError(`${t("pv.export", { format: label })}: ${errorMessage(e, t)}`);
    } finally {
      setExporting(null);
    }
  };

  const doPrint = async () => {
    if (!result) return;
    try {
      await printPages(result.pagesSvg, result.pageWidthMm, result.pageHeightMm);
    } catch (e) {
      setError(`${t("pv.print")}: ${errorMessage(e, t)}`);
    }
  };

  // largura da página em px CSS no zoom 100% (1 mm = 96/25.4 px)
  const pageWidthPx = ((result?.pageWidthMm ?? 210) * 96) / 25.4;
  const pageHeightPx = ((result?.pageHeightMm ?? 297) * 96) / 25.4;
  const anyBusy = busy || !!exporting;

  return (
    <div className="viewer">
      {defs.length > 0 && paramsOpen && (
        <form
          id="report-params"
          className="param-bar"
          onSubmit={(e) => {
            e.preventDefault();
            run();
          }}
        >
          {defs.map((p) =>
            p.availableValues ? (
              <div key={p.name} className="param" role="group" aria-label={p.label || p.name}>
                <span>
                  {p.label || p.name}
                  {p.required ? " *" : ""}
                  {p.multiValue ? t("pv.multi") : ""}
                </span>
                <ParamPicker p={p} value={values[p.name]} list={lists[p.name]} onChange={(v) => changeParam(p, v)} />
              </div>
            ) : (
              <ParamInput key={p.name} p={p} value={values[p.name]} onChange={(v) => changeParam(p, v)} />
            ),
          )}
          <button type="submit" className="primary" disabled={busy}>
            {t("pv.apply")}
          </button>
          <span className="spacer" />
          <button
            type="button"
            className="icon-btn param-toggle"
            onClick={() => setParamsOpen(false)}
            title={t("pv.hideParams")}
            aria-label={t("pv.hideParams")}
            aria-expanded={true}
            aria-controls="report-params"
          >
            <ChevronUpIcon />
          </button>
        </form>
      )}
      <div className="preview-toolbar" role="toolbar">
        <button type="button" onClick={() => goTo(1)} disabled={page <= 1} title={t("pv.firstPage")} aria-label={t("pv.firstPage")}>
          ⏮
        </button>
        <button type="button" onClick={() => goTo(page - 1)} disabled={page <= 1} title={t("pv.prevPage")} aria-label={t("pv.prevPage")}>
          ◀
        </button>
        <span className="page-indicator">
          {t("pv.page")}{" "}
          <input
            type="number"
            value={page}
            min={1}
            max={Math.max(1, shown)}
            aria-label={t("pv.page")}
            onChange={(e) => goTo(Number(e.target.value))}
          />{" "}
          {t("pv.of")} {result ? pageCount : "–"}
        </span>
        <button type="button" onClick={() => goTo(page + 1)} disabled={page >= shown} title={t("pv.nextPage")} aria-label={t("pv.nextPage")}>
          ▶
        </button>
        <button type="button" onClick={() => goTo(shown)} disabled={page >= shown} title={t("pv.lastPage")} aria-label={t("pv.lastPage")}>
          ⏭
        </button>
        <span className="sep" />
        <button type="button" onClick={() => setZoom((z) => Math.max(0.3, +(z - 0.1).toFixed(2)))} title={t("pv.zoomOut")} aria-label={t("pv.zoomOut")}>
          −
        </button>
        <span className="zoom-label">{Math.round(zoom * 100)}%</span>
        <button type="button" onClick={() => setZoom((z) => Math.min(3, +(z + 0.1).toFixed(2)))} title={t("pv.zoomIn")} aria-label={t("pv.zoomIn")}>
          +
        </button>
        <button
          type="button"
          onClick={() => setZoom(scrollRef.current ? (scrollRef.current.clientWidth - 64) / pageWidthPx : 1)}
        >
          {t("pv.fit")}
        </button>
        <span className="sep" />
        <button type="button" onClick={run} disabled={busy} title={t("pv.refreshTip")}>
          {t("pv.refresh")}
        </button>
        <span className="spacer" />
        {(result || busy) && (
          <span
            className="muted small"
            title={
              result
                ? t("pv.stats", { data: result.stats.dataMs, layout: result.stats.layoutMs, compile: result.stats.compileMs })
                : undefined
            }
          >
            {busy ? t("pv.rendering") : `${result?.renderTimeMs} ms`}
          </span>
        )}
        <button
          type="button"
          className="tool-icon"
          onClick={doPrint}
          disabled={!result || busy}
          title={t("pv.print")}
          aria-label={t("pv.print")}
        >
          <PrintIcon />
        </button>
        <span className="sep tight" />
        {EXPORTS.map((x) => {
          const label = exporting === x.format ? t("pv.exporting", { format: x.label }) : t("pv.export", { format: x.label });
          return (
            <button
              type="button"
              key={x.format}
              className={`tool-icon fmt-${x.format}${exporting === x.format ? " working" : ""}`}
              onClick={() => doExport(x.format, x.label)}
              disabled={anyBusy}
              title={label}
              aria-label={label}
              aria-busy={exporting === x.format}
            >
              <ExportIcon format={x.format} />
            </button>
          );
        })}
        {defs.length > 0 && !paramsOpen && (
          <button
            type="button"
            className="icon-btn param-toggle"
            onClick={() => setParamsOpen(true)}
            title={t("pv.showParams")}
            aria-label={t("pv.showParams")}
            aria-expanded={false}
          >
            <ChevronDownIcon />
          </button>
        )}
      </div>
      {error && (
        <pre className="preview-error" role="alert">
          {error}
        </pre>
      )}
      {flash && !error && (
        <div className="preview-flash" role="status">
          {flash}
          <button type="button" className="link" onClick={() => setFlash(undefined)} aria-label={t("common.close")}>
            ×
          </button>
        </div>
      )}
      {result && result.warnings.length > 0 && (
        <details className="preview-warnings">
          <summary>{t("pv.warnings", { n: result.warnings.length })}</summary>
          <ul>
            {result.warnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        </details>
      )}
      <div className={`preview-pages${busy ? " busy" : ""}`} ref={scrollRef} onScroll={onScroll} aria-busy={busy}>
        {pageUrls.map((url, i) => (
          <div
            key={url}
            data-page={i + 1}
            className={`page ${page === i + 1 ? "current" : ""}`}
            style={{ width: pageWidthPx * zoom, minHeight: pageHeightPx * zoom }}
          >
            <img src={url} alt={t("pv.pageAlt", { n: i + 1, total: pageCount })} draggable={false} />
          </div>
        ))}
        {!result && !error && (
          <p className="preview-hint">{busy || !initialDone ? t("pv.rendering") : t("pv.waitParams")}</p>
        )}
      </div>
    </div>
  );
}

function ParamInput({ p, value, onChange }: { p: ParameterDef; value: unknown; onChange: (v: unknown) => void }) {
  const label = p.label || p.name;
  // como no designer: mostra o padrão só quando é uma data literal (padrões como "today" o servidor resolve)
  const shown =
    value ?? (typeof p.defaultValue === "string" && /^\d{4}-\d{2}-\d{2}/.test(p.defaultValue) ? p.defaultValue : "");
  const common = { title: p.name, name: p.name };
  let input: React.ReactNode;
  switch (p.type) {
    case "bool":
      input = (
        <input {...common} type="checkbox" checked={value === true} onChange={(e) => onChange(e.target.checked)} />
      );
      break;
    case "date":
      input = (
        <input {...common} type="date" value={String(shown)} onChange={(e) => onChange(e.target.value || null)} />
      );
      break;
    case "datetime":
      input = (
        <input
          {...common}
          type="datetime-local"
          step={1}
          value={String(shown)}
          onChange={(e) => onChange(e.target.value || null)}
        />
      );
      break;
    case "int":
    case "float":
      input = (
        <input
          {...common}
          type="number"
          step={p.type === "int" ? 1 : 0.01}
          value={String(shown)}
          onChange={(e) => onChange(e.target.value === "" ? null : Number(e.target.value))}
        />
      );
      break;
    default:
      input = (
        <input
          {...common}
          value={Array.isArray(shown) ? shown.join(", ") : String(shown)}
          onChange={(e) =>
            onChange(
              p.multiValue
                ? e.target.value
                    .split(",")
                    .map((x) => x.trim())
                    .filter(Boolean)
                : e.target.value,
            )
          }
        />
      );
  }
  return (
    <label className="param">
      <span>
        {label}
        {p.required ? " *" : ""}
        {p.multiValue ? " (,)" : ""}
      </span>
      {input}
    </label>
  );
}
