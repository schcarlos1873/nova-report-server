// Uma função por rota de docs/API.md.
import { request, requestBinary } from "./client";
import type {
  AnalyzeResult,
  ApiToken,
  Catalog,
  ConnectionProfile,
  ConnectionTestResult,
  DataSource,
  DataSourceDecision,
  Execution,
  ExecutionStatus,
  ExportFormat,
  LoginResponse,
  Me,
  ParameterDef,
  ParameterValues,
  PreviewResult,
  PublishResult,
  Report,
  ReportDataSources,
  ReportSummary,
  ReportVersion,
  Role,
  Subscription,
  SubscriptionBody,
  UserWithRoles,
} from "./types";

const enc = encodeURIComponent;

export const api = {
  // Autenticação
  login: (username: string, password: string) =>
    request<LoginResponse>("/auth/login", { method: "POST", body: { username, password }, anonymous: true }),
  me: () => request<Me>("/auth/me"),

  // Catálogo e relatórios
  catalog: (folder: string) => request<Catalog>("/catalog", { query: { folder } }),
  folders: () => request<string[]>("/folders"),
  createFolder: (path: string) => request<{ path: string }>("/folders", { method: "POST", body: { path } }),
  deleteFolder: (path: string) => request<void>("/folders", { method: "DELETE", query: { path } }),
  moveReports: (ids: string[], folder: string) =>
    request<{ folder: string; moved: number }>("/reports/move", { method: "POST", body: { ids, folder } }),
  searchReports: (q: string, folder: string | undefined, limit = 100, offset = 0) =>
    request<ReportSummary[]>("/reports", { query: { q, folder, recursive: true, limit, offset } }),
  report: (id: string) => request<Report>(`/reports/${enc(id)}`),
  parameters: (id: string) => request<ParameterDef[]>(`/reports/${enc(id)}/parameters`),
  versions: (id: string) => request<ReportVersion[]>(`/reports/${enc(id)}/versions`),
  analyzeReport: (content: string) => request<AnalyzeResult>("/reports/analyze", { method: "POST", body: { content } }),
  publish: (body: {
    name: string;
    folder: string;
    description: string;
    content: string;
    data_sources?: Record<string, DataSourceDecision>;
  }) => request<PublishResult>("/reports", { method: "POST", body }),
  updateReport: (
    id: string,
    body: {
      name?: string;
      folder?: string;
      description?: string;
      content?: string;
      expected_version?: number;
      data_sources?: Record<string, DataSourceDecision>;
    },
  ) => request<PublishResult>(`/reports/${enc(id)}`, { method: "PATCH", body }),
  deleteReport: (id: string) => request<void>(`/reports/${enc(id)}`, { method: "DELETE" }),
  downloadContent: (id: string) => requestBinary(`/reports/${enc(id)}/content`),
  downloadVersion: (id: string, v: number) => requestBinary(`/reports/${enc(id)}/versions/${v}/content`),
  preview: (id: string, parameters: Record<string, unknown>, signal?: AbortSignal) =>
    request<PreviewResult>(`/reports/${enc(id)}/preview`, { method: "POST", body: { parameters }, signal }),
  parameterValues: (id: string, name: string, parameters: Record<string, unknown>, signal?: AbortSignal) =>
    request<ParameterValues>(`/reports/${enc(id)}/parameters/${enc(name)}/values`, {
      method: "POST",
      body: { parameters },
      signal,
    }),
  reportDataSources: (id: string) => request<ReportDataSources>(`/reports/${enc(id)}/data-sources`),
  setReportDataSources: (id: string, bindings: Record<string, string | null>) =>
    request<ReportDataSources>(`/reports/${enc(id)}/data-sources`, { method: "PUT", body: { bindings } }),
  testReportDataSource: (id: string, alias: string) =>
    request<ConnectionTestResult>(`/reports/${enc(id)}/data-sources/${enc(alias)}/test`, { method: "POST" }),
  render: (id: string, format: ExportFormat, parameters: Record<string, unknown>, signal?: AbortSignal) =>
    requestBinary(`/reports/${enc(id)}/render`, { method: "POST", body: { format, parameters }, signal }),

  // Fontes de dados
  dataSources: () => request<DataSource[]>("/data-sources"),
  createDataSource: (body: { name: string; description: string; profile: ConnectionProfile; secret?: string }) =>
    request<DataSource>("/data-sources", { method: "POST", body }),
  updateDataSource: (
    id: string,
    body: { description?: string; profile?: ConnectionProfile; secret?: string; clear_secret?: boolean },
  ) => request<DataSource>(`/data-sources/${enc(id)}`, { method: "PATCH", body }),
  deleteDataSource: (id: string) => request<void>(`/data-sources/${enc(id)}`, { method: "DELETE" }),
  testDataSource: (id: string) => request<ConnectionTestResult>(`/data-sources/${enc(id)}/test`, { method: "POST" }),
  /** Testa os valores do formulário antes de salvar. Sem `secret`, a senha salva só é usada se o destino não mudou. */
  testDataSourceDraft: (body: { id?: string; name?: string; profile: ConnectionProfile; secret?: string }) =>
    request<ConnectionTestResult>("/data-sources/test", { method: "POST", body }),

  // Assinaturas
  subscriptions: (limit = 200, offset = 0) => request<Subscription[]>("/subscriptions", { query: { limit, offset } }),
  subscription: (id: string) => request<Subscription>(`/subscriptions/${enc(id)}`),
  createSubscription: (body: SubscriptionBody) => request<Subscription>("/subscriptions", { method: "POST", body }),
  replaceSubscription: (id: string, body: SubscriptionBody) =>
    request<Subscription>(`/subscriptions/${enc(id)}`, { method: "PUT", body }),
  deleteSubscription: (id: string) => request<void>(`/subscriptions/${enc(id)}`, { method: "DELETE" }),

  // Execuções
  executions: (q: { report_id?: string; user_id?: string; status?: ExecutionStatus | ""; limit?: number; offset?: number }) =>
    request<Execution[]>("/executions", { query: q }),

  // Usuários
  users: (limit = 500, offset = 0) => request<UserWithRoles[]>("/users", { query: { limit, offset } }),
  user: (id: string) => request<UserWithRoles>(`/users/${enc(id)}`),
  createUser: (body: { username: string; password: string; display_name?: string; email?: string; roles: string[] }) =>
    request<UserWithRoles>("/users", { method: "POST", body }),
  updateUser: (
    id: string,
    body: { display_name?: string; email?: string | null; is_active?: boolean; password?: string; roles?: string[] },
  ) => request<UserWithRoles>(`/users/${enc(id)}`, { method: "PATCH", body }),
  deleteUser: (id: string) => request<void>(`/users/${enc(id)}`, { method: "DELETE" }),
  roles: () => request<Role[]>("/roles"),
  apiTokens: () => request<ApiToken[]>("/api-tokens"),
  createApiToken: (body: { name: string; user_id: string; expires_in_days?: number }) =>
    request<ApiToken & { token: string }>("/api-tokens", { method: "POST", body }),
  revokeApiToken: (id: string) => request<void>(`/api-tokens/${enc(id)}`, { method: "DELETE" }),
};
