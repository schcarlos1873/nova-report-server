# Arquitetura — NovaReport Server

Servidor de relatórios inspirado no SSRS: catálogo de `.nrep` publicados, fontes de dados
compartilhadas com credenciais cifradas, execução sob demanda pelo `nova-engine`, assinaturas
agendadas (cron) com entrega por arquivo ou e-mail, RBAC e log de execuções. Inclui uma aplicação web (SPA)
opcional, servida pelo próprio servidor na mesma origem da API.

## Visão geral

```
   Navegador: SPA web/ (React)        outros clientes (designer, scripts)
        │  GET /, /assets/*                     │
        │  fetch /api/v1 (Bearer)               │
        └──────────────┬────────────────────────┘
                       │ HTTP (mesma origem)
          ┌────────────▼─────────────┐  fallback: /api,/health → 404 JSON;
          │  api/ (axum)             │  demais → arquivos de NOVA_WEB_DIR
          │  + cabeçalhos/CSP/cache  │  (index.html para deep links)
          └───────┬──────────────────┘
                  │                 AuthUser (JWT → usuário + permissões, por requisição)
                  │────────────────────────────────────────┐
                  │                                         ▼
   ┌──────────────▼──────────────┐                 ┌──────────────┐
   │ execution.rs (caso de uso)  │◄── scheduler/ ──│   auth/      │
   │ carrega .nrep, política,    │    (cron, SKIP  │ Argon2id,JWT │
   │ decifra fontes, log         │     LOCKED,     └──────────────┘
   └──────┬───────────────┬──────┘     entrega)
          │               │
   ┌──────▼──────┐  ┌─────▼──────────────────────────────┐
   │ storage/    │  │ engine/ (ponte nova-report)        │
   │ SQLx + PG   │  │ ConnectionResolver em memória,     │
   │ repositórios│  │ RenderService::export em           │
   └──────┬──────┘  │ spawn_blocking + semáforo/timeout  │
          │         └────────────────────────────────────┘
   PostgreSQL                 nova-domain / nova-application /
                              nova-engine / nova-connectors / nova-extensions
                              (path deps de ../nova-report)
```

## Módulos e donos (CONTRACTS.md)

> A atribuição de agentes abaixo vem de `.claude/team/CONTRACTS.md`, que não pôde ser relido nesta revisão
> (arquivo protegido): *a confirmar*. Os caminhos dos módulos foram conferidos no código.

| Módulo | Camada / agente | Responsabilidade |
| :--- | :--- | :--- |
| `src/api/` | `nova-server-api` | Rotas REST, validação de entrada, códigos HTTP. Também o fallback que serve a aplicação web, os cabeçalhos de segurança e o `Cache-Control` |
| `src/storage/`, `migrations/` | `nova-server-storage` | Schema, migrações (SQLx), repositórios |
| `src/engine/`, `src/execution.rs` | `nova-server-engine` | Integração com o `nova-engine`, política de `.nrep` |
| `src/auth/`, `src/crypto.rs` | `nova-server-auth` | JWT, Argon2id, RBAC, cifragem de credenciais |
| `src/scheduler/` | `nova-server-engine` | Agendamento cron e entrega |
| `src/config.rs`, `src/state.rs`, `src/error.rs`, `src/main.rs`, `src/lib.rs` | — | Configuração (inclusive `NOVA_WEB_DIR`), estado compartilhado, erro HTTP, inicialização e bootstrap do admin |
| `web/` | orquestrador (não há agente de frontend) | Aplicação web SPA: React 19 + Vite 8 + TypeScript. Ver [../web/README.md](../web/README.md) |
| `tests/` | `nova-server-qa` | Testes unitários (no código) e E2E (`tests/e2e.sh`) |

## Decisões (ADR resumido)

