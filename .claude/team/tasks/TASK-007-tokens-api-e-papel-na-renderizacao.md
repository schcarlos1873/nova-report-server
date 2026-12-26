# Task

## Task ID: TASK-007
## Assigned Agent: nova-server-orchestrator (auth, storage, api, web)
## Status: DONE

### Briefing
Suporte ao novo CLI `nova-report-print`: autenticação por token de serviço (sem senha na linha de comando) e troca
de papel/orientação na renderização.

### Progress
- [x] Storage: migração `0004_api_tokens.sql` e `ApiTokenRepository` (busca por hash, revogação, último uso).
- [x] Auth: `auth::tokens` (geração `nrt_` + 32 bytes, SHA-256); extrator aceita `Bearer nrt_...` além do JWT.
- [x] API: `GET/POST /api-tokens`, `DELETE /api-tokens/{id}` (users.admin); `page` em `POST /reports/{id}/render`.
- [x] Web: seção "Tokens de API" na página de usuários (criar, mostrar uma vez, copiar, revogar), 3 idiomas.
- [x] Docs: API.md e OPERACAO.md.

### Final Report
[Certo] Token válido autentica como o usuário dono; adulterado/revogado → 401; usuário sem users.admin → 403 nas rotas de token.
[Certo] `page: {paperSize: Letter, orientation: landscape}` gera PDF 792×612 pt; Legal 612×1008; `Custom` → 400.
