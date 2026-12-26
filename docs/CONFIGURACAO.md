# Configuração — NovaReport Server

O servidor é configurado apenas por variáveis de ambiente (12-factor). Fonte da verdade:
`src/config.rs`; `NOVA_LOG_FORMAT` e `RUST_LOG` são lidas em `src/main.rs`.

Regras gerais:
- Variáveis **vazias ou só com espaços são tratadas como ausentes**.
- Segredos não têm valor padrão. Se uma variável obrigatória faltar, o processo encerra com
  `variável obrigatória ausente: <NOME>`. Valor que não pode ser interpretado gera `valor inválido em <NOME>: ...`.
- Booleanos usam o parser padrão do Rust: aceitam somente `true` ou `false`, exatamente. `1`, `yes` e `TRUE`
  geram erro na inicialização.
- O `.env.example` não pôde ser conferido nesta revisão (arquivo protegido). Se ele divergir desta tabela, vale
  o código.

## Servidor e banco

| Variável | Obrigatória | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `DATABASE_URL` | **sim** | — | URL de conexão PostgreSQL usada pelo SQLx, por exemplo `postgres://usuario:senha@host:5432/banco`. O pool usa `acquire_timeout` de 10 s e `idle_timeout` de 600 s, valores fixos no código |
| `NOVA_BIND_ADDR` | não | `127.0.0.1:8080` | Endereço e porta HTTP (`SocketAddr`). Para aceitar conexões externas, por exemplo em contêiner, use `0.0.0.0:8080` |
| `NOVA_DB_MAX_CONNECTIONS` | não | `10` | Tamanho máximo do pool de conexões |
| `NOVA_MAX_BODY_BYTES` | não | `10485760` (10 MiB) | Limite do corpo das requisições HTTP |

## Aplicação web

| Variável | Obrigatória | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `NOVA_WEB_DIR` | não | (nenhuma) | Pasta do build da aplicação web (`web/dist`, com `index.html` e `assets/`). A UI é servida na mesma origem da API, sem CORS |

