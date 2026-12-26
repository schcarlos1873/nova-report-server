# NovaReport Server — Aplicação web

Portal web (SPA) do NovaReport Server. Consome a API REST v1 ([../docs/API.md](../docs/API.md)) e é servido pelo
próprio servidor axum na **mesma origem** da API, quando `NOVA_WEB_DIR` aponta para o build
(ver [../docs/CONFIGURACAO.md](../docs/CONFIGURACAO.md)). Por isso não há CORS nem URL base configurável: o cliente
chama sempre `/api/v1` relativo à página (`src/api/client.ts`).

## Stack
React 19 · react-router 7 · TypeScript 5.9 · Vite 8 · Vitest 5 (versões em `package.json`). É o mesmo stack do
designer desktop.

## Pré-requisitos
- **Node.js + npm.** O build foi validado com Node 26. A versão mínima suportada não foi determinada.
- Para `npm run dev`: o servidor Rust rodando (padrão `http://127.0.0.1:8080`).

## Comandos
Execute dentro de `web/`:

```bash
npm install          # dependências (usa package-lock.json)
npm run build        # tsc -b && vite build → gera web/dist (index.html + assets/)
npm run dev          # Vite em http://localhost:5173, com proxy de /api e /health para NOVA_API_URL
npm test             # vitest run
npm run typecheck    # tsc -b --noEmit
```

- `NOVA_API_URL` só é lida pelo `vite.config.ts` no modo dev. O padrão é `http://127.0.0.1:8080`. Exemplo:
  `NOVA_API_URL=http://127.0.0.1:9090 npm run dev`.
- Em produção, aponte o servidor para o build: `NOVA_WEB_DIR=/caminho/para/web/dist`.
- O build não gera sourcemaps (`sourcemap: false`) e os nomes dos arquivos em `assets/` levam hash de conteúdo.
  Isso permite o cache imutável que o servidor aplica a `/assets/*`.

## Estrutura

| Pasta | Conteúdo |
| :--- | :--- |
| `src/api/` | `client.ts` (fetch, envelope de erro, 401, downloads binários e `Content-Disposition`), `endpoints.ts` (uma função por rota da API) e `types.ts` (tipos do contrato) |
| `src/auth/` | `session.tsx`: sessão (token, expiração, `/auth/me`, permissões) |
| `src/lib/` | `params.ts` (formulário de parâmetros → objeto `parameters`), `format.ts` (formatação), `useAsync.ts` |
| `src/components/` | `Layout.tsx` (menu por permissão), `ParamFields.tsx` (campos de parâmetros) e `ui.tsx` (componentes básicos) |
| `src/pages/` | Uma página por tela (lista abaixo) |
| `src/__tests__/` | Testes Vitest de `client` e `params` |

## Telas

| Rota | Tela |
| :--- | :--- |
| `/login` | Login |
| `/catalog/*` | Catálogo: pastas, breadcrumb, busca recursiva e publicação de `.nrep`. "Nova pasta" só navega para o caminho: uma pasta só existe no servidor enquanto contiver algum relatório |
| `/reports/:id` | Relatório, em três abas. **Executar**: formulário de parâmetros, "Visualizar (PDF)" em iframe com URL `blob:` e "Baixar" em PDF, XLSX ou CSV. **Versões**: histórico, com download do `.nrep` de cada versão. **Propriedades**: renomear, mover, descrição, nova versão (com `expected_version`) e excluir |
| `/subscriptions`, `/subscriptions/new`, `/subscriptions/:id` | Assinaturas: lista e formulário com presets de cron, fuso IANA, entrega por e-mail ou arquivo e parâmetros |
| `/executions` | Execuções: filtros por status, usuário e relatório, paginação e detalhe do erro |
| `/admin/data-sources` | Fontes de dados (`datasources.read`): providers postgres, mysql, mssql, sqlite, csv, json e rest; senha só-escrita, remover senha e opções em JSON |
| `/admin/users` | Usuários (`users.admin`): papéis e ativar/desativar |
| `/profile` | Meu perfil: nome, e-mail e senha |

## Decisões de sessão e segurança

- **Token em memória + `sessionStorage` da aba** (`src/auth/session.tsx`, chave `nova.session`). O espelho em
  `sessionStorage` existe só para a sessão sobreviver a um F5 na mesma aba. Não usa `localStorage`, que persistiria
  entre abas e reinícios, nem cookie, porque a API só aceita `Authorization: Bearer`. As requisições usam
  `credentials: "omit"` e `cache: "no-store"`. [Certo]
- **Expiração:** a sessão expira localmente 15 s antes do `expires_in` devolvido pelo login, o que leva a logout
  automático. Qualquer 401 da API, fora do login, também faz logout. Ao recarregar a página, o token salvo é
  revalidado com `GET /auth/me`. [Certo]
- **Risco residual:** um XSS na origem conseguiria ler o token enquanto a aba estiver aberta. Mitigações: CSP do
  servidor com `script-src 'self'` e nenhum uso de `dangerouslySetInnerHTML` no código-fonte da UI. Mesmo assim, a
  mitigação não elimina o risco. [Provável]
- **Sem revogação:** logout ou troca de senha não invalidam tokens já emitidos. Eles valem até expirar
  (limitação do servidor, risco 2 em [../docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md)). [Certo]
- **Permissões na UI são só cosméticas:** menus, telas e ações são escondidos conforme `permissions` de
  `/auth/me`, mas quem autoriza é o servidor, a cada requisição. [Certo]

## Parâmetros de relatório

Regras em `src/lib/params.ts`:
- Campos vazios são **omitidos** do corpo. O servidor aplica o `defaultValue` declarado no `.nrep`, inclusive
  `today`, `firstDayOfMonth` e `firstDayOfYear`.
- `multiValue`: valores separados por vírgula. O código também aceita `;` e quebra de linha como separadores.
- Validação leve no cliente para `int`, `float`, `date` (`AAAA-MM-DD`), `datetime` e `bool`. A validação definitiva
  é do servidor.

## Limitações conhecidas

- **`availableValues` não é suportado** (listas de valores vindas de query e cascata com `dependsOn`): não há
  endpoint no servidor para isso, então o usuário digita o valor. Resolver exige trabalho no engine e na API.
- **Cancelar uma execução** só interrompe a espera no navegador. A renderização continua no servidor até terminar.
- Ao criar uma assinatura, a seleção de relatório lista **até 500** relatórios.
- A lista de assinaturas faz **uma requisição por relatório distinto** para obter os nomes.
- **Preview de PDF:** o iframe `blob:` depende de `frame-src blob:` na CSP, mas o servidor também envia
  `object-src 'none'`. Esse valor pode bloquear o visualizador de PDF embutido de alguns navegadores. [Provável]
  O botão "Baixar" é o caminho alternativo. Afrouxar a CSP é uma decisão de segurança.
- Pastas do catálogo cujo nome começa com `.` não abrem por link direto: o servidor devolve 404 para qualquer
  segmento de URL iniciado por `.` (ver [../docs/API.md](../docs/API.md#aplicação-web-e-roteamento)).
- **Ainda sem validação manual em navegador** (Chrome, Firefox e Safari). A validação até aqui foi: `tsc` sem erros,
  testes Vitest e build do Vite sem CSS/JS inline, conforme relatado na entrega (TASK-002).
