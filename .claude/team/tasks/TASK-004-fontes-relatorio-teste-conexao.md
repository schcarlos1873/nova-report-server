# Task Template

## Task ID: TASK-004
## Assigned Agent: nova-server-orchestrator (coordenação) · nova-server-api (backend) · frontend web (orquestrador)
## Status: DONE no backend (pendente validação com banco real e integração do frontend)

### Briefing
Hoje a execução resolve cada `connectionRef` do `.nrep` pelo NOME em `data_sources`. O portal precisa do
equivalente a "Manage > Data sources" do SSRS: (1) associar o alias de um relatório a QUALQUER fonte cadastrada
e (2) testar a conexão (fonte salva, valores de formulário antes de salvar, e o alias de um relatório).

### Contrato (API v1, aditivo; detalhes e exemplos em `docs/API.md`)
- Migração `0002_report_data_source_bindings.sql`: `report_data_source_bindings (report_id, alias, data_source_id,
  updated_by, updated_at)`, PK `(report_id, alias)`, FK `data_source_id ... ON DELETE RESTRICT`.
- Resolução na execução (preview, render, valores de parâmetro, assinaturas): associação → senão nome → senão 422
  `"fonte de dados '{alias}' não cadastrada nem associada no servidor"`. `profile.alias` é forçado ao alias.
- `GET /reports/{id}/data-sources` (reports.read): `{ items[{alias, provider, binding, resolved, resolved_by}], candidates|null }`.
- `PUT /reports/{id}/data-sources` (reports.write): `{ bindings: { alias: uuid|null } }` → corpo do GET + `warnings[]`.
  400: alias fora do `.nrep` atual, UUID inválido, fonte inexistente. Transacional.
- `DELETE /data-sources/{id}` com associações → 409 `conflict` "fonte em uso por N relatório(s)".
- Testes de conexão (200 sempre, `ok` indica o resultado): `POST /data-sources/{id}/test` (datasources.read),
  `POST /data-sources/test` (datasources.write; regra de reuso da senha salva), `POST /reports/{id}/data-sources/{alias}/test` (reports.write).
  Resposta `{ ok, elapsed_ms, message, detail? }`; `detail` = latência do driver em ms, só com `ok: true`.

### Decisões
- `connectionString` entra nos campos de destino (`TARGET_FIELDS`) que bloqueiam o reuso da senha salva: sem isso,
  um editor poderia apontar a connection string para um servidor próprio e capturar a senha salva pelo teste.
- Teste de arquivo (sqlite/csv/json) aplica a política de pastas e ignora `database`/`connectionString`
  (o driver SQLite os aceitaria como caminho alternativo e escaparia da política).
- A vaga do semáforo do teste é mantida pela tarefa até o driver terminar, mesmo após o timeout.
- Avisos adicionais no PUT: fonte sem destino configurado (esboço), além do provider diferente.

### Progress
- [x] Migração + `BindingRepository` (`src/storage/bindings.rs`) + `DataSourceRepository::by_ids`
- [x] Resolução por associação em `execution.rs` (`load_sources`, `open_source`, `pick`)
- [x] `ReportExecutor::test_connection` (semáforo, timeout, política de arquivos)
- [x] Rotas e handlers (`src/api/report_data_sources.rs`, `src/api/data_sources.rs`)
- [x] Testes unitários sem banco; docs/API.md e docs/ARCHITECTURE.md
- [ ] Validação com PostgreSQL real (migração, PUT/GET, 409 no DELETE) e e2e
- [ ] Frontend

### Final Report
Ver relatório entregue ao orquestrador: arquivos alterados, contrato, códigos de erro, resultados de
`cargo build/test/clippy` (limpos; 58 testes unitários) e riscos.

Riscos e pendências:
1. [Certo] Sem banco disponível, SQL novo (UPSERT/DELETE/COUNT, FK RESTRICT) não foi executado; consultas são `query_as` em runtime.
2. [Certo] Execução de fontes gerenciadas não reaplica a política de pastas; o teste de arquivo sim (pode divergir).
3. [Certo] `reports.write` associa o relatório a qualquer fonte e o executa contra ela; não há ACL por fonte.
4. [Provável] Cada teste com perfil distinto de rede cria um pool no cache do driver (chave inclui hash do segredo), liberado só por `idle_timeout`.
