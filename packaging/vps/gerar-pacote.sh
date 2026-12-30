#!/usr/bin/env bash
# Gera o pacote de instalação para VPS (Debian/Ubuntu x86_64) em dist/.
# Compila em contêiner com glibc 2.31, para o binário rodar em Debian 11+, Ubuntu 20.04+ e mais novos.
# Requer: podman ou docker, git, tar, e o repositório nova-report (irmão, ou em NOVA_REPORT_DIR).
set -euo pipefail

AQUI=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
RAIZ=$(cd -- "$AQUI/../.." && pwd)
# Em um git worktree, o repositório irmão fica ao lado do checkout principal.
PRINCIPAL=$(dirname -- "$(git -C "$RAIZ" rev-parse --path-format=absolute --git-common-dir)")
ENGINE=$(cd -- "${NOVA_REPORT_DIR:-$PRINCIPAL/../nova-report}" && pwd)
IMG_RUST=${IMG_RUST:-docker.io/library/rust:1-bullseye}
IMG_NODE=${IMG_NODE:-docker.io/library/node:24-bookworm-slim}
OCI=$(command -v podman || command -v docker) || { echo "Instale podman ou docker." >&2; exit 1; }

rev() { local r; r=$(git -C "$1" rev-parse --short HEAD); [[ -z $(git -C "$1" status --porcelain) ]] || r+=-modificado; echo "$r"; }
VERSAO=$(sed -n 's/^version = "\(.*\)"/\1/p' "$RAIZ/Cargo.toml" | head -1)
VERSAO_COMPLETA="$VERSAO-$(rev "$RAIZ")"
NOME="nova-report-server-$VERSAO_COMPLETA-linux-x86_64"

CACHE=${NOVA_BUILD_CACHE:-$RAIZ/target/pacote-vps}
SAIDA=$RAIZ/dist
mkdir -p "$CACHE/target" "$CACHE/cargo" "$SAIDA"
PALCO=$(mktemp -d "$CACHE/palco.XXXXXX")
trap 'rm -rf -- "$PALCO"' EXIT
RUN=("$OCI" run --rm --platform linux/amd64 --security-opt label=disable)

# Portal e servidor não dependem um do outro: compilam em paralelo.
echo "== portal web ($IMG_NODE)"
mkdir "$PALCO/web"
tar -C "$RAIZ/web" --exclude=./node_modules --exclude=./dist --exclude='*.tsbuildinfo' -cf - . | tar -C "$PALCO/web" -xf -
"${RUN[@]}" -v "$PALCO/web:/web" -w /web "$IMG_NODE" sh -c 'npm ci --no-audit --no-fund && npm run build' \
  > "$PALCO/web.log" 2>&1 &
PID_WEB=$!

echo "== servidor ($IMG_RUST)"
"${RUN[@]}" -v "$RAIZ:/src/nova-report-server:ro" -v "$ENGINE:/src/nova-report:ro" \
  -v "$CACHE/target:/target" -v "$CACHE/cargo:/usr/local/cargo/registry" \
  -e CARGO_TARGET_DIR=/target -w /src/nova-report-server "$IMG_RUST" \
  cargo build --release --locked
wait "$PID_WEB" || { cat "$PALCO/web.log" >&2; echo "Falha no build do portal web." >&2; exit 1; }

echo "== pacote"
P=$PALCO/$NOME
mkdir -p "$P"
install -m 755 "$CACHE/target/release/nova-report-server" "$P/"
cp -r "$PALCO/web/dist" "$P/web"
cp -r "$AQUI/arquivos" "$P/"
install -m 755 "$AQUI/instalar.sh" "$P/"
install -m 644 "$AQUI/INSTALACAO.md" "$P/"
install -m 644 "$ENGINE/THIRD_PARTY.md" "$P/"
cat > "$P/VERSAO" <<V
versao=$VERSAO_COMPLETA
nova-report=$(rev "$ENGINE")
V
(cd "$P" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
chmod -R u=rwX,go=rX "$P"
tar -C "$PALCO" --owner=0 --group=0 -czf "$SAIDA/$NOME.tar.gz" "$NOME"
(cd "$SAIDA" && sha256sum "$NOME.tar.gz" > "$NOME.tar.gz.sha256")
echo "Pacote: $SAIDA/$NOME.tar.gz"
