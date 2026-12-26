# NovaReport Server Development Plan

This document outlines the strategic plan for developing the `nova-report-server`.

## Objective
To create a robust, SSRS-inspired report server that integrates deeply with the `nova-report` engine and uses PostgreSQL for high-performance metadata management.

Legenda: [x] concluído e testado · [~] parcial (ver nota) · [ ] pendente

## Phase 1: Foundation & Infrastructure — concluída
- [x] **Environment Setup**
    - [x] `docker-compose.yml` para PostgreSQL (senha via `.env`, porta só em loopback, healthcheck).
    - [x] Estrutura do projeto e `.claude` (Agents & Skills).
    - [x] `PROTOCOL.md` e `CONTRACTS.md`.
- [x] **Initial Workspace**
    - [x] Projeto Rust (`Cargo.toml`, `.env.example`, `.gitignore`).

## Phase 2: Data Layer & Core Schema — concluída
- [x] **Database Design**
    - [x] Schema: `reports` (+ `report_versions`), `data_sources`, `users`, `roles`, `user_roles`, `subscriptions`, `execution_logs`.
    - [x] Migrações com **SQLx** (`migrations/`), não Diesel: o `nova-connectors` já usa SQLx 0.8.
- [x] **Data Access Layer (DAL)**
    - [x] Repository pattern (`src/storage/`).
    - [x] Connection pooling (`PgPool`).

## Phase 3: Core API & Report Management — concluída (REST)
- [~] **REST/gRPC API Implementation**
    - [x] CRUD de Reports e DataSources (REST v1, `docs/API.md`).
    - [x] Middleware de autenticação e autorização (JWT + RBAC).
    - [ ] gRPC: adiado, sem consumidor definido.
    - [ ] OpenAPI/Swagger gerado: hoje o contrato é `docs/API.md`.
- [x] **Report Execution Integration**
    - [x] Integração com o `nova-engine` (PDF/XLSX/CSV).
    - [x] Execution Engine no servidor (semáforo, timeout, log de execução).

## Phase 4: Advanced Features (SSRS Inspiration) — concluída (MVP)
- [x] **Data Source Management**
    - [x] Todos os providers do `nova-connectors` (PostgreSQL, MySQL, SQL Server, SQLite, CSV, JSON, REST...).
    - [x] Armazenamento seguro de credenciais (AES-256-GCM).
- [x] **Scheduling & Subscriptions**
    - [x] Agendador cron com fuso horário, seguro para várias instâncias.
    - [x] Entrega por arquivo (testada E2E) e por e-mail SMTP (sem teste contra SMTP real).
- [x] **Report Catalog & Discovery**
    - [x] Pastas, busca (pg_trgm) e versões.

## Recursos externos controlados (allowlist) — concluído
- [x] Fontes inline `sqlite`/`csv`/`json` e imagens `file` dentro de `NOVA_LOCAL_RESOURCE_ROOTS` (locais ou compartilhamentos montados).
- [x] Imagens `url` de hosts em `NOVA_IMAGE_URL_ALLOWED_HOSTS` (https por padrão, allowlist em cada redirecionamento, limite de tamanho).
- [x] Elementos imagem com caminho literal passam pela mesma política (antes liam qualquer arquivo).
- [x] `ATTACH` em SQLite recusado. Testes unitários (`cargo test`: 40 passed).
- [ ] Validar com compartilhamento SMB/NFS real e com o banco de imagens da empresa (exige ambiente).
- [ ] Imagem `database` com caminho no campo: exige mudança no `nova-engine` (risco 24 em `docs/ARCHITECTURE.md`).

## Fontes de dados na publicação — concluído (pendente validação em navegador)
- [x] Fonte `connectionRef` inexistente é criada como esboço (alias + provider + options) por quem tem `datasources.write`.
- [x] Fonte existente que difere: 409 `data_source_conflict` até o cliente decidir `overwrite` (mescla) ou `keep`.
- [x] `POST /reports/analyze` e diálogo de decisão na UI (publicar e nova versão); selo "pendente de configuração".
- [x] Testes: `cargo test` 47 passed; Vitest 12 passed; `tsc` e build sem erros.
- [ ] Teste manual da UI e E2E contra PostgreSQL.
- [ ] Gravação do relatório e das fontes na mesma transação (hoje: fonte que falha vira aviso).

