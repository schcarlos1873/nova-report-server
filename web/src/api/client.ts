// Cliente HTTP da API REST v1. Mesma origem: sem CORS, sem URL base configurável.
import { t, type MessageKey } from "../i18n";
import type { Issue } from "./types";

const BASE = "/api/v1";

/** Erro da API no envelope `{ error, message, issues? }` (ou resposta fora do envelope). */
export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly issues: Issue[];

  constructor(status: number, code: string, message: string, issues: Issue[] = []) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.issues = issues;
  }
}

type TokenProvider = () => string | null;
type UnauthorizedHandler = () => void;

let tokenProvider: TokenProvider = () => null;
let onUnauthorized: UnauthorizedHandler = () => {};

/** Ligado pela camada de sessão (src/auth/session.tsx). */
export function configureClient(provider: TokenProvider, unauthorized: UnauthorizedHandler) {
  tokenProvider = provider;
  onUnauthorized = unauthorized;
}

/** Mensagens padrão para erros que chegam sem o envelope JSON (rejeições do axum, proxy).
 *  Resolvidas no momento do erro para respeitar o idioma atual. */
const FALLBACK: Record<number, MessageKey> = {
  400: "api.http400",
  401: "api.http401",
  403: "api.http403",
  404: "api.http404",
  409: "api.http409",
  413: "api.http413",
  415: "api.http415",
  422: "api.http422",
  500: "api.http500",
  502: "api.http502",
  503: "api.http503",
  504: "api.http504",
};

function fallbackMessage(status: number): string | undefined {
  const key = FALLBACK[status];
  return key ? t(key) : undefined;
}

export async function toApiError(res: Response): Promise<ApiError> {
  const text = await res.text().catch(() => "");
  try {
    const body = JSON.parse(text) as { error?: string; message?: string; issues?: Issue[] };
    if (body && typeof body.error === "string") {
      return new ApiError(res.status, body.error, body.message ?? fallbackMessage(res.status) ?? t("api.generic"), body.issues ?? []);
    }
  } catch {
    /* corpo não-JSON: rejeição do axum ou do proxy */
  }
  const msg = fallbackMessage(res.status) ?? t("api.httpStatus", { status: res.status });
  // Texto curto do axum ajuda a diagnosticar (ex.: "Failed to deserialize the JSON body").
  const detail = text && text.length < 300 && !text.trimStart().startsWith("<") ? ` (${text.trim()})` : "";
  return new ApiError(res.status, "http_" + res.status, msg + detail);
}

export interface RequestOptions {
  method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  body?: unknown;
  query?: Record<string, string | number | boolean | null | undefined>;
  signal?: AbortSignal;
  /** Login: não envia token nem dispara logout em 401. */
  anonymous?: boolean;
}

export function buildUrl(path: string, query?: RequestOptions["query"]): string {
  const params = new URLSearchParams();
  for (const [k, v] of Object.entries(query ?? {})) {
    if (v !== undefined && v !== null && v !== "") params.set(k, String(v));
  }
  const qs = params.toString();
  return BASE + path + (qs ? "?" + qs : "");
}

async function send(path: string, opts: RequestOptions): Promise<Response> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (opts.body !== undefined) headers["Content-Type"] = "application/json";
  const token = opts.anonymous ? null : tokenProvider();
  if (token) headers["Authorization"] = "Bearer " + token;

  let res: Response;
  try {
    res = await fetch(buildUrl(path, opts.query), {
      method: opts.method ?? "GET",
      headers,
      body: opts.body === undefined ? undefined : JSON.stringify(opts.body),
      signal: opts.signal,
      credentials: "omit",
      cache: "no-store",
    });
  } catch (e) {
    if ((e as Error).name === "AbortError") throw e;
    throw new ApiError(0, "network", t("api.network"));
  }
  if (!res.ok) {
    const err = await toApiError(res);
    if (res.status === 401 && !opts.anonymous) onUnauthorized();
    throw err;
  }
  return res;
}

export async function request<T>(path: string, opts: RequestOptions = {}): Promise<T> {
  const res = await send(path, opts);
  if (res.status === 204) return undefined as T;
  return (await res.json()) as T;
}

export interface BinaryResult {
  blob: Blob;
  fileName: string;
  executionId: string | null;
}

/** Respostas binárias (render, download de `.nrep`). */
export async function requestBinary(path: string, opts: RequestOptions = {}): Promise<BinaryResult> {
  const res = await send(path, opts);
  const blob = await res.blob();
  return {
    blob,
    fileName: parseContentDisposition(res.headers.get("Content-Disposition")) ?? "download",
    executionId: res.headers.get("X-Execution-Id"),
  };
}

/** Lê `filename*=UTF-8''...` (RFC 5987) com fallback para `filename="..."`. */
export function parseContentDisposition(header: string | null): string | null {
  if (!header) return null;
  const star = /filename\*\s*=\s*UTF-8''([^;]+)/i.exec(header);
  if (star) {
    try {
      return sanitizeFileName(decodeURIComponent(star[1].trim()));
    } catch {
      /* cai no fallback */
    }
  }
  const plain = /filename\s*=\s*"([^"]*)"/i.exec(header) ?? /filename\s*=\s*([^;]+)/i.exec(header);
  return plain ? sanitizeFileName(plain[1].trim()) : null;
}

function sanitizeFileName(name: string): string {
  // O navegador já sanitiza, mas evita separadores de caminho vindos do servidor.
  return name.replace(/[/\\]/g, "_");
}
