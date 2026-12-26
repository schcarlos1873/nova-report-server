import { describe, expect, it } from "vitest";
import type { ParameterDef } from "../api/types";
import { dependentsOf, keepValid, topoOrder } from "../features/viewer/cascade";
import { canAutoRun, isFilled, requestParams } from "../features/viewer/ReportViewer";

const p = (name: string, extra: Partial<ParameterDef> = {}): ParameterDef => ({
  name,
  type: "string",
  label: name,
  required: false,
  ...extra,
});

describe("cascata", () => {
  const fabrica = p("fabrica", { multiValue: true, availableValues: { query: "q1", valueField: "id" } });
  const tipo = p("tipo", { dependsOn: ["fabrica"], availableValues: { query: "q2", valueField: "id" } });
  const maquina = p("maquina", { dependsOn: ["tipo"], availableValues: { query: "q3", valueField: "id" } });

  it("ordena pais antes dos filhos e propaga dependentes indiretos", () => {
    expect(topoOrder([maquina, tipo, fabrica]).map((x) => x.name)).toEqual(["fabrica", "tipo", "maquina"]);
    expect(dependentsOf([maquina, tipo, fabrica], "fabrica").map((x) => x.name)).toEqual(["tipo", "maquina"]);
  });
  it("descarta valores que saíram da lista", () => {
    expect(keepValid(fabrica, ["A", "B"], ["B", "C"])).toEqual(["B"]);
    expect(keepValid(tipo, "X", ["Y"])).toBeNull();
  });
});

describe("visualizador", () => {
  it("só renderiza sozinho quando nenhum obrigatório está vazio sem padrão", () => {
    const req = p("ini", { type: "date", required: true });
    expect(canAutoRun([req], {})).toBe(false);
    expect(canAutoRun([req], { ini: "2026-10-01" })).toBe(true);
    expect(canAutoRun([{ ...req, defaultValue: "today" }], {})).toBe(true);
    expect(canAutoRun([{ ...req, multiValue: true }], { ini: [] })).toBe(false);
  });
  it("omite parâmetros não informados e mantém escolhas explícitas", () => {
    expect(requestParams({ a: undefined, b: null, c: [] })).toEqual({ b: null, c: [] });
    expect(isFilled("")).toBe(false);
    expect(isFilled(0)).toBe(true);
  });
});

describe("impressão", () => {
  it("pede o tamanho real da página do relatório, sem margem", async () => {
    const { printStyle } = await import("../lib/print");
    expect(printStyle(210, 297)).toBe("@page { size: 210mm 297mm; margin: 0; }");
    expect(printStyle(279.4, 215.9)).toBe("@page { size: 279.4mm 215.9mm; margin: 0; }");
    expect(printStyle(100.123456, 50)).toBe("@page { size: 100.12mm 50mm; margin: 0; }");
  });
});
