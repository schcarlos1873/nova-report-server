// Formulário de parâmetros → corpo `parameters` do render/assinatura.
//
// Regras do servidor (nova-application/src/params.rs):
// - parâmetro ausente/nulo/string vazia → usa `defaultValue` (inclusive "today", "firstDayOfMonth"...);
// - multiValue aceita array JSON; array vazio é escolha explícita de "nenhum";
// - números/booleanos/datas podem ir como string e são convertidos no servidor.
// Por isso a UI envia texto cru e omite campos vazios, sem duplicar a coerção aqui.
import type { ParameterDef } from "../api/types";
import { t, type MessageKey } from "../i18n";

export type ParamForm = Record<string, string>;

export function paramLabel(p: ParameterDef): string {
  return p.label?.trim() ? p.label : p.name;
}

export function hasDefault(p: ParameterDef): boolean {
  return p.defaultValue !== undefined && p.defaultValue !== null;
}

export function describeDefault(p: ParameterDef): string {
  const d = p.defaultValue;
  if (d === undefined || d === null) return "";
  const special: Record<string, MessageKey> = {
    today: "params.today",
    firstDayOfMonth: "params.firstDayOfMonth",
    firstDayOfYear: "params.firstDayOfYear",
  };
  // Traduzido a cada chamada (o idioma pode mudar em tempo de execução).
  const show = (x: unknown) => {
    const key = Object.hasOwn(special, String(x)) ? special[String(x)] : undefined;
    return key ? t(key) : String(x);
  };
  if (Array.isArray(d)) return d.map(show).join(", ");
  if (typeof d === "string") return show(d);
  return JSON.stringify(d);
}

/** Valores iniciais do formulário a partir de valores salvos (ex.: assinatura existente). */
export function formFromValues(defs: ParameterDef[], values: Record<string, unknown> | null | undefined): ParamForm {
  const form: ParamForm = {};
  for (const p of defs) {
    const v = values?.[p.name];
    if (v === undefined || v === null) form[p.name] = "";
    else if (Array.isArray(v)) form[p.name] = v.map(String).join(", ");
    else if (typeof v === "object") form[p.name] = JSON.stringify(v);
    else form[p.name] = String(v);
  }
  return form;
}

export interface BuildResult {
  values: Record<string, unknown>;
  /** Mensagens por nome de parâmetro. */
  errors: Record<string, string>;
}

const INT = /^[+-]?\d+$/;
const FLOAT = /^[+-]?(\d+([.,]\d*)?|[.,]\d+)([eE][+-]?\d+)?$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;
const DATETIME = /^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2})?$/;

function checkScalar(p: ParameterDef, s: string): string | null {
  switch (p.type) {
    case "int":
      return INT.test(s) ? null : t("params.expectedInt");
    case "float":
      return FLOAT.test(s) ? null : t("params.expectedNumber");
    case "date":
      return DATE.test(s) ? null : t("params.expectedDate");
    case "datetime":
      return DATETIME.test(s) ? null : t("params.expectedDatetime");
    case "bool":
      return s === "true" || s === "false" ? null : t("params.chooseYesNo");
    default:
      return null;
  }
}

/**
 * Monta o objeto `parameters`. Campos vazios são omitidos (o servidor aplica o padrão).
 * Valida só o necessário para dar retorno imediato; a validação de verdade é do servidor.
 */
export function buildParameters(defs: ParameterDef[], form: ParamForm): BuildResult {
  const values: Record<string, unknown> = {};
  const errors: Record<string, string> = {};
  for (const p of defs) {
    const raw = (form[p.name] ?? "").trim();
    if (!raw) {
      if (p.required && !hasDefault(p)) errors[p.name] = t("params.required");
      continue;
    }
    if (p.multiValue) {
      const items = raw
        .split(/[,\n;]/)
        .map((x) => x.trim())
        .filter(Boolean);
      const bad = items.map((x) => checkScalar(p, x)).find(Boolean);
      if (bad) errors[p.name] = bad;
      else values[p.name] = items;
      continue;
    }
    const bad = checkScalar(p, raw);
    if (bad) errors[p.name] = bad;
    else values[p.name] = raw;
  }
  return { values, errors };
}