## Phase 5: Hardening & Launch — pendente
- [ ] **Security Audit**: exige revisão humana especializada. Ponto de partida: os riscos residuais em `docs/ARCHITECTURE.md`.
- [ ] **Performance Benchmarking**: carga concorrente de renderização e calibragem de `NOVA_MAX_CONCURRENT_RENDERS`.
- [ ] **Final Documentation**: manual de operação (backup, rotação de chave, deploy).
- [ ] Itens levantados: rate limiting no login, ACL por pasta, revogação de token, rotação da chave mestra, Dockerfile/CI, testes de integração em Rust.

## Phase 6: Aplicação web (portal) — concluída (MVP), pendente validação em navegador
Decisões: SPA servida pelo axum na mesma origem, portal completo na primeira entrega e token em memória +
`sessionStorage` da aba (ADR em `docs/ARCHITECTURE.md`). Detalhes em `web/README.md`.

- [x] **Servidor**
    - [x] `NOVA_WEB_DIR` opcional: serve o build da UI; sem `index.html`, só aviso no log e a API segue no ar.
    - [x] Roteamento: `/api` e `/health` reservados, com 404 JSON; deep links → `index.html`; `/assets/<inexistente>` → 404; 405 fora de GET/HEAD; segmentos com `.` → 404; sem listagem de diretório.
    - [x] Cabeçalhos de segurança (CSP, `nosniff`, `no-referrer`, `X-Frame-Options: DENY`) em todas as respostas.
    - [x] `Cache-Control`: `no-cache` na UI, `immutable` em `/assets/*`, `no-store` na API.
    - [x] Testes unitários do roteamento em `src/api/mod.rs` (11 novos; relatado: `cargo test` 29 passed) e E2E `tests/e2e.sh` contra servidor com `NOVA_WEB_DIR` (relatado: 61 ok / 0 falha).
- [x] **Aplicação (`web/`, React 19 + Vite 8 + TypeScript)**
    - [x] Login, sessão com expiração (margem de 15 s) e logout em 401.
    - [x] Catálogo: pastas, breadcrumb, busca recursiva, publicar `.nrep` e "nova pasta" (só navegação).
    - [x] Relatório: executar com parâmetros, preview PDF e download PDF/XLSX/CSV; versões; propriedades (renomear, mover, descrição, nova versão com `expected_version`, excluir).
    - [x] Assinaturas: lista e formulário (presets de cron, fuso IANA, e-mail/arquivo, parâmetros).
    - [x] Execuções: filtros, paginação e detalhe do erro.
    - [x] Admin: fontes de dados (senha só-escrita, remover senha, opções JSON) e usuários (papéis, ativar/desativar).
    - [x] Meu perfil: nome, e-mail e senha.
    - [x] Vitest e `tsc` sem erros; build do Vite sem CSS/JS inline (relatado na entrega).
- [ ] **Pendências**
    - [ ] Teste manual em navegador (Chrome, Firefox e Safari) de todas as telas. Exige validação humana.
    - [ ] Preview de PDF sob `object-src 'none'`: confirmar por navegador. Afrouxar a CSP é decisão de segurança.
    - [ ] `availableValues` (listas de valores por query e cascata `dependsOn`): exige endpoint novo e trabalho no engine e na API.
    - [ ] Cancelamento real de execução no servidor (hoje só interrompe a espera no navegador).
    - [ ] Escala da UI: seletor de relatório limitado a 500 itens e nomes de relatório na lista de assinaturas buscados com 1 requisição por relatório (N+1).
    - [ ] Dono formal do `web/` no time de agentes (hoje: orquestrador).
