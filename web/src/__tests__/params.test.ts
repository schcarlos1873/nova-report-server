import { beforeAll, describe, expect, it } from "vitest";
import { setLocale } from "../i18n";
import type { ParameterDef } from "../api/types";
import { buildParameters, describeDefault, formFromValues } from "../lib/params";

// As mensagens verificadas abaixo são as do pt-BR; o node pode reportar outro idioma em navigator.languages.
beforeAll(() => setLocale("pt-BR"));

const p = (x: Partial<ParameterDef> & { name: string }): ParameterDef => ({ type: "string", label: "", required: false, ...x });

describe("buildParameters", () => {
  it("omite vazios para o servidor aplicar o padrão", () => {
    const r = buildParameters([p({ name: "a" }), p({ name: "b", required: true, defaultValue: "today", type: "date" })], { a: " ", b: "" });
    expect(r.values).toEqual({});
    expect(r.errors).toEqual({});
  });
  it("exige obrigatório sem padrão", () => {
    expect(buildParameters([p({ name: "a", required: true })], {}).errors).toEqual({ a: "obrigatório" });
  });
  it("valida tipos escalares", () => {
    const defs = [p({ name: "i", type: "int" }), p({ name: "f", type: "float" }), p({ name: "d", type: "date" })];
    const ok = buildParameters(defs, { i: "-3", f: "1,5", d: "2026-01-31" });
    expect(ok.errors).toEqual({});
    expect(ok.values).toEqual({ i: "-3", f: "1,5", d: "2026-01-31" });
    const bad = buildParameters(defs, { i: "1.2", f: "x", d: "31/01" });
    expect(Object.keys(bad.errors).sort()).toEqual(["d", "f", "i"]);
  });
  it("multiValue vira array", () => {
    const r = buildParameters([p({ name: "m", type: "int", multiValue: true })], { m: "1, 2;3\n" });
    expect(r.values).toEqual({ m: ["1", "2", "3"] });
    expect(buildParameters([p({ name: "m", type: "int", multiValue: true })], { m: "1,x" }).errors.m).toBeTruthy();
  });
});

describe("formFromValues / describeDefault", () => {
  it("restaura valores salvos", () => {
    const defs = [p({ name: "a" }), p({ name: "m", multiValue: true }), p({ name: "z" })];
    expect(formFromValues(defs, { a: 1, m: ["x", "y"] })).toEqual({ a: "1", m: "x, y", z: "" });
  });
  it("traduz padrões dinâmicos", () => {
    expect(describeDefault(p({ name: "d", defaultValue: "firstDayOfMonth" }))).toBe("1º dia do mês");
  });
});
