# Task

## Task ID: TASK-002
## Assigned Agent: nova-server-orchestrator (coordenação + SPA), nova-server-api (servir estáticos), nova-server-qa, nova-server-docs
## Status: DONE (pendente validação humana em navegador)

### Briefing
Implementar a aplicação web (portal estilo "SSRS Web Portal") do `nova-report-server`.

Decisões do usuário (2026-12-20):
- **Stack:** SPA React 19 + Vite + TypeScript em `web/` (mesmo stack do desktop `../nova-report/apps/desktop`),
  com build estático servido pelo próprio axum, na **mesma origem** (sem CORS, um deploy só).
- **Escopo:** portal completo sobre a API REST v1: login, catálogo/pastas/busca, executar com parâmetros e baixar
  PDF/XLSX/CSV, publicar/versões, assinaturas, histórico de execuções, admin de fontes de dados e usuários.
- **Sessão:** JWT no cliente (memória + `sessionStorage` da aba), sem mudar a camada auth. Mitigação: CSP rígida.

Contrato consumido: `docs/API.md` (sem alterações de contrato nesta tarefa).

### Progress
- [x] `nova-server-api`: servir `NOVA_WEB_DIR` (fallback SPA), 404 JSON para rotas desconhecidas em `/api` e
      `/health`, headers de segurança (CSP etc.) e cache. As ferramentas `run_*` do MCP `local_worker` abortaram
      (SIGABRT) para o agente; build e testes foram rodados pelo orquestrador.
- [x] Orquestrador: SPA em `web/` (tsc ok, vitest 10/10, build Vite sem inline)
- [x] QA: 11 testes Rust novos (escritos pelo `nova-server-api`), 29/29 no `cargo test`; E2E `tests/e2e.sh` 61/61
      com `NOVA_WEB_DIR` ativo, em banco descartável (`nova_e2e_web`, removido depois); curl dos status e headers.
      O agente `nova-server-qa` não foi acionado, pelo mesmo problema de ferramentas.
- [x] `nova-server-docs`: README, ARCHITECTURE, CONFIGURACAO, OPERACAO, PLAN (Phase 6), web/README; `.env.example` e `.gitignore` ajustados pelo orquestrador
- [ ] Validação humana: teste manual no navegador (Chrome, Firefox, Safari), em especial o preview de PDF sob a CSP

### Lacunas conhecidas (fora do escopo)
- `availableValues` dos parâmetros (listas por query, cascata) não tem endpoint no servidor: a UI usa campo livre.

### Final Report
- SPA completa em `web/`, servida pelo axum via `NOVA_WEB_DIR` na mesma origem [Certo: build, testes, E2E 61/61, curl].
- Mudança visível na API: rotas desconhecidas em `/api` e `/health` passaram de 404 sem corpo para 404 JSON (compatível).
- Pendências: teste manual em navegador (preview de PDF sob `object-src 'none'` [Provável risco]); endpoint de
  `availableValues`; `.env` local com `NOVA_ADMIN_PASSWORD` vazia (banco novo sobe sem admin).
- Ferramentas `run_*` do MCP `local_worker` abortam com SIGABRT: os agentes especialistas não conseguem compilar nem testar.
