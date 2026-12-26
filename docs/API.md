# API REST v1 — NovaReport Server

- **Base:** `/api/v1` para todos os recursos. Os endpoints de saúde ficam **fora** do prefixo, na raiz (`/health/...`).
- **Formato:** JSON UTF-8. Respostas binárias são documentadas em cada rota.
- **Autenticação:** `Authorization: Bearer <token>`. O prefixo `bearer ` em minúsculas também é aceito.
  Login e health não exigem autenticação.
- **Autorização:** a cada requisição, o usuário e suas permissões são recarregados do banco. Usuário inativo
  recebe 401 imediatamente, mesmo com token válido.
- **Tamanho máximo do corpo:** `NOVA_MAX_BODY_BYTES` (padrão 10 MiB).
- **Paginação:** onde houver `limit`/`offset`, o padrão é `limit=50`, ajustado ao intervalo 1–500, e `offset` mínimo 0.
- **Aplicação web:** com `NOVA_WEB_DIR` configurada, o mesmo servidor também entrega a SPA fora dos prefixos da API.
  Ver [Aplicação web e roteamento](#aplicação-web-e-roteamento).

## Erros

Formato: `{ "error": "<código>", "message": "..." }`. O campo `issues` aparece **somente** em `invalid_report`, e
`conflicts` **somente** em `data_source_conflict`.

| HTTP | `error` | Quando |
| :--- | :--- | :--- |
| 400 | `bad_request` | Entrada inválida. Também é devolvido quando o banco rejeita um valor por restrição `CHECK` (SQLSTATE 23514) |
| 401 | `unauthorized` | Sem token, token inválido ou expirado, usuário inexistente ou inativo, credenciais de login incorretas |
| 403 | `forbidden` | Sem permissão |
| 404 | `not_found` | Recurso inexistente. Em assinaturas, também quando a assinatura é de outro dono, para não revelar sua existência. Também para rota inexistente sob `/api` ou `/health`, com `message` `"rota não encontrado(a)"` |
| 409 | `conflict` | Nome duplicado (23505), registro referenciado (23503), versão desatualizada, último admin, excluir o próprio usuário, excluir fonte de dados associada a relatórios (`fonte em uso por N relatório(s)`) |
| 409 | `data_source_conflict` | Publicação com fonte `connectionRef` já cadastrada que difere do `.nrep`, sem decisão em `data_sources` (traz `conflicts`). Nada é gravado |
| 422 | `invalid_report` | `.nrep` inválido ou que viola a política do servidor (traz `issues`) |
| 422 | `render_failed` | Falha na execução, incluindo fonte de dados referenciada que não está cadastrada nem associada |
| 500 | `internal` | Erro interno. O detalhe vai só para o log; o cliente recebe `"erro interno"` |
| 503 | `busy` | Nenhuma vaga de execução livre após 30 s de espera (`NOVA_MAX_CONCURRENT_RENDERS`) |
| 504 | `timeout` | Execução excedeu `NOVA_RENDER_TIMEOUT_SECS` |

Formato de cada item de `issues`: `{ "severity": "error"|"warning", "path": "...", "message": "..." }`. Violações da
política do servidor trazem também `"code": "server_policy"`; avisos sobre fontes de dados na publicação, `"code": "data_source"`.

> **Atenção:** rejeições geradas pelos *extractors* do axum, antes de o handler rodar, **não** seguem o envelope
> acima. Exemplos: JSON malformado, campo obrigatório ausente, tipo errado, `Content-Type` ausente, UUID inválido
> na rota e corpo acima do limite. Nesses casos o axum responde com seu próprio status e corpo em texto.
> Os códigos exatos (400/413/415/422) dependem do axum 0.8 e estão *a confirmar* por teste.
> Método errado numa rota existente da API (por exemplo `POST /health/live`) também recebe o 405 padrão do axum,
> fora do envelope.

## Saúde (sem prefixo `/api/v1`, sem autenticação)
| Rota | Resposta |
| :--- | :--- |
| `GET /health/live` | `200` sem corpo, enquanto o processo estiver no ar |
| `GET /health/ready` | `200 {"status":"ok"}` se `SELECT 1` funciona no banco; senão `503 {"status":"database_unavailable"}` |

## Uso embutido (CORS)
O componente `nova-report-component` (Web Component + wrappers React/Angular) chama a API direto do navegador do
sistema hospedeiro. Para outra origem, liste-a em `NOVA_CORS_ORIGINS`.
- CORS só em `/api/v1`, só para as origens listadas (comparação exata). Métodos `GET`/`POST`; headers
  `Authorization`, `Content-Type`, `Accept`, `Accept-Language`; expõe `Content-Disposition` e `X-Execution-Id`;
  preflight em cache por 1 h; sem `Allow-Credentials`.
- O componente usa `GET /reports?q=`, `GET /reports/{id}/parameters`, `POST /reports/{id}/preview`,
  `POST /reports/{id}/parameters/{name}/values` e `POST /reports/{id}/render`, com o token que o hospedeiro
  fornece (`getToken()`). Não exponha tokens de API `nrt_` no navegador: use o login do próprio usuário ou um
  token obtido pelo backend do hospedeiro.

## Aplicação web e roteamento

Implementação em `src/api/mod.rs`, com o fallback único do router. A pasta da UI é definida por `NOVA_WEB_DIR`
([CONFIGURACAO.md](CONFIGURACAO.md#aplicação-web)).

**Prefixos reservados ao backend:** `/api`, `/api/...`, `/health` e `/health/...`. Eles nunca devolvem o
`index.html`. Rota inexistente nesses prefixos, com qualquer método, responde:

```
404 {"error":"not_found","message":"rota não encontrado(a)"}
```

> **Mudança compatível:** antes, rota inexistente na API devolvia 404 **sem corpo**. Agora o status é o mesmo e o
> corpo segue o envelope de erro. Isso vale com ou sem `NOVA_WEB_DIR`. Só clientes que dependiam do corpo vazio
> são afetados.

**Demais caminhos**, conforme `NOVA_WEB_DIR`:

| Situação | Resposta |
| :--- | :--- |
| Sem UI configurada (variável ausente ou pasta sem `index.html`) | `404` sem corpo, para qualquer método |
| `GET`/`HEAD` de arquivo existente | O arquivo |
| `GET`/`HEAD` de caminho inexistente fora de `/assets/` (deep link, por exemplo `/catalog/Vendas`) | `200` com o `index.html`. Quem resolve a rota é a SPA |
| `GET`/`HEAD` de `/assets/<inexistente>` | `404`. Nunca devolve HTML no lugar de um asset |
| Segmento do caminho que começa com `.`, inclusive codificado como `%2e` (por exemplo `/.env` ou `/a/%2Egit/config`) | `404` sem corpo |
| Método diferente de `GET`/`HEAD` | `405` com `Allow: GET, HEAD` |

- Não há listagem de diretório.
- O bloqueio de segmentos com `.` também bloqueia `/.well-known/...`, o que impede, por exemplo, validação ACME
  servida por este processo. Também quebra o deep link de pastas do catálogo cujo nome começa com `.`
  (`/catalog/.interno`). A navegação pela própria UI continua funcionando, mas um link direto ou um F5 nessa pasta
  devolve 404.
- Não há pré-compressão (gzip/brotli) dos arquivos estáticos. Comprima no proxy reverso, se necessário.

**Cabeçalhos em todas as respostas** (API, arquivos estáticos e erros 404/405). Valor que o handler já definiu
prevalece (`SetResponseHeaderLayer::if_not_present`).

| Cabeçalho | Valor |
| :--- | :--- |
| `X-Content-Type-Options` | `nosniff` |
| `Referrer-Policy` | `no-referrer` |
| `X-Frame-Options` | `DENY` |
| `Content-Security-Policy` | `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; frame-src blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'` |

A CSP não permite scripts ou estilos inline nem origens externas. Um front-end diferente do build de `web/` precisa
respeitá-la. `frame-src blob:` existe para o preview de PDF da UI. O efeito de `object-src 'none'` sobre o
visualizador de PDF embutido de cada navegador ainda não foi validado (ver riscos em
[ARCHITECTURE.md](ARCHITECTURE.md#riscos-residuais-e-limitações-conhecidas)).

**`Cache-Control`:**

| Resposta | Valor |
| :--- | :--- |
| `index.html` e rotas da UI (deep links), inclusive 404 de assets | `no-cache` (o navegador sempre revalida) |
| `/assets/*` com sucesso (200 ou 304) | `public, max-age=31536000, immutable` |
| API e health | `no-store`, salvo se o handler definir outro valor |

## Autenticação
- `POST /api/v1/auth/login` com `{ "username", "password" }` → `200 { access_token, token_type: "Bearer", expires_in }`.
  - `expires_in` é dado em **segundos** (`NOVA_JWT_TTL_MINUTES × 60`).
  - O `username` é comparado sem diferenciar maiúsculas e minúsculas, com espaços nas pontas removidos.
  - Usuário inexistente, inativo ou com senha errada recebe a mesma resposta: `401`.
  - Não há *refresh token*. Quando o token expira, é preciso fazer novo login.
- **Token de API** (automação, ex.: `nova-report-print`): `Authorization: Bearer nrt_...`. O token age como o usuário
  dono, com as permissões dele, recarregadas a cada requisição. Token revogado, expirado ou de usuário inativo → `401`.
  Ver "Tokens de API".
- `GET /api/v1/auth/me` (qualquer usuário autenticado) → `{ user, roles, permissions }`. `user` traz
  `id, username, display_name, email, is_active, created_at, updated_at, last_login_at`. O hash da senha nunca é
  serializado.

## Tokens de API
| Método | Rota | Permissão | Resposta / descrição |
| :--- | :--- | :--- | :--- |
| GET | `/api-tokens` | users.admin | `[{ id, name, user_id, username, prefix, created_by, created_at, expires_at, last_used_at, revoked_at }]`, ativos primeiro. Nunca devolve o valor |
| POST | `/api-tokens` | users.admin | `{ "name", "user_id", "expires_in_days"? }` → `201` com os mesmos campos mais `token` (`nrt_` + 43 caracteres). **O valor só aparece aqui.** `name` 1-100 caracteres; `expires_in_days` de 1 a 3650 (ausente = não expira); usuário inexistente ou inativo → 400 |
| DELETE | `/api-tokens/{id}` | users.admin | `204` (revoga; idempotente). Inexistente → 404 |

- Só o SHA-256 do token é gravado (`api_tokens.token_hash`, migração `0004`). `last_used_at` é atualizado no máximo
  uma vez por minuto.
- Recomendação: um usuário de serviço só com o papel `browser` (ler e executar relatórios).

## Catálogo e relatórios
| Método | Rota | Permissão | Resposta / descrição |
| :--- | :--- | :--- | :--- |
| GET | `/catalog?folder=/Vendas` | reports.read | `{ folder, folders: [..], reports: [..] }`: subpastas imediatas (criadas, mesmo vazias, e as que contêm relatórios) e relatórios da pasta, até 500, sem paginação. `folder` vazio = `/` |
| GET | `/folders` | reports.read | `["/Comercial", "/Comercial/Mensal", ...]`: todas as pastas, ordenadas, sem a raiz |
| POST | `/folders` | reports.write | `{ "path": "/Comercial/Mensal" }` → `201 { path }`. Cria a pasta e as ancestrais; ela continua existindo vazia. Já existe → 409; raiz → 400 |
| DELETE | `/folders?path=/Comercial` | reports.write | `204`. Só pasta vazia: com relatórios ou subpastas → 409; inexistente → 404 |
| POST | `/reports/move` | reports.write | `{ "ids": [uuid...], "folder": "/Destino" }` → `200 { folder, moved }`. Move de 1 a 500 relatórios numa transação (tudo ou nada); a pasta de destino é criada se não existir. Id inexistente → 404; nome já usado no destino → 409 |
| GET | `/reports?folder=&recursive=&q=&limit=&offset=` | reports.read | Lista de resumos. `recursive` (padrão `false`) inclui subpastas. `q` busca substring, sem diferenciar maiúsculas, em nome + descrição + pasta |
| POST | `/reports/analyze` | reports.write | `200 { warnings, data_sources: [plano], can_manage_data_sources }`. Valida o `.nrep` e compara as fontes com o cadastro, sem gravar nada |
| POST | `/reports` | reports.write | `201 { id, name, folder, version, warnings, data_sources }` |
| GET | `/reports/{id}` | reports.read | `{ id, name, folder, description, version, created_at, updated_at }` |
| PATCH | `/reports/{id}` | reports.write | `200 { id, name, folder, version, warnings, data_sources }` |
| DELETE | `/reports/{id}` | reports.write | `204`. Em cascata, apaga versões e assinaturas; no log de execuções, `report_id` vira `NULL` |
| GET | `/reports/{id}/content` | reports.read | `.nrep` atual. `Content-Type: application/json`, `Content-Disposition: attachment; filename="<nome>.nrep"` |
| GET | `/reports/{id}/parameters` | reports.read | Parâmetros declarados no `.nrep`, serializados como definidos no `nova-domain` (formato *a confirmar* no repositório `nova-report`) |
| GET | `/reports/{id}/data-sources` | reports.read | Fontes `connectionRef` do `.nrep` atual e como cada alias resolve (ver "Fontes de dados de um relatório") |
| PUT | `/reports/{id}/data-sources` | reports.write | Associa/remove a fonte de cada alias. Mesmo corpo do GET + `warnings` |
| POST | `/reports/{id}/data-sources/{alias}/test` | reports.write | Testa a conexão da fonte que o alias resolve hoje |
| GET | `/reports/{id}/versions` | reports.read | `[{ version, created_by, created_at }]`, da mais recente para a mais antiga |
| GET | `/reports/{id}/versions/{v}/content` | reports.read | `.nrep` da versão `v` (arquivo `<nome>_v<v>.nrep`) |
| POST | `/reports/{id}/render` | reports.execute | Binário (pdf, xlsx, csv ou typst). Ver abaixo |
| POST | `/reports/{id}/preview` | reports.execute | JSON com as páginas em SVG. Ver abaixo |
| POST | `/reports/{id}/parameters/{name}/values` | reports.execute | JSON com as opções do parâmetro. Ver abaixo |

**Pastas.** Pastas criadas ficam na tabela `folders` (migração `0003`); publicar ou mover um relatório (inclusive
via `PATCH /reports/{id}` com `folder`) grava a pasta de destino e as ancestrais. Por isso uma pasta não some quando o
último relatório sai dela: para removê-la, use `DELETE /folders`. Nomes de pasta têm até 100 caracteres por segmento.

**Publicação (`POST /reports`)**: `{ "name", "folder"?, "description"?, "content" }`
- `name`: de 1 a 200 caracteres, sem `/` e sem caracteres de controle. É único por pasta, sem diferenciar
  maiúsculas e minúsculas. Duplicado → 409.
- `folder`: o padrão é `/`. O valor é normalizado: `Vendas//Mensal/` vira `/Vendas/Mensal`. Segmentos `.`/`..`,
  caracteres de controle ou mais de 400 caracteres → 400.
- `content`: o `.nrep` como objeto JSON ou como string. Outro tipo → 400.
- O `.nrep` passa pela validação do domínio e pela política do servidor. Se houver qualquer `issue` com
  `severity: error`, a resposta é 422 `invalid_report`. Os avisos voltam em `warnings`. Imagens `file`/`url` que o servidor não conseguir resolver (ausentes, fora da política, download falho) geram aviso `code: image_unavailable` em `analyze`, criação e atualização, sem bloquear. Fontes (`fontFamily`) que não existem no servidor geram aviso `code: font_unavailable` nos mesmos pontos e também em `warnings` do preview.

**Fontes de dados na publicação** (`POST /reports` e `PATCH /reports/{id}` com `content`): campo opcional
`"data_sources": { "<alias>": "overwrite" | "keep" }`. Vale só para fontes com `connectionRef`; fontes inline não
são cadastradas.

| Situação da fonte | Com `datasources.write` | Sem `datasources.write` |
| :--- | :--- | :--- |
| Não cadastrada | Criada como **esboço**: alias, provider e `options` do `.nrep`, sem senha. Aviso pedindo para completar | Não criada. Aviso; a execução falhará até um admin cadastrar |
| Cadastrada, nada difere | Nada muda | Nada muda |
| Cadastrada e difere, sem decisão | **409 `data_source_conflict`**, nada é gravado | Mantida, com aviso |
| `overwrite` | **Mescla**: só os campos preenchidos no `.nrep` substituem os atuais. Se `provider`, `host`, `port`, `username` ou `path` mudarem, a senha é **apagada** (aviso) | 403 |
| `keep` | Mantida. Aviso se o provider for diferente | Mantida |

- O `.nrep` do designer só traz alias e provider (às vezes `options`): o esboço precisa ser completado em
  Fontes de dados antes de o relatório executar. Opções com nome de segredo (`password`, `pwd`, `secret`, `token`,
  `connectionString`, `apiKey`) são ignoradas. Mesmo alias declarado com providers diferentes → 400.
- Item do plano (`/reports/analyze` e `conflicts`): `{ name, provider, status: "missing"|"unchanged"|"conflict",
  changes: ["host", "options.x"...], clears_secret, has_secret, current, proposed }`. `current`/`proposed` são
  perfis sem segredo.
- As decisões são tomadas antes de gravar o relatório; as fontes são gravadas depois que o relatório foi salvo.
  Falha ao gravar uma fonte não desfaz o relatório: volta como aviso. Resultado por fonte em
  `data_sources: [{ name, action: "create"|"overwrite"|"keep"|"unchanged"|"skip"|"failed", secret_cleared, needs_configuration }]`.

**Atualização (`PATCH /reports/{id}`)**: `{ name?, folder?, description?, content?, expected_version?, data_sources? }`
- Só um `content` novo incrementa `version` e cria uma entrada no histórico. Alterar apenas metadados não gera versão.
- Com `expected_version`, se a versão atual for outra, a resposta é 409 com a versão atual na mensagem
  (concorrência otimista).

**Execução (`POST /reports/{id}/render`)**: `{ "format"?: "pdf"|"xlsx"|"csv"|"typst", "parameters"?: {...} }`
- `format`: o padrão é `pdf`, sem diferenciar maiúsculas e minúsculas. Outro valor → 400. `typst` (alias `typ`)
  devolve o código Typst intermediário, `Content-Type: text/plain; charset=utf-8`, extensão `.typ`. Só vale aqui:
  assinaturas continuam aceitando apenas `pdf`, `xlsx` e `csv`.
- `parameters`: objeto JSON ou `null`. Outro tipo → 400.
- `page` (opcional): `{ "paperSize"?: "A3"|"A4"|"A5"|"Letter"|"Legal", "orientation"?: "portrait"|"landscape" }`.
  Substitui o papel/orientação do `.nrep` só nesta execução; o layout é refeito no novo tamanho. Campo desconhecido,
  valor inválido ou `Custom` → 400.
- Resposta `200` com o binário. `Content-Type` correspondente ao formato (`application/pdf`,
  `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet` ou `text/csv; charset=utf-8`).
  `Content-Disposition: attachment; filename="<nome>_<AAAAMMDD_HHMMSS>.<ext>"` (horário UTC). Header `X-Execution-Id`.
- A política é reaplicada a cada execução. Fonte `connectionRef` que não está cadastrada → 422 `render_failed`.

**Pré-visualização (`POST /reports/{id}/preview`)**: `{ "parameters"?: {...} }`. Mesmo caminho da execução
(política, fontes, semáforo e timeout), mas devolve as páginas em SVG, como o PreviewPane do designer.
```json
{
  "pageCount": 2,
  "pagesSvg": ["<svg ...>...</svg>", "<svg ...>...</svg>"],
  "pageWidthMm": 210.0,
  "pageHeightMm": 297.0,
  "renderTimeMs": 184,
  "stats": { "...": "RenderStats do engine, camelCase" },
  "warnings": [],
  "executionId": "0b0f...-uuid"
}
```
- O engine limita a pré-visualização às primeiras páginas e avisa em `warnings`. Dados sempre atualizados.
- `warnings` também traz os avisos de imagens indisponíveis no servidor (`imagem do elemento 'img_1' indisponível no servidor (arquivo não encontrado: pslogo.jpg); incorpore a imagem no designer (tipo Incorporada) antes de publicar`): a imagem é trocada por um marcador SVG e a execução não falha. Só o nome do arquivo (ou o host da URL) é citado.
- Registrado em `execution_logs` com `format = "svg"` e `byte_count` = soma dos tamanhos dos SVGs.
- Erros como na execução: 401, 403, 404 (relatório), 422 `invalid_report` / `render_failed`, 503 `busy`, 504 `timeout`.
- Os SVGs não devem ser injetados no DOM (`innerHTML`); exiba via `<img src="blob:...">`.

**Valores de parâmetro (`POST /reports/{id}/parameters/{name}/values`)**: `{ "parameters"?: {...}, "limit"?: n }`.
Executa a query de `availableValues` na fonte (filtros em cascata). `limit`: padrão 1000, máximo 1000 (valores
acima são reduzidos; mínimo 1).
```json
{ "values": [{ "value": 1, "label": "Sul" }], "truncated": false, "waitingFor": [] }
```
- `waitingFor`: rótulos dos parâmetros de `dependsOn` ainda sem valor em `parameters`; nesse caso `values` vem
  vazio e o banco não é consultado.
- `truncated`: a query devolveu mais linhas que `limit`.
- Parâmetro inexistente ou sem `availableValues` → 400 `bad_request`. Falha na consulta/coluna inexistente →
  422 `render_failed`. Também 401, 403, 404, 503 `busy`, 504 `timeout`.
- Usa o semáforo de execução. Não grava `execution_logs`; apenas log da aplicação (sem valores de parâmetros).

## Fontes de dados
| Método | Rota | Permissão | Resposta |
| :--- | :--- | :--- | :--- |
| GET | `/data-sources` | datasources.read | Lista completa, ordenada por nome, sem paginação |
| GET | `/data-sources/{id}` | datasources.read | Objeto |
| POST | `/data-sources` | datasources.write | `201` + objeto |
| PATCH | `/data-sources/{id}` | datasources.write | `200` + objeto |
| DELETE | `/data-sources/{id}` | datasources.write | `204`; `409 conflict` se houver relatórios associados |
| POST | `/data-sources/{id}/test` | datasources.read | Testa a fonte salva (segredo decifrado no servidor) |
| POST | `/data-sources/test` | datasources.write | Testa valores do formulário antes de salvar |

Objeto retornado: `{ id, name, provider, description, profile, has_secret, needs_configuration, created_at, updated_at }`.
`needs_configuration` = perfil sem `host`, `path` nem `connectionString` (por exemplo, esboço criado na publicação).

Criação:
```json
{
  "name": "ERP_PROD",
  "description": "ERP produção (somente leitura)",
  "profile": { "provider": "postgres", "host": "erp-db", "port": 5432, "database": "erp", "username": "relatorios", "useTls": true },
  "secret": "senha"
}
```
- `name` é o alias usado em `connectionRef` no `.nrep`, com as mesmas regras de nome dos relatórios. É único
  (duplicado → 409) e **imutável**: o `PATCH` não tem campo `name`.
- `profile` segue o `ConnectionProfile` do nova-report, em camelCase. Campos aceitos: `alias, provider, host, port,
  database, username, path, connectionString, useTls, options`. O `alias` informado é sempre substituído por `name`.
  Campo desconhecido (por exemplo `password` ou `connection_string`) → 400.
- `connectionString` com `Password=`/`PWD=` literal → 400. Use o marcador `{PASSWORD}` e informe a senha em `secret`.
- `secret` é somente escrita e fica cifrado com AES-256-GCM. As respostas trazem apenas `has_secret`. String vazia
  equivale a não informar.
- `PATCH` aceita `{ description?, profile?, secret?, clear_secret? }`. Sem `secret`, o segredo atual é mantido.
  Com `secret`, ele é substituído. Para remover, envie `"clear_secret": true` sem `secret`.
- Excluir uma fonte **associada** a relatórios (ver abaixo) → `409 conflict` com `"fonte em uso por N relatório(s)"`
  (FK `ON DELETE RESTRICT`). Remova as associações antes. Fontes usadas apenas por **nome** (sem associação) podem ser
  excluídas; as execuções desses relatórios passam a falhar com 422 `render_failed`.

### Teste de conexão

Resposta `200` (inclusive quando a conexão falha: falha de conexão não é erro HTTP):
```json
{ "ok": true,  "elapsed_ms": 123, "message": "Conexão bem-sucedida", "detail": 118 }
{ "ok": false, "elapsed_ms": 30000, "message": "Tempo limite excedido (30 s)" }
```
- `detail` (só com `ok: true`): latência do round-trip em ms medida pelo driver (`SELECT 1`/leitura do arquivo);
  `elapsed_ms` é o tempo total medido pelo servidor. `message` na falha é a mensagem do engine.
- Usa o semáforo de execução (sem vaga em 30 s → 503 `busy`) e timeout = o menor entre 30 s e
  `NOVA_RENDER_TIMEOUT_SECS`. Não grava `execution_logs`; log da aplicação com `actor`, sem segredos.
- Providers de arquivo (`sqlite`, `csv`, `json`) aceitam o **caminho completo** de qualquer arquivo que o processo
  consiga ler, local ou pasta de rede montada/UNC (ex.: `/Users/carlos/projetos/reports/datasources/vendas.db`,
  `\\srv\relatorios\vendas.db`), sem depender de `NOVA_LOCAL_RESOURCE_ROOTS`. Caminho vazio, relativo ou URI →
  `ok: false` sem abrir o arquivo; inexistente ou pasta → `ok: false`. `database` e `connectionString` são ignorados
  nesses providers.
- `POST /data-sources/{id}/test`: 404 se a fonte não existe.
- `POST /data-sources/test` — corpo: `{ "id"?: uuid, "name"?: string, "profile": {...}, "secret"?: string }`.
  `profile` é validado como na criação (400 se inválido). `name` (padrão: o nome salvo, ou `"teste"`) só define o alias.
  **Senha:** `secret` informado sempre vale. Se vier vazio e houver `id`, a senha salva só é reaproveitada se
  `provider`, `host`, `port`, `username`, `path` e `connectionString` forem iguais aos salvos (espaços e vazio = ausente);
  caso contrário o teste roda sem senha e `message` termina com "A senha salva não foi usada porque o destino da
  conexão mudou; informe a senha para testar." O segredo nunca é devolvido. `id` inexistente → 404.

## Fontes de dados de um relatório

Cada alias `connectionRef` do `.nrep` é resolvido, na execução (preview, render, valores de parâmetro e assinaturas),
assim: **1.** fonte associada ao alias naquele relatório (`profile.alias` é forçado ao alias do `.nrep`);
**2.** senão, a fonte cadastrada com o mesmo **nome**. Sem nenhuma → 422 `render_failed`:
`"fonte de dados '<alias>' não cadastrada nem associada no servidor"`. As associações valem para qualquer versão do
`.nrep`: aliases que deixam de existir são ignorados no GET e na execução.

**GET `/reports/{id}/data-sources`** (reports.read) → 200:
```json
{ "items": [ { "alias": "Producao", "provider": "mssql",
    "binding":  { "id": "uuid", "name": "ERP_PROD", "provider": "mssql", "needs_configuration": false },
    "resolved": { "id": "uuid", "name": "ERP_PROD", "provider": "mssql", "needs_configuration": false },
    "resolved_by": "binding" } ],
  "candidates": [ { "id": "uuid", "name": "ERP_PROD", "provider": "mssql", "description": "", "needs_configuration": false } ] }
```
- `items`: só aliases do `.nrep` atual; `provider` é o declarado no `.nrep`. `binding` = associação gravada (ou `null`);
  `resolved` = fonte efetiva (ou `null`); `resolved_by` = `"binding"`, `"name"` ou `null`.
- `candidates`: todas as fontes cadastradas (sem perfil nem segredo) **só** para quem tem `reports.write`; senão `null`.
- 404 se o relatório não existe.

**PUT `/reports/{id}/data-sources`** (reports.write) — corpo `{ "bindings": { "<alias>": "<uuid>" | null } }`.
`null` remove a associação (volta a resolver por nome). Resposta: o mesmo corpo do GET + `"warnings": [string]`.
- 400: alias que não é `connectionRef` do `.nrep` atual; UUID inválido; fonte inexistente. Nada é gravado (transacional).
- Provider diferente do declarado é **permitido** e gera aviso em `warnings`; o mesmo vale para fonte ainda sem destino
  configurado (esboço).

**POST `/reports/{id}/data-sources/{alias}/test`** (reports.write): testa a fonte que o alias resolve hoje (associação
ou nome). Alias fora do `.nrep` atual → 404. Alias sem fonte → `200 { "ok": false, "elapsed_ms": 0, "message": "fonte de dados '<alias>' não cadastrada nem associada no servidor" }`.

## Assinaturas
| Método | Rota | Permissão |
| :--- | :--- | :--- |
| GET | `/subscriptions?limit=&offset=` | subscriptions.own. Quem tem `subscriptions.admin` vê todas; os demais, só as próprias |
| POST | `/subscriptions` | subscriptions.own + reports.execute → `201` |
| GET | `/subscriptions/{id}` | subscriptions.own e (dono ou subscriptions.admin) |
| PUT | `/subscriptions/{id}` | subscriptions.own e (dono ou subscriptions.admin). Substituição completa → `200` |
| DELETE | `/subscriptions/{id}` | subscriptions.own e (dono ou subscriptions.admin) → `204` |

Corpo (POST e PUT):
```json
{
  "report_id": "…",
  "description": "opcional",
  "cron_expression": "0 8 * * 1-5",
  "timezone": "America/Sao_Paulo",
  "format": "pdf",
  "parameters": { "data_inicio": "2026-01-01" },
  "delivery_kind": "email",
  "delivery_config": { "to": ["diretoria@empresa.com"], "subject": "Vendas diárias" },
  "enabled": true
}
```
| Campo | Obrigatório | Padrão | Regras |
| :--- | :--- | :--- | :--- |
| `report_id` | sim | — | O relatório precisa existir (404). No `PUT`, não pode mudar → 400 |
| `description` | não | `""` | — |
| `cron_expression` | sim | — | Cron Unix de 5 campos (`min hora dia mês dia-da-semana`). No dia da semana, 0 e 7 = domingo e 1 = segunda; nomes como `MON-FRI` também valem. Precisa ter ocorrência futura |
| `timezone` | não | `America/Sao_Paulo` | Nome IANA. Fuso inválido → 400 |
| `format` | não | `pdf` | `pdf`, `xlsx` ou `csv` |
| `parameters` | não | `{}` | Objeto JSON. Por padrão, os valores **não** são gravados no log (ver `NOVA_LOG_PARAMETERS`) |
| `delivery_kind` | sim | — | `file` ou `email` |
| `delivery_config` | conforme o tipo | `{}` | Campos desconhecidos → 400 |
| `enabled` | não | `true` | — |

- **Arquivo:** `{ "path": "financeiro/mensal" }`, relativo a `NOVA_DELIVERY_DIR`. Não aceita `..`, raiz absoluta nem
  prefixo de unidade. Se `NOVA_DELIVERY_DIR` não estiver configurado, a criação retorna 400. O arquivo é gravado como
  `<nome>_<AAAAMMDD_HHMMSS>.<ext>`, com escrita atômica (temporário + rename).
- **E-mail:** `{ "to": [...], "subject"?: "..." }`, com 1 a 50 destinatários válidos. Se `NOVA_SMTP_ALLOWED_DOMAINS`
  estiver definida, só aceita esses domínios. Sem SMTP configurado (`NOVA_SMTP_HOST`), a criação retorna 400.
  O assunto padrão é `Relatório: <nome>`.
- A resposta é o objeto completo da assinatura, incluindo `owner_id`, `next_run_at`, `last_run_at`, `last_status`
  (`succeeded`/`failed`) e `last_error`.
- A assinatura executa com a identidade do dono. Se ele for desativado ou perder `reports.execute`, a entrega falha
  e o motivo fica em `last_error`. Se o dono for excluído, suas assinaturas são apagadas em cascata.
- Se uma expressão cron gravada se tornar inválida ou não tiver mais ocorrências, o agendador desativa a assinatura
  (`enabled = false`).

## Usuários e papéis
| Método | Rota | Permissão | Resposta |
| :--- | :--- | :--- | :--- |
| GET | `/users?limit=&offset=` | users.admin | Lista de usuários com `roles` |
| POST | `/users` | users.admin | `201` + usuário com `roles` |
| GET | `/users/{id}` | users.admin ou o próprio | Usuário com `roles` |
| PATCH | `/users/{id}` | users.admin. O próprio usuário pode alterar só `display_name`, `email` e `password` | Usuário com `roles` |
| DELETE | `/users/{id}` | users.admin | `204` |
| GET | `/roles` | users.admin | `[{ id, name, description, permissions }]` |

- Criação: `{ "username", "password", "display_name"?, "email"?, "roles"?: ["browser"] }`. O papel padrão é
  `browser`. `username` tem de 1 a 100 caracteres, sem espaços nem caracteres de controle, e é único sem diferenciar
  maiúsculas e minúsculas (duplicado → 409). Papel inexistente → 400.
- `PATCH`: `{ display_name?, email?, is_active?, password?, roles? }`. `"email": null` limpa o e-mail. `roles`
  substitui todos os papéis. Um não-admin que tente alterar `roles` ou `is_active`, ou alterar outro usuário,
  recebe 403.
- Remover o papel `admin` do último admin ativo, desativá-lo ou excluí-lo → 409. Excluir o próprio usuário → 409.
- Política de senha: validada por `auth::password::validate_policy`. A regra "mínimo de 10 caracteres" está
  *a confirmar*, porque o arquivo não pôde ser lido nesta revisão. Senha fora da política → 400.
- Trocar a senha **não** invalida tokens já emitidos: eles continuam válidos até expirar (não há revogação).

**Papéis e permissões** (seed em `migrations/0001_initial_schema.sql`):

| Permissão | admin | publisher | browser |
| :--- | :---: | :---: | :---: |
| `reports.read` | ✓ | ✓ | ✓ |
| `reports.execute` | ✓ | ✓ | ✓ |
| `reports.write` | ✓ | ✓ | |
| `datasources.read` | ✓ | ✓ | |
| `datasources.write` | ✓ | | |
| `subscriptions.own` | ✓ | ✓ | ✓ |
| `subscriptions.admin` | ✓ | | |
| `executions.read_all` | ✓ | | |
| `users.admin` | ✓ | | |

As permissões efetivas são a união das permissões de todos os papéis do usuário.

## Execuções
- `GET /executions?report_id=&user_id=&status=&limit=&offset=` (qualquer usuário autenticado).
  - Sem `executions.read_all`, o usuário vê só as próprias execuções. Informar o `user_id` de outro usuário → 403.
  - `status`: `running`, `succeeded` ou `failed`. Outro valor → 400.
  - Ordem: `started_at` decrescente.
  - Itens: `{ id, report_id, report_version, report_name, user_id, subscription_id, source: "api"|"subscription",
    format, parameters, status, error, byte_count, duration_ms, started_at, finished_at }`. `parameters` é `null`,
    a menos que `NOVA_LOG_PARAMETERS=true`.
