# Task

## Task ID: TASK-009
## Assigned Agent: nova-server-api
## Status: DONE

### Briefing
Permitir que o `nova-report-component` (embutido em sistemas de outra origem) chame a API: CORS configurável.

### Progress
- [x] `NOVA_CORS_ORIGINS` em `src/config.rs` (origens exatas, sem curinga; inválida impede a subida) + teste.
- [x] `CorsLayer` só em `/api/v1` (`src/api/mod.rs`): GET/POST, Authorization/Content-Type, expõe
      Content-Disposition e X-Execution-Id, sem credenciais + teste (preflight permitido/negado, 401 com headers).
- [x] Docs: CONFIGURACAO.md, API.md ("Uso embutido"), .env.example.

### Final Report
[Certo] 76 testes passam. Sem a variável, nada muda (CORS desligado).