| Decisão | Alternativa | Motivo |
| :--- | :--- | :--- |
| **SQLx** (consultas em runtime) | Diesel (citado no plano) | `nova-connectors` já usa `sqlx 0.8`: um só stack de banco. Runtime-checked para o build não depender de banco/`.sqlx`. |
| **Só REST** nesta versão | REST + gRPC | Nenhum consumidor gRPC definido; duas interfaces dobram contrato, testes e manutenção. |
| **Um crate** com módulos | Workspace multi-crate | Menor complexidade agora; os módulos já seguem as fronteiras das camadas e podem virar crates se houver reuso. |
| **Engine via path dependency** | Invocar a CLI `nova-report` | Sem custo de processo por execução, erros tipados, mesma composição da CLI. Custo: acoplamento de versão ao repo irmão. |
| **Perfis/cofre em memória por execução** | Implementar as portas sobre o PG | As portas do domínio são síncronas; consultar o banco nelas bloquearia o runtime async. |
| **`RenderService` novo por execução** | Instância compartilhada | O serviço tem cache interno de dados; compartilhar poderia vazar dados entre usuários/parâmetros. |
| **Render em `spawn_blocking`** | No runtime async | Typst/Polars são CPU-bound; não pode travar o reator HTTP. |
| **Permissões recarregadas por requisição** | Permissões dentro do JWT | Desativar usuário/trocar papel tem efeito imediato (1 consulta extra por requisição). |
| **Agendador at-most-once** | at-least-once com retry | Evita entregas duplicadas (e-mail repetido). Uma ocorrência pode se perder se o processo cair no meio. |
| **SPA (React + Vite) servida pelo axum**, na mesma origem, opcional via `NOVA_WEB_DIR` | (a) HTML renderizado no servidor; (b) SPA com deploy separado (CDN ou outro host) | Mesmo stack do designer desktop. A mesma origem dispensa CORS e uma CSP restritiva (`connect-src 'self'`) e mantém um único artefato de deploy. (a) exigiria templates e sessão por cookie no Rust, duplicando a lógica de UI. (b) exigiria CORS, que hoje não existe (risco 13), e mais um componente para operar. Custo: o processo também serve estáticos, sem pré-compressão, e o build passa a depender de Node. |
| **Token em memória + `sessionStorage` da aba** | Cookie `HttpOnly` + `SameSite` | A API só aceita `Authorization: Bearer`. Cookie exigiria mudar a autenticação do servidor e acrescentar proteção CSRF. `sessionStorage` sobrevive a F5 só na mesma aba e não persiste entre abas nem após fechar o navegador, ao contrário de `localStorage`. Custo: um XSS na origem consegue ler o token (risco 19). Rever se o servidor ganhar sessão por cookie ou revogação de token. |

## Fluxo de execução

1. `execution::execute` carrega o relatório e registra a execução como `running` em `execution_logs`.
2. O `.nrep` é reavaliado (validação do domínio + política). Cada alias `connectionRef` é resolvido pela
   **associação** do relatório (`report_data_source_bindings`: relatório + alias → fonte cadastrada) e, sem ela, pelo
   **nome** da fonte. As fontes saem do banco em até duas consultas (por id e por nome), os segredos são decifrados e
   `profile.alias` é fixado no alias do `.nrep`. Sem fonte: 422 "não cadastrada nem associada".
3. O `ReportExecutor` espera até **30 s** por uma vaga no semáforo (`NOVA_MAX_CONCURRENT_RENDERS`). Se não
   conseguir, responde 503 `busy`. Com a vaga, roda `RenderService::export` em `spawn_blocking`, limitado por
   `NOVA_RENDER_TIMEOUT_SECS` (504).
4. O fim da execução é gravado com status, erro, tamanho e duração. A vaga do semáforo só é liberada quando a
   thread de renderização termina de fato.

O agendador usa o mesmo caso de uso. Cada assinatura vencida roda em sua própria tarefa, com limite externo de
`NOVA_RENDER_TIMEOUT_SECS + 60 s`, em lotes de até 10 por ciclo.

## Segurança

**Política de `.nrep` no servidor** (`src/engine/policy.rs`). O engine foi feito para desktop e confia no arquivo. No servidor o `.nrep` vem de terceiros e roda com os privilégios do processo. Por padrão:

- `connectionStringRef` é **proibido**: o engine leria qualquer variável de ambiente, inclusive `NOVA_MASTER_KEY` e `DATABASE_URL`.
- **Toda fonte do relatório é associada**, qualquer que seja o banco: fonte sem `connectionRef` (inline com `options`, ou `connectionStringRef`) passa a usar o próprio `id` como `connectionRef` ao ser lida (`policy::require_managed_sources`; o `.nrep` publicado não muda). Ela aparece em "Fontes de dados" do relatório, pode ser associada a qualquer fonte cadastrada e, na publicação com `datasources.write`, vira um esboço com as `options` do `.nrep` (ex.: `path` do SQLite). Na execução, fontes de arquivo exigem caminho completo de um arquivo existente. `connectionStringRef` nunca lê variável de ambiente no servidor.
- Imagens `file` (e elementos imagem com caminho literal) seguem a mesma allowlist de pastas. Imagens `url` só de hosts em `NOVA_IMAGE_URL_ALLOWED_HOSTS` (`https` por padrão). Sem configuração, só `embedded` e `database`. **Imagem que não puder ser obtida (arquivo ausente, fora da política, URL bloqueada/falha, acima do limite, formato não reconhecido) NÃO bloqueia nem derruba a execução**: é trocada por um marcador SVG neutro (retângulo cinza tracejado com "×") e gera um aviso que cita só o nome do arquivo ou o host. Fontes de dados de arquivo continuam sendo erro.
- `ATTACH` em consultas SQLite é recusado (abriria outro arquivo fora das pastas permitidas), inclusive em fontes gerenciadas.
- A política é reaplicada **a cada execução**, não só na publicação.

