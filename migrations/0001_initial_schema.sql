-- NovaReport Server — schema inicial (Fase 2).
-- Convenções: UUID v4 gerado pela aplicação, timestamps em UTC (timestamptz),
-- nomes em snake_case, segredos NUNCA em texto claro.

CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- ---------------------------------------------------------------------------
-- Segurança: usuários e papéis (RBAC inspirado no SSRS: Browser/Publisher/Content Manager)
-- ---------------------------------------------------------------------------
CREATE TABLE roles (
    id          UUID PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL DEFAULT '',
    permissions TEXT[] NOT NULL DEFAULT '{}',
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE users (
    id            UUID PRIMARY KEY,
    username      TEXT NOT NULL,
    display_name  TEXT NOT NULL DEFAULT '',
    email         TEXT,
    password_hash TEXT NOT NULL,
    is_active     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_login_at TIMESTAMPTZ
);
CREATE UNIQUE INDEX users_username_ci ON users (lower(username));

CREATE TABLE user_roles (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role_id UUID NOT NULL REFERENCES roles(id) ON DELETE RESTRICT,
    PRIMARY KEY (user_id, role_id)
);

INSERT INTO roles (id, name, description, permissions) VALUES
  ('00000000-0000-4000-8000-000000000001', 'admin',
   'Administrador: acesso total (equivalente a System Administrator + Content Manager)',
   ARRAY['reports.read','reports.execute','reports.write','datasources.read','datasources.write',
         'subscriptions.own','subscriptions.admin','executions.read_all','users.admin']),
  ('00000000-0000-4000-8000-000000000002', 'publisher',
   'Publicador: publica e mantém relatórios, consulta fontes de dados',
   ARRAY['reports.read','reports.execute','reports.write','datasources.read','subscriptions.own']),
  ('00000000-0000-4000-8000-000000000003', 'browser',
   'Navegador: consulta e executa relatórios, gerencia as próprias assinaturas',
   ARRAY['reports.read','reports.execute','subscriptions.own']);

-- ---------------------------------------------------------------------------
-- Fontes de dados compartilhadas (equivalente aos Shared Data Sources do SSRS).
-- `name` é o alias referenciado por `connectionRef` no .nrep.
-- `profile` = nova_domain::connection::ConnectionProfile SEM segredo.
-- Segredo cifrado com AES-256-GCM (chave mestra fora do banco; AAD = id).
-- ---------------------------------------------------------------------------
CREATE TABLE data_sources (
    id            UUID PRIMARY KEY,
    name          TEXT NOT NULL UNIQUE,
    provider      TEXT NOT NULL,
    description   TEXT NOT NULL DEFAULT '',
    profile       JSONB NOT NULL,
    secret_nonce  BYTEA,
    secret_cipher BYTEA,
    created_by    UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT data_sources_secret_pair CHECK ((secret_nonce IS NULL) = (secret_cipher IS NULL))
);

-- ---------------------------------------------------------------------------
-- Catálogo de relatórios (.nrep publicado + histórico de versões)
-- ---------------------------------------------------------------------------
CREATE TABLE reports (
    id          UUID PRIMARY KEY,
    name        TEXT NOT NULL,
    folder      TEXT NOT NULL DEFAULT '/',
    description TEXT NOT NULL DEFAULT '',
    content     TEXT NOT NULL,
    version     INTEGER NOT NULL DEFAULT 1,
    created_by  UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by  UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT reports_folder_format CHECK (folder ~ '^/([^/]+(/[^/]+)*)?$')
);
CREATE UNIQUE INDEX reports_folder_name_ci ON reports (folder, lower(name));
CREATE INDEX reports_folder_prefix ON reports (folder text_pattern_ops);
CREATE INDEX reports_search_trgm ON reports
    USING gin ((name || ' ' || description || ' ' || folder) gin_trgm_ops);

CREATE TABLE report_versions (
    report_id  UUID NOT NULL REFERENCES reports(id) ON DELETE CASCADE,
    version    INTEGER NOT NULL,
    content    TEXT NOT NULL,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (report_id, version)
);

-- ---------------------------------------------------------------------------
-- Assinaturas (agendamento cron + entrega por arquivo ou e-mail)
-- ---------------------------------------------------------------------------
CREATE TABLE subscriptions (
    id              UUID PRIMARY KEY,
    report_id       UUID NOT NULL REFERENCES reports(id) ON DELETE CASCADE,
    owner_id        UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    description     TEXT NOT NULL DEFAULT '',
    cron_expression TEXT NOT NULL,
    timezone        TEXT NOT NULL DEFAULT 'America/Sao_Paulo',
    format          TEXT NOT NULL CHECK (format IN ('pdf','xlsx','csv')),
    parameters      JSONB NOT NULL DEFAULT '{}'::jsonb,
    delivery_kind   TEXT NOT NULL CHECK (delivery_kind IN ('file','email')),
    delivery_config JSONB NOT NULL DEFAULT '{}'::jsonb,
    enabled         BOOLEAN NOT NULL DEFAULT TRUE,
    next_run_at     TIMESTAMPTZ,
    last_run_at     TIMESTAMPTZ,
    last_status     TEXT,
    last_error      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX subscriptions_due ON subscriptions (next_run_at) WHERE enabled;
CREATE INDEX subscriptions_owner ON subscriptions (owner_id);

-- ---------------------------------------------------------------------------
-- Log de execuções (equivalente ao ExecutionLog do SSRS)
-- ---------------------------------------------------------------------------
CREATE TABLE execution_logs (
    id              UUID PRIMARY KEY,
    report_id       UUID REFERENCES reports(id) ON DELETE SET NULL,
    report_version  INTEGER,
    report_name     TEXT NOT NULL,
    user_id         UUID REFERENCES users(id) ON DELETE SET NULL,
    subscription_id UUID REFERENCES subscriptions(id) ON DELETE SET NULL,
    source          TEXT NOT NULL CHECK (source IN ('api','subscription')),
    format          TEXT NOT NULL,
    parameters      JSONB,
    status          TEXT NOT NULL CHECK (status IN ('running','succeeded','failed')),
    error           TEXT,
    byte_count      BIGINT,
    duration_ms     BIGINT,
    started_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at     TIMESTAMPTZ
);
CREATE INDEX execution_logs_started ON execution_logs (started_at DESC);
CREATE INDEX execution_logs_report ON execution_logs (report_id, started_at DESC);
CREATE INDEX execution_logs_user ON execution_logs (user_id, started_at DESC);
