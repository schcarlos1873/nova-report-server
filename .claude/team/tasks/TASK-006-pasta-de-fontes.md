# Task

## Task ID: TASK-006
## Assigned Agent: nova-server-orchestrator (engine + docs)
## Status: DONE

### Briefing
Fontes do `.nrep` ausentes no servidor fazem o relatório sair na serifada padrão. `NOVA_EXTENSIONS_DIRS` não lê
`.ttf`/`.otf` soltos (o `nova-extensions` só procura fontes em extensões `font-pack`). Criar uma pasta só de fontes,
`NOVA_FONTS_DIRS`, como boa prática de operação.

### Progress
- [x] Config: `NOVA_FONTS_DIRS` (lista de pastas absolutas; relativa impede a subida; inexistente só avisa).
- [x] Engine: `folder_fonts` reusa `nova_extensions::fonts::discover`; precedência embutidas → pastas → extensões → sistema; log das famílias carregadas.
- [x] Mensagem `font_unavailable` aponta para `NOVA_FONTS_DIRS`.
- [x] Docs: CONFIGURACAO (correção de `NOVA_EXTENSIONS_DIRS`), OPERACAO (seção Fontes), `.env.example`.
- [x] QA: testes unitários (config, carga de fonte solta, arquivo inválido, pasta inexistente) e teste ponta a ponta com instância temporária.

### Final Report
[Certo] Com `NOVA_SYSTEM_FONTS=false` e Arial/Impact copiadas em `NOVA_FONTS_DIRS`, a análise do `rotulo_bob_540` não gera aviso de fonte; sem a pasta, avisa Arial e Impact.
[Certo] `.ttf` inválido vira aviso no log, sem derrubar o start.
