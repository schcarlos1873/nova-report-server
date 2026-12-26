import { beforeAll, describe, expect, it } from "vitest";
import { setLocale } from "../i18n";
import { buildUrl, parseContentDisposition, toApiError } from "../api/client";
import { catalogPath, joinFolder } from "../lib/format";

// As mensagens verificadas abaixo são as do pt-BR; o node pode reportar outro idioma em navigator.languages.
beforeAll(() => setLocale("pt-BR"));

describe("client", () => {
  it("monta URL omitindo vazios", () => {
    expect(buildUrl("/reports", { q: "a b", folder: undefined, limit: 10, x: "" })).toBe("/api/v1/reports?q=a+b&limit=10");
  });
  it("lê filename* UTF-8 e remove separadores", () => {
    expect(parseContentDisposition(`attachment; filename="Vendas_.pdf"; filename*=UTF-8''Vendas%C3%A7.pdf`)).toBe("Vendasç.pdf");
    expect(parseContentDisposition(`attachment; filename="../x.pdf"`)).toBe(".._x.pdf");
    expect(parseContentDisposition(null)).toBeNull();
  });
  it("converte envelope de erro e respostas fora do envelope", async () => {
    const e1 = await toApiError(new Response(JSON.stringify({ error: "invalid_report", message: "m", issues: [{ severity: "error", path: "p", message: "x" }] }), { status: 422 }));
    expect([e1.code, e1.message, e1.issues.length]).toEqual(["invalid_report", "m", 1]);
    const e2 = await toApiError(new Response("Failed to parse", { status: 400 }));
    expect(e2.code).toBe("http_400");
    expect(e2.message).toContain("Failed to parse");
  });
});

describe("pastas", () => {
  it("normaliza e codifica", () => {
    expect(joinFolder(["", "Vendas", "Mês"])).toBe("/Vendas/Mês");
    expect(catalogPath("/")).toBe("/catalog");
    expect(catalogPath("/Vendas/Mês 1")).toBe("/catalog/Vendas/M%C3%AAs%201");
  });
});
