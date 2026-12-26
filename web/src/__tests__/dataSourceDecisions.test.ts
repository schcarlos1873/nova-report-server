import { describe, expect, it } from "vitest";
import { ApiError } from "../api/client";
import { fieldValue, isSourceConflict } from "../components/DataSourceDecisions";

describe("fieldValue", () => {
  const profile = { host: "srv", port: 1433, options: { timeout: "30" } };
  it("lê campos do perfil e de options", () => {
    expect(fieldValue(profile, "host")).toBe("srv");
    expect(fieldValue(profile, "port")).toBe(1433);
    expect(fieldValue(profile, "options.timeout")).toBe("30");
    expect(fieldValue(profile, "options.x")).toBeUndefined();
    expect(fieldValue(null, "host")).toBeUndefined();
  });
});

describe("isSourceConflict", () => {
  it("reconhece só o 409 de fontes", () => {
    expect(isSourceConflict(new ApiError(409, "data_source_conflict", "x"))).toBe(true);
    expect(isSourceConflict(new ApiError(409, "conflict", "x"))).toBe(false);
    expect(isSourceConflict(new Error("x"))).toBe(false);
  });
});

import { defaultPort, nextPortFor } from "../pages/DataSourcesPage";

describe("porta padrão do provider", () => {
  it("traz a porta padrão e respeita porta personalizada", () => {
    expect(defaultPort("mssql")).toBe("1433");
    expect(defaultPort("csv")).toBe("");
    expect(nextPortFor("", "postgres", "mssql")).toBe("1433");
    expect(nextPortFor("5432", "postgres", "mysql")).toBe("3306");
    expect(nextPortFor("15432", "postgres", "mysql")).toBe("15432");
    expect(nextPortFor("1433", "mssql", "csv")).toBe("");
  });
});