Comportamento (`src/config.rs`, função `validate_web_dir`):
- **Definida e com `index.html`:** a UI é servida em `/` e os deep links devolvem o `index.html`. Roteamento,
  cabeçalhos e cache estão em [API.md](API.md#aplicação-web-e-roteamento).
- **Definida, mas sem `index.html`:** o start **não** falha. O log registra o aviso
  `NOVA_WEB_DIR sem index.html; aplicação web desativada (API segue disponível)` e o servidor sobe só com a API.
- **Ausente:** não há UI. Fora da API, a resposta é 404 sem corpo, como antes da aplicação web.
- A existência do `index.html` é checada **só no start**. Os arquivos são servidos do disco a cada requisição.
  Por isso, trocar o conteúdo da pasta afeta o servidor já em execução. [Provável, pela leitura do código; não
  testado] Recomendações de deploy estão em [OPERACAO.md](OPERACAO.md#aplicação-web).
- Um caminho relativo é resolvido a partir do diretório de trabalho do processo. Prefira caminho absoluto.
- O valor efetivo aparece como `web_dir` no log `configuração carregada`.

Variável usada **só no desenvolvimento** da UI. Ela é lida pelo `web/vite.config.ts`, não pelo servidor:

| Variável | Padrão | Descrição |
| :--- | :--- | :--- |
| `NOVA_API_URL` | `http://127.0.0.1:8080` | Destino do proxy de `/api` e `/health` do `npm run dev` |

## Segurança e autenticação

| Variável | Obrigatória | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `NOVA_JWT_SECRET` | **sim** | — | Chave HMAC do JWT (HS256). É usada como texto bruto, sem decodificar base64, e precisa ter **no mínimo 32 bytes**. Sugestão: `openssl rand -base64 48` |
| `NOVA_JWT_TTL_MINUTES` | não | `60` | Validade do token, em **minutos**. A aplicação web encerra a sessão 15 s antes desse prazo |
| `NOVA_MASTER_KEY` | **sim** | — | Chave AES-256 que cifra os segredos das fontes de dados. Precisa estar em **base64** e decodificar para **exatamente 32 bytes**. Sugestão: `openssl rand -base64 32`. Perder a chave significa perder todos os segredos cadastrados |
| `NOVA_ADMIN_USER` | não* | — | Nome do admin inicial |
| `NOVA_ADMIN_PASSWORD` | não* | — | Senha do admin inicial. Precisa obedecer à política de senha; se não obedecer, o start falha |
| `NOVA_ALLOW_UNMANAGED_RESOURCES` | não | `false` | `true` desliga a política de `.nrep` inteira, liberando `connectionStringRef`, fontes inline e imagens `file`/`url` sem restrição. Use só em ambiente isolado. Prefira as allowlists abaixo |
| `NOVA_LOCAL_RESOURCE_ROOTS` | não | — | Só para arquivos citados no `.nrep` (fontes cadastradas na tela de fontes de dados aceitam qualquer caminho completo, sem esta variável). Pastas **absolutas** de onde o `.nrep` pode ler fontes inline `sqlite`/`csv`/`json` (`options.path`) e imagens `file`. Separador do SO: `:` no Linux/macOS, `;` no Windows. Aceita compartilhamento montado (`/mnt/imagens`) ou UNC (`\\srv\imagens`). Vazio = desativado. A raiz (`/`) é recusada; pasta inacessível só gera aviso no start |
| `NOVA_IMAGE_URL_ALLOWED_HOSTS` | não | — | Hosts de onde imagens `url` podem ser baixadas, separados por vírgula. `*.cdn.empresa.com.br` aceita subdomínios. `*` sozinho é recusado. Vazio = desativado |
| `NOVA_IMAGE_URL_ALLOW_HTTP` | não | `false` | `true` aceita `http://` além de `https://` (banco de imagens interno sem TLS) |
| `NOVA_IMAGE_MAX_BYTES` | não | `5242880` | Tamanho máximo de cada imagem `file`/`url` (5 MiB) |

\* O admin inicial só é criado quando **as duas** variáveis estão definidas **e** a tabela `users` está vazia.
Depois da criação, o próprio servidor recomenda no log trocar a senha e remover `NOVA_ADMIN_PASSWORD` do ambiente.

> **Atenção no primeiro start:** variável vazia conta como ausente. Um `.env` com `NOVA_ADMIN_PASSWORD=`, sem
> valor, sobe um banco novo **sem nenhum usuário**. O servidor não falha, só registra um aviso no log, e ninguém
> consegue entrar, nem pela aplicação web. Confira a variável antes de subir um ambiente novo.

## Execução de relatórios

| Variável | Obrigatória | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `NOVA_MAX_CONCURRENT_RENDERS` | não | `4` (mínimo efetivo 1) | Renderizações simultâneas **por processo**. Uma requisição espera até 30 s por vaga; depois disso recebe 503 |
| `NOVA_RENDER_TIMEOUT_SECS` | não | `300` | Tempo máximo de uma renderização (504). Nas assinaturas, o limite externo é este valor + 60 s |
| `NOVA_LOG_PARAMETERS` | não | `false` | `true` grava os valores dos parâmetros em `execution_logs.parameters`. Esses valores podem conter dados pessoais (LGPD) |
| `NOVA_EXTENSIONS_DIRS` | não | (nenhuma) | Pastas extras de **extensões** do nova-report (subpastas com `extension.json`): codificadores de código de barras e pacotes de fontes `font-pack`. Arquivos `.ttf`/`.otf` soltos aqui **não** são carregados; use `NOVA_FONTS_DIRS`. Lista separada pelo separador de PATH do sistema operacional (`:` em Unix, `;` em Windows) |
| `NOVA_FONTS_DIRS` | não | (nenhuma) | Pastas **absolutas** só de fontes: copie os arquivos `.ttf`, `.otf`, `.ttc` ou `.otc` (subpastas até 4 níveis) e reinicie o servidor. Mesmo separador de `NOVA_EXTENSIONS_DIRS`. Caminho relativo impede a subida; pasta inexistente só gera aviso. Ver "Fontes" em OPERACAO |
| `NOVA_CORS_ORIGINS` | não | (nenhuma = CORS desligado) | Origens que podem chamar `/api/v1` pelo navegador, para o componente `nova-report-component` embutido em outro sistema. Lista separada por vírgula, cada item exatamente `http(s)://host[:porta]` (ex.: `https://erp.empresa.com,http://localhost:4200`). Sem curinga nem caminho; valor inválido impede a subida. Sem cookies: o token vai no header `Authorization` |
| `NOVA_SYSTEM_FONTS` | não | `true` | Carrega as fontes instaladas no sistema, como o designer. Sem elas, o engine só tem as fontes embutidas (Libertinus Serif, New Computer Modern, DejaVu Sans Mono) e fontes como Arial ou Impact saem na serifada padrão. A publicação e o preview avisam (`font_unavailable`) quando o relatório usa uma fonte ausente. Em Linux, instale as fontes usadas pelos relatórios (ex.: `ttf-mscorefonts-installer` para Arial/Impact) ou copie os `.ttf`/`.otf` para uma pasta de `NOVA_FONTS_DIRS` |

## Agendador e entrega

| Variável | Obrigatória | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `NOVA_SCHEDULER_ENABLED` | não | `true` | Liga ou desliga o agendador nesta instância |
| `NOVA_SCHEDULER_INTERVAL_SECS` | não | `30` (mínimo efetivo 5) | Intervalo entre ciclos do agendador |
| `NOVA_DELIVERY_DIR` | não | (nenhuma) | Raiz das entregas por arquivo. Sem ela, assinaturas `file` são recusadas com 400 |
| `NOVA_SMTP_HOST` | não | (nenhuma) | Habilita a entrega por e-mail. Sem ela, assinaturas `email` são recusadas com 400 |
| `NOVA_SMTP_PORT` | não | `587` | Porta SMTP |
| `NOVA_SMTP_USER` | não | — | Usuário SMTP. As credenciais só são usadas se `NOVA_SMTP_USER` **e** `NOVA_SMTP_PASSWORD` estiverem definidas |
| `NOVA_SMTP_PASSWORD` | não | — | Senha SMTP |
| `NOVA_SMTP_FROM` | **sim, se `NOVA_SMTP_HOST` estiver definido** | — | Remetente, por exemplo `NovaReport <relatorios@empresa.com>`. O formato só é validado no momento do envio |
| `NOVA_SMTP_SECURITY` | não | `starttls` | `starttls`, `tls` (TLS implícito, normalmente porta 465) ou `none` (sem TLS, só para desenvolvimento). Qualquer outro valor é tratado como `starttls` |
| `NOVA_SMTP_ALLOWED_DOMAINS` | não | (qualquer) | Domínios de destino permitidos, separados por vírgula, sem diferenciar maiúsculas e minúsculas. Vazio = qualquer domínio |

## Logs

| Variável | Obrigatória | Padrão | Descrição |
| :--- | :--- | :--- | :--- |
| `RUST_LOG` | não | `info,sqlx=warn` | Filtro do `tracing_subscriber::EnvFilter` |
| `NOVA_LOG_FORMAT` | não | texto | Somente o valor exato `json` ativa logs em JSON. Qualquer outro valor mantém o formato texto |

## Variáveis do `docker-compose.yml` (somente o banco de desenvolvimento)

Estas variáveis são lidas pelo Docker Compose, **não** pelo servidor. O servidor só enxerga o banco via `DATABASE_URL`.

| Variável | Obrigatória | Padrão |
| :--- | :--- | :--- |
| `POSTGRES_PASSWORD` | **sim** (o compose falha sem ela) | — |
| `POSTGRES_USER` | não | `nova_user` |
| `POSTGRES_DB` | não | `nova_report_db` |
| `POSTGRES_PORT` | não | `5432`, publicado apenas em `127.0.0.1` |

## Variáveis do E2E (`tests/e2e.sh`)

| Variável | Padrão | Descrição |
| :--- | :--- | :--- |
| `BASE` | `http://127.0.0.1:8080` | URL do servidor |
| `ADMIN_USER` / `ADMIN_PASSWORD` | — (obrigatórias) | Credenciais de um admin |
| `DELIVERY_DIR` | — | Mesmo caminho de `NOVA_DELIVERY_DIR` do servidor, usado para conferir o CSV entregue |
