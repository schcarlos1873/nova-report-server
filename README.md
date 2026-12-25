# NovaReport Server

Componente servidor do ecossistema NovaReport, inspirado no SSRS (SQL Server Reporting Services) e
integrado diretamente ao engine `nova-report` (repositório irmão `../nova-report`).

## O que faz
- **Catálogo** de relatórios `.nrep` em pastas (`/Comercial/Mensal`), com busca e histórico de versões.
- **Fontes de dados compartilhadas** (`connectionRef`) com senha cifrada em AES-256-GCM.
- **Execução** sob demanda em PDF, XLSX ou CSV pelo `nova-engine`, com limite de concorrência e timeout.
- **Assinaturas**: agendamento cron (com fuso horário) e entrega por arquivo ou e-mail.
- **Segurança**: JWT, Argon2id, RBAC (`admin`/`publisher`/`browser`) e política que bloqueia acesso
  a arquivos, variáveis de ambiente e URLs a partir do `.nrep`.
- **Auditoria**: log de cada execução (usuário, origem, status, duração, tamanho).
- **Aplicação web** (opcional): portal SPA em `web/`, servido pelo próprio servidor na mesma origem da API.

## Stack
Rust (edition 2024, `rust-version = 1.85`) · axum 0.8 · SQLx 0.8 + PostgreSQL 15 · Tokio · nova-engine (Typst/Polars).
Aplicação web: React 19 · react-router 7 · TypeScript 5.9 · Vite 8.

## Pré-requisitos
- **Rust ≥ 1.85** (definido em `Cargo.toml`).
- **Repositório irmão `../nova-report`** no mesmo diretório pai: o build usa as crates `nova-domain`,
  `nova-engine`, `nova-application`, `nova-connectors` e `nova-extensions` por *path dependency*.
  Sem ele, `cargo build` falha.
- **PostgreSQL** (o `docker-compose.yml` sobe a versão 15). A migração inicial executa
  `CREATE EXTENSION IF NOT EXISTS pg_trgm`. Por isso, o usuário do banco precisa ter permissão para criar a
  extensão, ou ela precisa já estar instalada.
- **Docker + Docker Compose**, opcional, apenas para o banco de desenvolvimento.
- **Node.js + npm**, opcional, apenas para gerar a aplicação web (`web/`). Foi validado com Node 26; a versão
  mínima não foi determinada. O servidor Rust compila e roda sem Node.
- Para o E2E: `bash`, `curl` e `python3`.

## Como rodar (desenvolvimento)
```bash
cp .env.example .env            # preencha DATABASE_URL, NOVA_JWT_SECRET, NOVA_MASTER_KEY,
                                # NOVA_ADMIN_USER, NOVA_ADMIN_PASSWORD e POSTGRES_PASSWORD
docker compose up -d --wait     # PostgreSQL em 127.0.0.1:${POSTGRES_PORT:-5432}
set -a; source .env; set +a
cargo run --release             # migrações rodam no start; admin inicial é criado se não houver usuários
```
- Para gerar os segredos: `openssl rand -base64 48` (JWT, mínimo de 32 bytes) e `openssl rand -base64 32`
  (chave mestra, que precisa decodificar para exatamente 32 bytes).
- Com o compose padrão, a `DATABASE_URL` fica neste formato:
  `postgres://nova_user:<POSTGRES_PASSWORD>@127.0.0.1:5432/nova_report_db`. Os valores `nova_user` e
  `nova_report_db` são os padrões de `POSTGRES_USER` e `POSTGRES_DB` no `docker-compose.yml`.
- O admin inicial só é criado se **`NOVA_ADMIN_USER` e `NOVA_ADMIN_PASSWORD`** estiverem definidas e o banco
  não tiver nenhum usuário. Sem elas, o servidor sobe e registra um aviso, mas ninguém consegue fazer login.
  **Variável vazia conta como ausente:** confira se `NOVA_ADMIN_PASSWORD` está preenchida no `.env` antes do
  primeiro start.
- O servidor escuta em `127.0.0.1:8080` por padrão (`NOVA_BIND_ADDR`), sem TLS.

**Guarde a `NOVA_MASTER_KEY` com backup seguro**: sem ela, as senhas das fontes de dados não podem ser recuperadas.
Veja [docs/OPERACAO.md](docs/OPERACAO.md).

> O conteúdo de `.env.example` não pôde ser conferido nesta revisão (arquivo protegido). A lista completa e
> verificada das variáveis está em [docs/CONFIGURACAO.md](docs/CONFIGURACAO.md).

## Build
```bash
cargo build --release            # binário: target/release/nova-report-server
```
As consultas SQLx são verificadas em runtime. Por isso, o build não precisa de banco nem de cache `.sqlx`.

## Aplicação web
O portal fica em `web/`: catálogo, execução, versões, assinaturas, execuções, fontes de dados, usuários e perfil.
Comandos, estrutura, decisões de sessão e limitações estão em [web/README.md](web/README.md).

