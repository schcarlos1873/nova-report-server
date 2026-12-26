# Task Template

## Task ID: TASK-001
## Assigned Agent: nova-server-orchestrator (execução direta; ver Final Report)
## Status: DONE

### Briefing
Implementar o `nova-report-server` conforme `PLAN.md`, fases 1 a 4: fundação, schema e DAL, API REST
com autenticação e execução pelo `nova-engine`, fontes de dados com credenciais seguras, assinaturas
agendadas e catálogo. A Fase 5 (auditoria e benchmark) depende de validação humana.

### Progress
- [x] Fase 1: Cargo, compose endurecido, `.env.example` (camada: infra)
- [x] Fase 2: migração inicial e repositórios SQLx (camada: storage)
- [x] Fase 3: API REST v1, JWT/Argon2/RBAC, integração com o engine (camadas: api, auth, engine)
- [x] Fase 4: fontes cifradas, agendador cron e entrega, catálogo (camadas: storage, engine, api)
- [x] QA: 18 testes unitários e 61 verificações E2E com PostgreSQL real e renderização real de PDF/XLSX/CSV
- [x] Documentação: README, `docs/ARCHITECTURE.md`, `docs/API.md`, `PLAN.md`

### Final Report
- Os agentes especialistas não foram acionados [Certo]. Eles só têm ferramentas `mcp__workspace__*`,
  esse servidor MCP não estava carregado na sessão e o `.mcp.json` aponta a raiz do workspace para
  `/Users/carlos/projetos/mcp`, não para este projeto. O orquestrador executou as camadas respeitando
  os donos de módulo definidos em `docs/ARCHITECTURE.md`.
- Bug encontrado pelo E2E e corrigido: `ConnectionProfile` (camelCase) descartava em silêncio
  `connection_string`, o que escapava da checagem de senha inline. Campos desconhecidos agora retornam 400.
- Riscos de segurança do engine em contexto servidor (`connectionStringRef` lendo variáveis de ambiente,
  fontes inline e imagens lendo arquivos ou URLs) estão mitigados pela política em `src/engine/policy.rs` [Certo].
- Pendências: ver Fase 5 em `PLAN.md` e "Riscos residuais" em `docs/ARCHITECTURE.md`.
