# Task

## Task ID: TASK-005
## Assigned Agent: nova-server-orchestrator (storage, api e web coordenados)
## Status: DONE

### Briefing
Permitir criar pastas no catálogo (inclusive vazias) e mover relatórios de uma pasta para outra.
Antes, pastas eram apenas derivadas de `reports.folder`: uma "nova pasta" só existia depois de publicar nela.

### Progress
- [x] Storage: migração `0003_folders.sql` (tabela `folders`, preenchida com as pastas já em uso), `FolderRepository`, `ReportRepository::move_many` e união de `folders` em `child_folders`; publicar/mover grava a pasta de destino e as ancestrais.
- [x] API: `GET/POST/DELETE /folders`, `POST /reports/move` (transação, tudo ou nada, 404/409).
- [x] Web: "Nova pasta" cria no servidor; seleção de relatórios no catálogo e na busca, ação "Mover" com sugestão de pastas; "Excluir pasta" para pasta vazia; textos em pt-BR, en-US e es-ES.
- [x] QA: testes unitários (regras de pasta, ancestrais, rotas com autenticação); validação ponta a ponta numa instância temporária com banco descartável.
- [x] Docs: `docs/API.md`.

### Final Report
[Certo] Criar, listar, excluir pasta vazia e mover relatórios funcionam ponta a ponta (201/409/400/404/204 verificados).
[Certo] Mover é atômico: conflito de nome ou id inexistente não move nenhum relatório.
[Provável] A migração `0003` roda sem erro no banco de desenvolvimento (validada em transação desfeita com os dados atuais).
