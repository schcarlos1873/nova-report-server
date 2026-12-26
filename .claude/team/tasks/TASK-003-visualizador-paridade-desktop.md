# Task Template

## Task ID: TASK-003
## Assigned Agent: nova-server-orchestrator (coordenação) · nova-server-api (backend) · frontend web (orquestrador)
## Status: DONE (pendente validação com banco real)

### Briefing
O portal web deve renderizar relatórios como o `PreviewPane` do designer (`../nova-report/apps/desktop`):
barra de parâmetros com listas suspensas (filtros em cascata, `availableValues`/`dependsOn`), barra de
navegação (páginas, zoom, ajustar, atualizar dados), páginas em SVG sobre fundo cinza, avisos, exportação
PDF/Excel/CSV/Typst. O portal todo passa a usar o mesmo estilo (variáveis CSS), tema claro/escuro/sistema e
internacionalização pt-BR/en-US/es-ES do desktop.

Referência de produto: Web Portal do SSRS (navegar catálogo → abrir relatório → parâmetros → visualizar/exportar).

### Contratos novos (API v1, aditivos)
- `POST /reports/{id}/preview` (reports.execute): `{ parameters? }` → `{ pageCount, pagesSvg[], pageWidthMm,
  pageHeightMm, renderTimeMs, stats, warnings[], executionId }`. Registrado em `execution_logs` com `format = "svg"`.
- `POST /reports/{id}/parameters/{name}/values` (reports.execute): `{ parameters?, limit? }` →
  `{ values: [{ value, label }], truncated, waitingFor[] }`. Não registra execução.
- `POST /reports/{id}/render` passa a aceitar `format: "typst"` (sob demanda). Assinaturas continuam só pdf/xlsx/csv.

### Decisões
- SVG exibido via `<img src="blob:...">` (não `innerHTML`): o portal é multiusuário; `<img>` não executa script
  nem segue links do SVG. CSP atual já permite `img-src blob:`.
- "Ao vivo" do desktop re-renderiza a cada edição de layout; no servidor não há edição de layout → não se aplica.

### Progress
- [x] Backend: endpoints preview e parameter values, formato typst, testes, docs/API.md
- [x] Web: tema, i18n, estilos do desktop
- [x] Web: visualizador (ReportViewer) + ParamPicker em cascata + exportação
- [x] Web: i18n das demais páginas
- [x] Build, typecheck, testes

### Final Report