Na publicação a checagem é léxica (sem I/O): caminho com `..`, URI (`file:`) ou absoluto fora das pastas é recusado. Na execução (`src/engine/resources.rs`):

- o caminho é canonicalizado (segue links simbólicos/junções) e conferido de novo contra as pastas canônicas; relativo é procurado em cada pasta, na ordem configurada. O engine recebe o caminho absoluto;
- imagens `file` e `url` são lidas/baixadas **pelo servidor**, com limite `NOVA_IMAGE_MAX_BYTES`, tipo conferido pelos bytes (png, jpg, gif, webp, bmp, svg) e entregues ao engine como `data:` URI. O download do `nova-application` (sem limite e sem allowlist) nunca é acionado;
- a falha de uma imagem vira marcador + aviso: `warnings` do `POST /reports/{id}/preview` (somado aos do engine), `warnings` de `/reports/analyze`, publicação e atualização (leitura/download reais para confirmar; não bloqueia) e `tracing::warn` nas execuções PDF/XLSX/CSV/Typst. Com `NOVA_ALLOW_UNMANAGED_RESOURCES=true` nada disso se aplica (o engine lê por conta própria);
- o download segue até 5 redirecionamentos, e **cada destino** precisa estar na allowlist. Tempo limite de 20 s. Mensagens de erro citam só o host (a URL pode ter token).

Compartilhamentos de outros servidores (SMB/NFS) entram como pasta montada no SO (`/mnt/...`) ou caminho UNC no Windows (`\\servidor\share`), declarados em `NOVA_LOCAL_RESOURCE_ROOTS`. A conta do serviço precisa de leitura; recomenda-se montar **somente leitura**.

`NOVA_ALLOW_UNMANAGED_RESOURCES=true` desliga a política inteira. Use apenas em ambiente isolado.

**Credenciais.** AES-256-GCM com nonce aleatório de 96 bits e AAD = id da fonte. A chave fica fora do banco (`NOVA_MASTER_KEY`). O segredo é somente escrita na API. Campos desconhecidos no `profile` são rejeitados, e senha literal em `connectionString` também.

**Autenticação.** Argon2id em `spawn_blocking`. Mesma resposta (401) para usuário inexistente, inativo ou senha errada. Para usuário inexistente é feita uma verificação "dummy", que equaliza o tempo de resposta. A implementação está em `src/auth/password.rs`, que não pôde ser relido nesta revisão: *a confirmar*. JWT HS256 com `iss = nova-report-server` validado, tolerância de 30 s no `exp` e TTL configurável.