**Produção, na mesma origem da API:**
```bash
cd web && npm install && npm run build      # gera web/dist (index.html + assets/)
cd .. && NOVA_WEB_DIR=$PWD/web/dist ./target/release/nova-report-server
```
- Se `NOVA_WEB_DIR` aponta para uma pasta com `index.html`, o servidor serve a UI em `/` e a API continua em
  `/api/v1`, sem CORS. Se a pasta não tiver `index.html`, o servidor registra um aviso e sobe só com a API. Sem a
  variável, não há UI.
- Roteamento, cabeçalhos de segurança e cache: [docs/API.md](docs/API.md#aplicação-web-e-roteamento).

**Desenvolvimento, com recarga automática:**
```bash
cargo run --release                         # API em 127.0.0.1:8080 (não precisa de NOVA_WEB_DIR)
cd web && npm run dev                       # Vite em http://localhost:5173, com proxy de /api e /health
```
Se a API estiver em outra porta, use `NOVA_API_URL=http://127.0.0.1:<porta> npm run dev`.

## Testes
```bash
cargo test                       # testes unitários embutidos nos módulos (#[cfg(test)])
```
Módulos com testes unitários verificados: `crypto`, `auth::jwt`, `scheduler::schedule` (cron),
`scheduler::delivery` (path traversal e nome de arquivo), `engine::policy`, `api` (normalização de pasta e
roteamento da aplicação web: deep links, 404 JSON, 405, arquivos ocultos, cabeçalhos e cache),
`api::data_sources` (validação de profile) e `storage::reports` (escape de `LIKE`).
Os testes de `auth::password` estão *a confirmar*, porque o arquivo não pôde ser lido nesta revisão.
Os testes HTTP de `api` usam um pool preguiçoso e não precisam de banco.

Aplicação web: `cd web && npm test` (Vitest) e `npm run typecheck`.

**E2E** (`tests/e2e.sh`), executado contra um servidor já rodando:
```bash
BASE=http://127.0.0.1:8080 ADMIN_USER=admin ADMIN_PASSWORD=... DELIVERY_DIR=$NOVA_DELIVERY_DIR tests/e2e.sh
```
O roteiro supõe:
- `../nova-report/examples/vendas_por_regiao.nrep` e `../nova-report/examples/vendas.db` existentes. O servidor
  precisa ler `vendas.db` pelo caminho absoluto local, então ele deve rodar na mesma máquina do script.
- Servidor com `NOVA_DELIVERY_DIR` definido, agendador habilitado (padrão) e **sem** SMTP configurado. O teste
  "email sem SMTP -> 400" falha se `NOVA_SMTP_HOST` estiver definido.
- `NOVA_ALLOW_UNMANAGED_RESOURCES` e `NOVA_LOG_PARAMETERS` com o valor padrão (`false`) e `NOVA_LOCAL_RESOURCE_ROOTS` sem a pasta do `vendas.db` (o teste "fonte inline -> 422" depende disso).
- O usuário `ADMIN_USER` como **único** admin ativo. O teste "não remove último admin -> 409" depende disso.
- Até cerca de 75 s de espera pelo agendador. O roteiro cria dados com sufixo único e pode rodar várias vezes
  no mesmo banco.

## Publicando um relatório
O `.nrep` do designer desktop precisa usar `connectionRef` apontando para uma fonte cadastrada no servidor.
`connectionStringRef` é sempre recusado. Fontes inline de arquivo (`sqlite`, `csv`, `json` com `options.path`) e imagens
`file` são aceitas só dentro das pastas de `NOVA_LOCAL_RESOURCE_ROOTS` (locais ou compartilhamentos montados); imagens
`url` só de hosts em `NOVA_IMAGE_URL_ALLOWED_HOSTS`. Sem essas variáveis, tudo isso é recusado
(ver *Segurança* em [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) e [docs/CONFIGURACAO.md](docs/CONFIGURACAO.md)).

Exemplo de `.nrep` com SQLite inline e imagens local e URL:

```json
"dataSources": [{ "id": "main", "provider": "sqlite", "options": { "path": "vendas/vendas.db" },
                  "queries": [{ "name": "q", "sql": "SELECT * FROM pedidos" }] }],
"images": [
  { "name": "logo",   "kind": "file", "value": "/mnt/marcas/logo.png" },
  { "name": "selo",   "kind": "url",  "value": "https://imagens.empresa.com.br/selo.png" }
]
```
A aplicação web também publica `.nrep` pela tela de catálogo, com as mesmas regras.

## Documentação
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): arquitetura, decisões, segurança e limitações conhecidas.
- [docs/API.md](docs/API.md): contrato REST v1, roteamento da aplicação web, cabeçalhos e cache.
- [docs/CONFIGURACAO.md](docs/CONFIGURACAO.md): todas as variáveis de ambiente.
- [docs/OPERACAO.md](docs/OPERACAO.md): execução, migrações, backup, logs e troubleshooting.
- [web/README.md](web/README.md): aplicação web (comandos, estrutura, sessão e limitações).
- [PLAN.md](PLAN.md): plano e status por fase.
- `.claude/team/`: protocolo, contratos e tarefas do time de agentes.
