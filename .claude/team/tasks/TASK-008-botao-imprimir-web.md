# Task

## Task ID: TASK-008
## Assigned Agent: nova-server-orchestrator (web)
## Status: DONE

### Briefing
Adicionar o botão Imprimir ao visualizador do portal e padronizar a barra de botões com o designer
(`nova-report` commit 877e75a: ícones de imprimir/exportar, regras de impressão).

### Progress
- [x] `web/src/features/viewer/ExportIcons.tsx`: mesmos ícones do designer (imprimir, PDF, Excel, CSV, Typst).
- [x] `web/src/lib/print.ts`: imprime as páginas já renderizadas (um `<img>` por página, `@page` no tamanho do
      relatório, margem 0); limpa no `afterprint` ou na impressão seguinte.
- [x] `ReportViewer.tsx`: botão Imprimir + separador + exportações em ícone (título/aria "Exportar X"; "Gerando X…"
      com pulso enquanto exporta).
- [x] `styles.css`: `.tool-icon`, cores PDF/Excel (com variante para o tema escuro), `@media print` em fundo branco.
- [x] i18n `pv.print` (pt-BR, en-US, es-ES); teste de `printStyle`.

### Final Report
[Certo] Chrome headless imprimiu 3 páginas Carta paisagem (792×612 pt), só o relatório, fundo branco no tema escuro.
[Certo] Barra conferida por captura nos temas claro e escuro. Testes 20/20, build ok.
[Provável] Diálogo real de impressão em Safari/Firefox não testado manualmente.