**RBAC.** Papéis `admin`, `publisher` e `browser`, com permissões em `roles.permissions` (matriz em [API.md](API.md#usuários-e-papéis)). Não é possível remover o papel, desativar nem excluir o último admin ativo, e nenhum usuário pode excluir a si mesmo. A aplicação web esconde menus e ações conforme as permissões, mas isso é só usabilidade: a autorização acontece no servidor, a cada requisição.

**Aplicação web.** Todas as respostas levam `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY` e uma CSP restritiva (`script-src 'self'`, `connect-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'` e `frame-src blob:` para o preview de PDF). Segmentos de URL iniciados por `.` não são servidos e não há listagem de diretório. Valores completos e regras de roteamento estão em [API.md](API.md#aplicação-web-e-roteamento).

**Entrega.** Caminho de arquivo relativo, sem `..`, com escrita atômica. E-mail com até 50 destinatários e allowlist opcional de domínios (`NOVA_SMTP_ALLOWED_DOMAINS`).

**LGPD.** Valores de parâmetros **não** são gravados no log de execução por padrão (`NOVA_LOG_PARAMETERS`). Outros dados pessoais tratados: `username`, `display_name` e `email` dos usuários; `user_id` em `execution_logs`; o `username` digitado em tentativas de login malsucedidas, registrado no log de aplicação; e os destinatários de e-mail em `delivery_config`. As respostas da API saem com `Cache-Control: no-store` por padrão, para não deixar dados de relatório em cache do navegador ou de proxies intermediários.

### Riscos residuais e limitações conhecidas

Riscos de segurança:

1. Sem *rate limiting* no login: força bruta só é contida pelo custo do Argon2. Mitigar no proxy ou WAF.
2. Sem revogação de JWT antes de expirar e sem *refresh token*. Desativar o usuário bloqueia na hora, mas logout não invalida o token. **Trocar a senha também não invalida** tokens já emitidos.
3. Sem ACL por pasta ou relatório: quem tem `reports.read` vê todo o catálogo. O equivalente aos *item-level roles* do SSRS fica para depois.
4. Timeout de renderização devolve 504, mas a thread do engine não é cancelável e continua até terminar. O semáforo segue ocupado, o que limita o dano. O botão de cancelar da aplicação web só interrompe a espera no navegador.
5. Fontes cadastradas com `path` (SQLite/CSV) leem arquivos do servidor por design. Quem tem `datasources.write` é tão confiável quanto um administrador do host. Por isso fontes **cadastradas** aceitam qualquer caminho completo (local ou de rede), sem `NOVA_LOCAL_RESOURCE_ROOTS`; o teste de conexão só exige caminho absoluto de um arquivo existente. A variável continua valendo apenas para arquivos citados **dentro do `.nrep`** (fontes inline e imagens `file`), que vêm de qualquer publicador.
5a. `reports.write` pode associar o relatório a **qualquer** fonte cadastrada e executá-lo contra ela (como no SSRS). Não há ACL por fonte. Testar conexão de uma fonte de rede também é uma sonda de rede a partir do servidor (inclusive `rest`, cujo `path` é URL) para quem tem `datasources.write`; a senha salva só é usada se o destino não mudou (`POST /data-sources/test`).
6. Scripts Rhai do `.nrep` executam no servidor. Confia-se na sandbox do `nova-engine`, que não foi auditada aqui.
7. Rotação da `NOVA_MASTER_KEY` não está implementada (requer decifrar e recifrar todas as fontes).
8. O servidor fala apenas HTTP, sem TLS (`axum::serve` sobre `TcpListener`). Em produção, use um proxy reverso com TLS.

Limitações operacionais evidenciadas no código:

9. **Encerramento gracioso só com Ctrl+C (SIGINT).** `main.rs` aguarda apenas `tokio::signal::ctrl_c()`. Um `SIGTERM`, que é o sinal padrão de `docker stop` e do Kubernetes, não passa pelo shutdown gracioso: execuções em andamento são interrompidas e ficam `running` no log.
10. **Execuções órfãs só são limpas no start, e apenas as com mais de 1 h.** Uma execução interrompida há menos de 1 h continua `running` até o próximo reinício que ocorra depois desse prazo.
11. **Sem catch-up do agendador.** Ocorrências que venceram com o servidor parado não são reexecutadas em lote. No primeiro ciclo após a volta, roda uma ocorrência por assinatura vencida, e `next_run_at` é recalculado a partir de "agora".
12. **Limite de concorrência por instância.** O semáforo de renderização é local ao processo. Com N instâncias, o total é N × `NOVA_MAX_CONCURRENT_RENDERS`.
13. **Sem CORS.** A feature `cors` do `tower-http` está no `Cargo.toml`, mas nenhuma `CorsLayer` é aplicada no router. **Para a aplicação web oficial isso deixou de ser problema:** ela é servida na mesma origem (`NOVA_WEB_DIR`) ou, no desenvolvimento, pelo proxy do Vite. Continua valendo para um front-end hospedado em outra origem, que será bloqueado pelo navegador, salvo se o proxy reverso unificar a origem.
14. **Sem retenção do log de execuções.** Nada no código apaga registros de `execution_logs`. O crescimento é ilimitado e o expurgo, se necessário para LGPD ou custo, precisa ser feito externamente.
15. **Erros de extração do axum fora do envelope JSON.** JSON malformado, UUID inválido na rota e corpo acima do limite recebem a resposta padrão do axum, não `{ error, message }`. Rotas inexistentes sob `/api` e `/health` já respondem no envelope (404 `not_found`).
16. **Listas sem paginação:** `GET /data-sources` retorna tudo. `GET /catalog` retorna no máximo 500 relatórios por pasta, sem `offset`.
17. **Configuração SMTP só é testada no envio.** `NOVA_SMTP_FROM` inválido ou servidor inacessível não impedem o start: a falha aparece em `last_error` da assinatura. Valor desconhecido em `NOVA_SMTP_SECURITY` é tratado como `starttls`.

Riscos e limitações da aplicação web:

18. **Preview de PDF pode ser bloqueado pela CSP.** O preview usa `<iframe src="blob:...">`, liberado por `frame-src blob:`. A CSP também tem `object-src 'none'`, que pode impedir o visualizador de PDF embutido de alguns navegadores. [Provável] Ainda não houve teste em Chrome, Firefox e Safari. O caminho alternativo é o botão "Baixar". Afrouxar a CSP (por exemplo, `object-src blob:`) é decisão de segurança e precisa de validação humana.
19. **Token acessível a scripts da origem.** O JWT fica em memória e em `sessionStorage` da aba. Um XSS na origem conseguiria lê-lo e usá-lo até expirar, já que não há revogação (risco 2). Mitigações: CSP com `script-src 'self'` sem `unsafe-inline`, build sem JS/CSS inline e nenhum `dangerouslySetInnerHTML` no código da UI. Logout automático na expiração e em qualquer 401.
20. **Segmentos iniciados por `.` sempre devolvem 404.** Isso bloqueia `/.well-known/` (por exemplo, validação ACME servida por este processo) e o deep link de pastas do catálogo cujo nome começa com `.`.
21. **Sem `availableValues` nos parâmetros** (listas de valores por query e cascata com `dependsOn`): não existe endpoint no servidor. O usuário digita o valor. Resolver exige trabalho no engine e na API.
22. **Escala da UI:** ao criar uma assinatura, a seleção de relatório lista até 500 relatórios. A lista de assinaturas faz uma requisição por relatório distinto para obter os nomes (N+1).
23. **Estáticos sem pré-compressão** (gzip/brotli). Comprima no proxy reverso.
24. **Imagem `database` com caminho no campo.** O engine aceita no campo da imagem um caminho de arquivo e o lê sem restrição (o valor só existe durante a renderização, fora do alcance da política do servidor). Quem controla os dados da consulta pode embutir no PDF uma imagem de qualquer pasta legível pelo processo. Correção exige opção no `nova-engine` para desligar caminhos nesse modo. Mitigação: conta de serviço com acesso mínimo ao disco.
25. **Arquivos liberados ficam visíveis a todo publicador.** `NOVA_LOCAL_RESOURCE_ROOTS` não tem ACL por usuário: qualquer um com `reports.write` lê qualquer SQLite/CSV/JSON/imagem dessas pastas. Coloque ali só o que todo publicador pode ver.
26. **Host de imagem permitido = alvo de rede aprovado.** O servidor não bloqueia IPs internos de um host da allowlist (o caso de uso é justamente o banco de imagens interno). Não inclua hosts que respondam com dados sensíveis em GET, nem curingas amplos (`*.empresa.com.br`) sem necessidade.
27. **SVG.** SVGs são passados ao Typst como estão. Referências externas dentro do SVG dependem do comportamento do Typst/usvg [Provável: não resolvidas], *a confirmar*.

## Operação

Resumo abaixo. Detalhes em [OPERACAO.md](OPERACAO.md) e variáveis em [CONFIGURACAO.md](CONFIGURACAO.md).

- `GET /health/live` responde se o processo está no ar. `GET /health/ready` responde se o banco está acessível (503 se não estiver).
- Migrações rodam no start (`sqlx::migrate!`). São versionadas em `migrations/` e não devem ser editadas depois de aplicadas.
- Execuções presas em `running` há mais de 1h são marcadas como falha no start.
- Logs via `tracing` (`RUST_LOG`, padrão `info,sqlx=warn`). Para agregadores, use `NOVA_LOG_FORMAT=json`. O `Debug` da configuração não imprime segredos (JWT, chave mestra, `DATABASE_URL`, senha SMTP).
- Pode rodar em várias instâncias: o agendador usa `FOR UPDATE SKIP LOCKED`. Para não processar assinaturas em alguma instância, use `NOVA_SCHEDULER_ENABLED=false` nela.
- A aplicação web é um build estático (`web/dist`) apontado por `NOVA_WEB_DIR`. Ela é opcional: sem a variável, o servidor funciona só como API.
