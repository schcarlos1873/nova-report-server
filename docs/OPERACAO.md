# Operação — NovaReport Server

Guia operacional baseado no comportamento do código (`src/main.rs`, `src/lib.rs`, `src/config.rs`, `src/api/mod.rs`,
`src/storage/`, `src/scheduler/`).
Variáveis de ambiente: [CONFIGURACAO.md](CONFIGURACAO.md). Limitações: [ARCHITECTURE.md](ARCHITECTURE.md#riscos-residuais-e-limitações-conhecidas).

## Sequência de inicialização

Ordem em `src/main.rs`:

1. Inicializa os logs (`RUST_LOG`, `NOVA_LOG_FORMAT`).
2. Lê a configuração. Se faltar variável ou houver valor inválido, o processo **encerra com código de saída ≠ 0**
   e registra `falha fatal: ...`. Nessa etapa também é checado o `NOVA_WEB_DIR`: sem `index.html`, só há um aviso
   e a aplicação web fica desativada.
3. Conecta ao PostgreSQL (`banco: ...` em caso de falha).
4. **Aplica as migrações pendentes** (`migrações: ...` em caso de falha).
5. Carrega o engine (fontes e extensões). Avisos aparecem como `engine: ...`.
6. Cria o admin inicial, se a tabela `users` estiver vazia e `NOVA_ADMIN_USER`/`NOVA_ADMIN_PASSWORD` estiverem
   definidas.
7. Marca como `failed` as execuções `running` iniciadas há mais de 1 h, com o erro
   `interrompida (reinício do servidor)`.
8. Inicia o agendador, se `NOVA_SCHEDULER_ENABLED=true`.
9. Abre a porta HTTP (`NovaReport Server ouvindo`).

> **Primeiro start de um banco novo:** variável vazia conta como ausente. Se o `.env` tiver
> `NOVA_ADMIN_PASSWORD=` sem valor, o passo 6 não cria ninguém, o servidor sobe normalmente com apenas um aviso
> no log e ninguém consegue entrar, nem pela aplicação web. Confira as duas variáveis antes de subir um ambiente
> novo e, depois da criação do admin, troque a senha e remova `NOVA_ADMIN_PASSWORD` do ambiente.

## Executar

```bash
set -a; source .env; set +a
cargo run --release
# ou, após o build:
./target/release/nova-report-server
```

- O binário depende do repositório irmão `../nova-report` **somente em tempo de build**, porque as crates entram
  por *path dependency*. Se há arquivos do nova-report necessários em runtime, além de `NOVA_EXTENSIONS_DIRS`,
  é algo *a confirmar*.
- Sem TLS próprio: em produção, publique atrás de um proxy reverso com TLS e mantenha `NOVA_BIND_ADDR` em loopback
  ou em rede interna.
- Para orquestradores, use as sondas `GET /health/live` (liveness) e `GET /health/ready` (readiness; 503 quando o
  banco está indisponível).

### Encerramento

O shutdown gracioso só é acionado por **Ctrl+C / SIGINT**: o servidor para de aceitar conexões, conclui as
requisições em andamento e sinaliza o agendador. Ao receber **SIGTERM** (`docker stop`, Kubernetes), o processo
não passa por esse caminho e execuções em andamento ficam `running` no log. Se o ambiente permitir, configure o
sinal de parada como SIGINT (por exemplo, `stop_signal: SIGINT` no Compose ou `STOPSIGNAL SIGINT` na imagem).
O efeito dessa configuração em cada orquestrador deve ser validado no ambiente-alvo.

## Aplicação web

A UI é opcional e é um build estático servido pelo próprio processo. Detalhes em [../web/README.md](../web/README.md).

**Build no deploy** (precisa de Node.js + npm no ambiente de build, não no de execução):
```bash
cd web
npm ci               # instalação reprodutível a partir do package-lock.json
npm run build        # gera web/dist (index.html + assets/)
```
Depois, aponte o servidor para o resultado com `NOVA_WEB_DIR=/caminho/absoluto/web/dist` e confira no log de start
se `web_dir` aparece em `configuração carregada` e se não houve o aviso `NOVA_WEB_DIR sem index.html`.

- `npm ci` não é usado em nenhum script do projeto. É a recomendação usual para builds de deploy, porque respeita
  o lockfile. Para desenvolvimento local, `npm install` funciona.
- O servidor lê os arquivos do disco a cada requisição e só verifica o `index.html` no start. Para trocar a versão
  da UI sem janela de inconsistência, gere o build em uma pasta nova e troque o caminho (link simbólico ou nova
  `NOVA_WEB_DIR` com reinício). Evite sobrescrever a pasta em uso. [Provável, pela leitura do código; não testado]
- O build atual gera um único JS e um único CSS em `assets/`, sem carregamento sob demanda. Uma aba aberta antes
  do deploy continua com a versão antiga até o próximo F5. Se o build passar a dividir o código em *chunks*,
  mantenha os assets da versão anterior por algum tempo. Sem isso, abas antigas pediriam arquivos que não existem
  mais (404).

**Cache.** O servidor já define o `Cache-Control` adequado (tabela em [API.md](API.md#aplicação-web-e-roteamento)):
- `index.html` e deep links: `no-cache`. O navegador revalida a cada acesso, então um deploy novo aparece sem
  limpar cache.
- `/assets/*`: `public, max-age=31536000, immutable`. É seguro porque o Vite põe hash de conteúdo no nome dos
  arquivos.
- API: `no-store`. Um proxy reverso ou CDN **não** deve sobrescrever esses valores, principalmente para colocar
  respostas de `/api` em cache, que contêm dados de relatório e dados pessoais.

**Proxy reverso.**
- Encaminhe para o servidor tanto `/api` e `/health` quanto os demais caminhos, para manter a mesma origem.
- O servidor não comprime as respostas. Habilite gzip ou brotli no proxy para os arquivos estáticos.
- `/.well-known/` devolve 404 no servidor. Se precisar dele, por exemplo para validação ACME, responda no proxy.
- Os cabeçalhos de segurança (CSP, `X-Frame-Options` e outros) já saem do servidor. Se o proxy acrescentar os
  seus, evite duplicar ou afrouxar a CSP sem revisão de segurança.

## Fontes

O relatório só sai fiel ao design se as fontes usadas no `.nrep` (`fontFamily`) existirem no servidor. Ordem de carga
(a primeira ocorrência de uma família/variante vence):

1. embutidas do engine (Libertinus Serif, New Computer Modern, DejaVu Sans Mono), sempre presentes;
2. `NOVA_FONTS_DIRS`: arquivos `.ttf`/`.otf`/`.ttc`/`.otc` copiados para a pasta;
3. pacotes de fontes (`font-pack`) de `NOVA_EXTENSIONS_DIRS`;
4. fontes instaladas no sistema (`NOVA_SYSTEM_FONTS=true`, padrão).

Quando falta uma fonte, o texto sai na serifada padrão e a publicação, a análise e o preview avisam com
`code: font_unavailable`. No start, o log `fontes carregadas` mostra o total de famílias e as que vieram das pastas.

- **macOS/Windows**: Arial, Impact etc. já vêm no sistema; basta manter `NOVA_SYSTEM_FONTS=true`.
- **Linux**: instale o pacote das fontes (ex.: `ttf-mscorefonts-installer` para Arial/Impact) ou copie os arquivos para
  uma pasta de `NOVA_FONTS_DIRS` (ex.: `/opt/nova/fonts`).
- **Docker**: monte a pasta como volume somente leitura (`-v ./fonts:/opt/nova/fonts:ro`) e defina
  `NOVA_FONTS_DIRS=/opt/nova/fonts`. A imagem fica independente das fontes do host.
- Fontes novas só valem depois de reiniciar o servidor. Verifique a licença: fontes proprietárias (como Arial) exigem
  licença para uso no servidor.

## Tokens de API (automação)

Programas como o `nova-report-print` usam um token de API em vez de usuário e senha.

1. Em **Usuários**, crie um usuário de serviço (ex.: `svc-print`) só com o papel `browser`.
2. Em **Usuários → Tokens de API → Novo token**, escolha esse usuário e, se quiser, a validade em dias.
3. Copie o token (`nrt_...`): ele aparece uma única vez. Guarde-o como uma senha (arquivo com permissão `0600` ou
   cofre de segredos).
4. Para cortar o acesso, use **Revogar**; o efeito é imediato. Desativar o usuário também invalida todos os tokens dele.

## Banco de dados e migrações

- As migrações ficam em `migrations/` e são embutidas no binário (`sqlx::migrate!("./migrations")`). Elas rodam
  **automaticamente em todo start**. Não há comando separado no projeto.
- A migração inicial cria a extensão `pg_trgm`. O usuário do banco precisa ter permissão para isso, ou a extensão
  precisa ter sido criada antes por um DBA.
- Nunca edite uma migração já aplicada: o SQLx valida o checksum e o start falha. Mudanças de schema exigem um
  novo arquivo `NNNN_descricao.sql`.
- Com várias instâncias subindo ao mesmo tempo, a concorrência entre migrações fica a cargo do SQLx. O comportamento
  exato de *lock* depende da versão do SQLx e está *a confirmar*.
- Banco de desenvolvimento: `docker compose up -d --wait` (PostgreSQL 15, volume `postgres_data`, porta só em
  loopback). Para apagar os dados: `docker compose down -v`. **Isso é destrutivo.**

## Backup

Um backup completo precisa de **três** itens. Faltando qualquer um, a restauração fica incompleta:

| Item | Onde está | Observação |
| :--- | :--- | :--- |
| Banco PostgreSQL | Tabelas `users`, `roles`, `user_roles`, `data_sources`, `reports`, `report_versions`, `subscriptions`, `execution_logs` | Use as ferramentas padrão do PostgreSQL, por exemplo `pg_dump`. Os segredos das fontes estão cifrados no dump |
| **`NOVA_MASTER_KEY`** | Fora do banco: ambiente ou cofre de segredos | **Sem ela, os segredos de `data_sources` não podem ser decifrados.** Execuções que usam essas fontes passam a falhar com erro interno (`falha ao decifrar segredo (chave mestra incorreta ou dado adulterado)` no log). Guarde-a em cofre, **separada** do backup do banco: quem tem as duas lê todas as senhas |
| `NOVA_DELIVERY_DIR` | Sistema de arquivos | Arquivos entregues pelas assinaturas, se precisarem ser preservados |

A pasta da aplicação web (`NOVA_WEB_DIR`) não precisa de backup: é um artefato de build, que pode ser regenerado a
partir do código-fonte em `web/`.

Cuidados com a `NOVA_MASTER_KEY`:
- **Não há rotação implementada.** Trocar a chave torna ilegíveis todos os segredos existentes. Antes de trocar,
  será preciso recadastrar o `secret` de cada fonte via `PATCH /api/v1/data-sources/{id}`.
- O `NOVA_JWT_SECRET` não precisa de backup para preservar dados. Trocá-lo só invalida os tokens emitidos, e os
  usuários precisam fazer login de novo. Hoje é a única forma de invalidar todos os tokens de uma vez, por exemplo
  depois de suspeita de vazamento.
- Teste a restauração periodicamente: restaure o banco em um ambiente isolado com a mesma chave e execute um
  relatório que use uma fonte com segredo.

## Logs

- Saída padrão via `tracing`. Use formato texto, ou JSON com `NOVA_LOG_FORMAT=json`.
- Filtro: `RUST_LOG`, padrão `info,sqlx=warn`. Exemplo para depurar: `RUST_LOG=debug,sqlx=info`.
- O router aplica o `TraceLayer` (tower-http) a todas as requisições. Pelo padrão do tower-http, ele registra em
  nível `debug`, então com o filtro padrão (`info`) as requisições individuais provavelmente não aparecem. Para
  vê-las, use `RUST_LOG=info,tower_http=debug`. Esse nível padrão está *a confirmar* por teste.
- Eventos de auditoria registrados (nível `info`, salvo indicação): login e falha de login (inclui o `username`
  digitado); criação, alteração e exclusão de relatórios, fontes, assinaturas e usuários (com `actor`); cada
  execução de relatório (`execution_id`, `ok`, `elapsed_ms`); entrega de assinatura (`warn` em caso de falha).
- Erros internos (HTTP 500) são registrados em nível `error`, com o detalhe que o cliente não recebe. Falha ao
  ler um arquivo da aplicação web também gera 500, com o log `falha ao servir arquivo da aplicação web`.
- A configuração carregada aparece no start (`configuração carregada`), sem os segredos.
- O histórico de execuções persistente fica em `execution_logs`, consultável via `GET /api/v1/executions`. Não há
  expurgo automático.

## Troubleshooting

| Sintoma | Causa provável (evidência no código) | Ação |
| :--- | :--- | :--- |
| Encerra no start com `variável obrigatória ausente: ...` | Falta `DATABASE_URL`, `NOVA_JWT_SECRET`, `NOVA_MASTER_KEY` ou, se SMTP estiver habilitado, `NOVA_SMTP_FROM` | Defina a variável |
| `valor inválido em NOVA_JWT_SECRET: mínimo de 32 bytes` | Segredo curto | Gere com `openssl rand -base64 48` |
| `valor inválido em NOVA_MASTER_KEY: ...` | Não é base64 ou não tem 32 bytes | Gere com `openssl rand -base64 32` |
| `valor inválido em NOVA_...` para booleano | Valor diferente de `true`/`false` | Use `true` ou `false` |
| `banco: ...` no start | PostgreSQL inacessível ou `DATABASE_URL` errada | Verifique a conectividade e as credenciais. Com o compose: `docker compose ps` |
| `migrações: ...` no start | Migração editada após aplicada, sem permissão para `CREATE EXTENSION pg_trgm` ou SQL incompatível | Corrija as permissões. Não edite migrações aplicadas |
| `bind ...: ...` no start | Porta em uso ou endereço inválido | Ajuste `NOVA_BIND_ADDR` |
| Aviso `nenhum usuário cadastrado` e ninguém consegue logar | Banco vazio sem `NOVA_ADMIN_USER`/`NOVA_ADMIN_PASSWORD`, inclusive quando estão no `.env` mas **vazias** | Preencha as duas e reinicie |
| Start falha ao criar o admin | `NOVA_ADMIN_PASSWORD` fora da política de senha | Use uma senha mais forte (regra exata *a confirmar*) |
| Login sempre 401 | Credenciais erradas ou usuário inativo (a resposta é a mesma) | Confira `is_active` via admin |
| 401 logo após desativar ou excluir um usuário | Comportamento esperado: as permissões são relidas a cada requisição | — |
| 422 `invalid_report` com `code: server_policy` | `.nrep` usa `connectionStringRef`, fonte inline de banco de rede, caminho fora de `NOVA_LOCAL_RESOURCE_ROOTS` (ou com `..`), imagem `url` de host fora de `NOVA_IMAGE_URL_ALLOWED_HOSTS`, ou `ATTACH` em SQLite | Leia `message` da issue. Use `connectionRef`, ajuste o caminho ou peça ao administrador para liberar a pasta/host |
| 422 `render_failed`: `fonte '<id>': arquivo não encontrado` | Arquivo de dados ausente, compartilhamento não montado, link simbólico para fora das pastas | Verifique o compartilhamento e as permissões da conta de serviço. Imagem indisponível (ausente, fora da pasta/host permitido, acima de `NOVA_IMAGE_MAX_BYTES`, não é imagem) NÃO gera erro: aparece o marcador "×" e o aviso `imagem ... indisponível no servidor` em `warnings`; incorpore a imagem no designer (tipo Incorporada) |
| 422 `render_failed`: `fonte de dados '<X>' não cadastrada no servidor` | `connectionRef` aponta para um alias inexistente (ou excluído) | Cadastre a fonte com `name = X` |
| 500 + log `falha ao decifrar segredo` | `NOVA_MASTER_KEY` diferente da usada ao cifrar | Restaure a chave correta ou recadastre os segredos |
| 503 `busy` | Todas as vagas de renderização ocupadas por mais de 30 s | Aumente `NOVA_MAX_CONCURRENT_RENDERS` (avalie CPU e memória) ou escale as instâncias |
| 504 `timeout` | Renderização acima de `NOVA_RENDER_TIMEOUT_SECS` | Otimize a consulta ou o relatório, ou aumente o limite. A thread continua até terminar |
| `/health/ready` retorna 503 | Banco indisponível (log `readiness: banco indisponível`) | Verifique o PostgreSQL |
| Assinatura não executa | Agendador desligado (`NOVA_SCHEDULER_ENABLED`), `enabled=false` ou `next_run_at` nulo | Verifique a assinatura via `GET /api/v1/subscriptions/{id}`. Cron inválido desativa a assinatura (log `cron inválido: assinatura desativada`) |
| `last_status=failed` | Ver `last_error`: dono inativo, sem `reports.execute`, falha de render, `NOVA_DELIVERY_DIR` sem permissão de escrita ou `falha no envio SMTP: ...` | Corrija a causa. A próxima ocorrência roda normalmente, sem reprocessar a que falhou |
| Criar assinatura retorna 400 `entrega por arquivo desabilitada` ou `entrega por e-mail desabilitada` | `NOVA_DELIVERY_DIR` ou `NOVA_SMTP_HOST` não configurados | Configure e reinicie |
| Execuções presas em `running` | Processo interrompido (SIGTERM/kill/crash) | São marcadas como `failed` no próximo start, se tiverem mais de 1 h |
| `GET /` devolve 404 sem corpo | `NOVA_WEB_DIR` ausente, ou definida sem `index.html` (log `NOVA_WEB_DIR sem index.html; aplicação web desativada`) | Rode `npm run build` em `web/` e aponte `NOVA_WEB_DIR` para `web/dist`, de preferência com caminho absoluto. Reinicie |
| Tela em branco e 404 em `/assets/...` | `index.html` de um build e assets de outro, por exemplo pasta sobrescrita durante o deploy | Recarregue a página. No deploy, troque a pasta inteira em vez de sobrescrevê-la |
| Preview de PDF em branco ou bloqueado no navegador | CSP com `object-src 'none'` pode bloquear o visualizador embutido [Provável] | Use o botão "Baixar". Mudar a CSP exige revisão de segurança |
| 405 ao enviar `POST` para uma URL da UI | Fora de `/api`, só `GET` e `HEAD` são aceitos (`Allow: GET, HEAD`) | Confira se o cliente usa o prefixo `/api/v1` |
| Usuário volta à tela de login com "Sua sessão expirou. Entre novamente." | Token expirou (a UI sai 15 s antes) ou alguma chamada recebeu 401, por exemplo porque o usuário foi desativado | Comportamento esperado. Ajuste `NOVA_JWT_TTL_MINUTES` se o prazo for curto para o uso |
| Front-end web recebe erro de CORS | Front-end hospedado em outra origem: não há `CorsLayer` no router | Use a aplicação web servida via `NOVA_WEB_DIR` (mesma origem), unifique a origem no proxy reverso ou trate CORS no proxy |

## Validação humana recomendada

Exigem aprovação de um responsável técnico e de segurança antes de ir para produção:
- ligar `NOVA_ALLOW_UNMANAGED_RESOURCES`;
- definir `NOVA_LOCAL_RESOURCE_ROOTS` e `NOVA_IMAGE_URL_ALLOWED_HOSTS` (o que entra ali fica legível por todo publicador);
- ligar `NOVA_LOG_PARAMETERS`, que tem impacto em LGPD;
- o procedimento de custódia e backup da `NOVA_MASTER_KEY`;
- a política de retenção de `execution_logs` e dos arquivos em `NOVA_DELIVERY_DIR`;
- o teste manual da aplicação web em Chrome, Firefox e Safari, em especial o preview de PDF sob a CSP atual;
- qualquer mudança na CSP ou nos cabeçalhos de segurança, por exemplo para liberar o preview de PDF.
