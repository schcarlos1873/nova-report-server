// Tipos do contrato REST v1 (docs/API.md). Datas chegam como string ISO-8601 (UTC).

export type Permission =
  | "reports.read"
  | "reports.execute"
  | "reports.write"
  | "datasources.read"
  | "datasources.write"
  | "subscriptions.own"
  | "subscriptions.admin"
  | "executions.read_all"
  | "users.admin";

export interface LoginResponse {
  access_token: string;
  token_type: "Bearer";
  /** Segundos. */
  expires_in: number;
}

export interface User {
  id: string;
  username: string;
  display_name: string;
  email: string | null;
  is_active: boolean;
  created_at: string;
  updated_at: string;
  last_login_at: string | null;
}

export interface UserWithRoles extends User {
  roles: string[];
}

export interface Me {
  user: User;
  roles: string[];
  permissions: Permission[];
}

export interface Role {
  id: string;
  name: string;
  description: string;
  permissions: Permission[];
}

export interface ReportSummary {
  id: string;
  name: string;
  folder: string;
  description: string;
  version: number;
  created_at: string;
  updated_at: string;
}

export type Report = ReportSummary;

/** Token de API (o valor só vem em `created.token`, na criação). */
export interface ApiToken {
  id: string;
  name: string;
  user_id: string;
  username: string;
  prefix: string;
  created_by: string | null;
  created_at: string;
  expires_at: string | null;
  last_used_at: string | null;
  revoked_at: string | null;
}

export interface Catalog {
  folder: string;
  folders: string[];
  reports: ReportSummary[];
}

export interface Issue {
  severity: "error" | "warning";
  path: string;
  message: string;
  code?: string;
}

export interface PublishResult {
  id: string;
  name: string;
  folder: string;
  version: number;
  warnings: Issue[];
  data_sources?: { name: string; action: string; secret_cleared?: boolean; needs_configuration?: boolean }[];
}

export type DataSourceDecision = "overwrite" | "keep";

/** Comparação de uma fonte `connectionRef` do .nrep com o cadastro (`POST /reports/analyze`). */
export interface DataSourcePlan {
  name: string;
  provider: string;
  status: "missing" | "unchanged" | "conflict";
  changes: string[];
  clears_secret: boolean;
  has_secret: boolean;
  current: Record<string, unknown> | null;
  proposed: Record<string, unknown>;
}

export interface AnalyzeResult {
  warnings: Issue[];
  data_sources: DataSourcePlan[];
  can_manage_data_sources: boolean;
}

export interface ReportVersion {
  version: number;
  created_by: string | null;
  created_at: string;
}

export type ParamType = "string" | "int" | "float" | "bool" | "date" | "datetime";

/** `ParameterDef` do nova-domain (camelCase). */
export interface ParameterDef {
  name: string;
  type: ParamType;
  label: string;
  required: boolean;
  defaultValue?: unknown;
  multiValue?: boolean;
  dependsOn?: string[];
  availableValues?: { query: string; valueField: string; labelField?: string };
}

/** Formatos de assinatura (o banco só aceita estes). */
export type OutputFormat = "pdf" | "xlsx" | "csv";
/** Formatos de exportação sob demanda (como no designer): inclui o código Typst intermediário. */
export type ExportFormat = OutputFormat | "typst";

/** Opção de lista de um parâmetro com `availableValues` (`POST /reports/{id}/parameters/{name}/values`). */
export interface ParameterOption {
  value: unknown;
  label: string;
}

export interface ParameterValues {
  values: ParameterOption[];
  /** A query devolveu mais linhas que o limite. */
  truncated: boolean;
  /** Rótulos dos parâmetros de `dependsOn` ainda sem valor. */
  waitingFor: string[];
}

export interface RenderStats {
  dataMs: number;
  layoutMs: number;
  compileMs: number;
  totalMs: number;
  dataCached: boolean;
  rows: Record<string, number>;
}

/** `POST /reports/{id}/preview`: páginas em SVG (mesmo resultado do preview do designer). */
export interface PreviewResult {
  pageCount: number;
  pagesSvg: string[];
  pageWidthMm: number;
  pageHeightMm: number;
  renderTimeMs: number;
  stats: RenderStats;
  warnings: string[];
  executionId?: string | null;
}

export interface DataSource {
  id: string;
  name: string;
  provider: string;
  description: string;
  profile: ConnectionProfile;
  has_secret: boolean;
  /** Esboço sem host/caminho/connection string (p.ex. criado na publicação de um .nrep). */
  needs_configuration?: boolean;
  created_at: string;
  updated_at: string;
}

export interface ConnectionProfile {
  alias?: string;
  provider: string;
  host?: string | null;
  port?: number | null;
  database?: string | null;
  username?: string | null;
  path?: string | null;
  connectionString?: string | null;
  useTls?: boolean;
  options?: Record<string, unknown>;
}

export type DeliveryKind = "file" | "email";

export interface SubscriptionBody {
  report_id: string;
  description: string;
  cron_expression: string;
  timezone: string;
  format: OutputFormat;
  parameters: Record<string, unknown>;
  delivery_kind: DeliveryKind;
  delivery_config: { path?: string; to?: string[]; subject?: string };
  enabled: boolean;
}

export interface Subscription extends SubscriptionBody {
  id: string;
  owner_id: string;
  next_run_at: string | null;
  last_run_at: string | null;
  last_status: "succeeded" | "failed" | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export type ExecutionStatus = "running" | "succeeded" | "failed";

export interface Execution {
  id: string;
  report_id: string | null;
  report_version: number | null;
  report_name: string;
  user_id: string | null;
  subscription_id: string | null;
  source: "api" | "subscription";
  format: OutputFormat;
  parameters: Record<string, unknown> | null;
  status: ExecutionStatus;
  error: string | null;
  byte_count: number | null;
  duration_ms: number | null;
  started_at: string;
  finished_at: string | null;
}

/** Resultado de teste de conexão (falha de conexão também é 200, com `ok: false`). */
export interface ConnectionTestResult {
  ok: boolean;
  elapsed_ms: number;
  message: string;
  detail?: unknown;
}

/** Fonte cadastrada resumida (sem perfil nem segredo). */
export interface DataSourceRef {
  id: string;
  name: string;
  provider: string;
  description?: string;
  needs_configuration: boolean;
}

/** Fonte `connectionRef` do .nrep atual e a fonte do servidor que ela usa. */
export interface ReportDataSourceItem {
  alias: string;
  /** Provider declarado no .nrep. */
  provider: string;
  binding: DataSourceRef | null;
  resolved: DataSourceRef | null;
  resolved_by: "binding" | "name" | null;
}

export interface ReportDataSources {
  items: ReportDataSourceItem[];
  /** Fontes que podem ser associadas; `null` sem `reports.write`. */
  candidates: DataSourceRef[] | null;
  warnings?: string[];
}
