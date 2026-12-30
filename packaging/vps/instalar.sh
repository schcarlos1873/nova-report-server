#!/usr/bin/env bash
# Instala ou atualiza o NovaReport Server em Debian/Ubuntu (x86_64). Pode ser executado de novo sem perder dados.
set -euo pipefail
umask 022

uso() {
  cat <<'HELP'
Uso: sudo ./instalar.sh [--dominio HOST --email EMAIL] [--porta N]

  --dominio HOST   publica em https://HOST com nginx e certificado Let's Encrypt
                   (o DNS precisa apontar para esta VPS e as portas 80/443 devem estar abertas)
  --email EMAIL    contato do certificado; ao informar, você aceita os termos do Let's Encrypt
  --porta N        porta local do servidor (padrão 8080; só na primeira instalação)

Sem --dominio, o servidor fica acessível só em 127.0.0.1 (use um túnel SSH).
Para atualizar, execute o instalar.sh do pacote novo, sem opções.
HELP
}
passo() { echo; echo "== $*"; }
aviso() { echo "AVISO: $*" >&2; }
erro()  { echo "ERRO: $*" >&2; exit 1; }

DOMINIO='' EMAIL='' PORTA=8080
while (($#)); do
  case "$1" in
    --dominio|--email|--porta)
      [[ -n ${2:-} ]] || erro "$1 exige um valor"
      case "$1" in --dominio) DOMINIO=${2,,} ;; --email) EMAIL=$2 ;; --porta) PORTA=$2 ;; esac
      shift 2 ;;
    -h|--help) uso; exit 0 ;;
    *) uso >&2; exit 2 ;;
  esac
done

PACOTE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
BASE=/opt/nova-report
CONF=/etc/nova-report
ENVF=$CONF/nova-report.env
DADOS=/var/lib/nova-report
CRED=/root/nova-report-admin.txt
BANCO=nova_report
SITE=/etc/nginx/conf.d/nova-report.conf

passo "Verificações"
[[ $EUID -eq 0 ]] || erro "execute como root (sudo)"
[[ $(uname -m) == x86_64 ]] || erro "este pacote é só para x86_64"
[[ -d /run/systemd/system ]] || erro "systemd não está em execução"
command -v apt-get >/dev/null || erro "sistema não suportado: requer Debian ou Ubuntu"
[[ $PORTA =~ ^[1-9][0-9]{3,4}$ ]] || erro "porta inválida: $PORTA"
((PORTA >= 1024 && PORTA <= 65535)) || erro "porta inválida: $PORTA (use 1024 a 65535)"
if [[ -n $DOMINIO ]]; then
  [[ $DOMINIO =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ && $DOMINIO == *.* ]] || erro "domínio inválido: $DOMINIO"
  [[ $EMAIL == *@*.* ]] || erro "--dominio exige --email"
fi
(cd "$PACOTE" && sha256sum --quiet -c SHA256SUMS) || erro "pacote corrompido ou alterado (SHA256SUMS)"
VERSAO=$(sed -n 's/^versao=//p' "$PACOTE/VERSAO")
if [[ ! -f $ENVF ]] && ss -Hltn "sport = :$PORTA" | grep -q .; then
  erro "a porta $PORTA já está em uso; escolha outra com --porta"
fi
echo "Versão $VERSAO"

passo "Dependências"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
PKGS=(postgresql postgresql-client openssl curl ca-certificates)
[[ -z $DOMINIO ]] || PKGS+=(nginx certbot)
apt-get install -y -q "${PKGS[@]}"
systemctl enable --now postgresql

sql() { (cd / && runuser -u postgres -- psql -v ON_ERROR_STOP=1 -qAtX "$@"); }
for _ in $(seq 1 30); do sql -c 'select 1' >/dev/null 2>&1 && break; sleep 1; done
sql -c 'select 1' >/dev/null || erro "PostgreSQL não respondeu"

passo "Usuário e pastas"
id nova-report >/dev/null 2>&1 || useradd --system --user-group --home-dir "$DADOS" --no-create-home --shell /usr/sbin/nologin nova-report
install -d -m 755 "$BASE" "$BASE/versoes" "$BASE/fontes"
install -d -m 700 "$CONF" /var/backups/nova-report
install -d -m 750 -o nova-report -g nova-report "$DADOS" "$DADOS/entregas" "$DADOS/dados"

passo "Configuração e banco"
NOVO=0
existe_banco=$(sql -c "select 1 from pg_database where datname='$BANCO'")
if [[ ! -f $ENVF ]]; then
  # Gerar outra chave mestra sobre um banco existente tornaria ilegíveis as senhas das fontes.
  [[ -z $existe_banco ]] || erro "o banco '$BANCO' existe, mas $ENVF não. Restaure esse arquivo (com a NOVA_MASTER_KEY original) antes de continuar"
  NOVO=1
  pg_porta=$(sql -c 'show port')
  cpus=$(nproc)
  tmp=$(mktemp "$CONF/.env.XXXXXX")   # mktemp cria com modo 600
  cat > "$tmp" <<ENV
# NovaReport Server. Contém segredos: mantenha 0600 root.
# Todas as variáveis: docs/CONFIGURACAO.md do projeto. Após editar: systemctl restart nova-report
DATABASE_URL=postgres://nova_report:$(openssl rand -hex 24)@127.0.0.1:$pg_porta/$BANCO
NOVA_BIND_ADDR=127.0.0.1:$PORTA
NOVA_JWT_SECRET=$(openssl rand -hex 48)
# GUARDE UMA CÓPIA FORA DESTA VPS: sem esta chave, as senhas das fontes de dados não podem ser recuperadas.
NOVA_MASTER_KEY=$(openssl rand -base64 32)
NOVA_ADMIN_USER=admin
NOVA_ADMIN_PASSWORD=$(openssl rand -hex 12)
NOVA_WEB_DIR=$BASE/atual/web
NOVA_FONTS_DIRS=$BASE/fontes
NOVA_DELIVERY_DIR=$DADOS/entregas
NOVA_MAX_CONCURRENT_RENDERS=$((cpus < 4 ? cpus : 4))
RUST_LOG=info,sqlx=warn

# Entrega por e-mail (opcional)
#NOVA_SMTP_HOST=smtp.empresa.com
#NOVA_SMTP_PORT=587
#NOVA_SMTP_SECURITY=starttls
#NOVA_SMTP_USER=
#NOVA_SMTP_PASSWORD=
#NOVA_SMTP_FROM=relatorios@empresa.com
#NOVA_SMTP_ALLOWED_DOMAINS=empresa.com

# Arquivos e imagens citados dentro do .nrep (vazio = bloqueado)
#NOVA_LOCAL_RESOURCE_ROOTS=$DADOS/dados
#NOVA_IMAGE_URL_ALLOWED_HOSTS=imagens.empresa.com.br

# Componente embutido em outro sistema
#NOVA_CORS_ORIGINS=https://erp.empresa.com
ENV
  mv -- "$tmp" "$ENVF"
fi
valor() { sed -n "s/^$1=//p" "$ENVF" | tail -1; }

if [[ -z $existe_banco ]]; then
  senha=$(valor DATABASE_URL | sed -E 's#^postgres://nova_report:([^@]*)@.*#\1#')
  [[ $senha =~ ^[0-9a-f]{48}$ ]] || erro "banco '$BANCO' ausente e DATABASE_URL não é a gerada por este instalador"
  # A senha vai por stdin para não aparecer na lista de processos.
  if [[ -z $(sql -c "select 1 from pg_roles where rolname='nova_report'") ]]; then acao=CREATE; else acao=ALTER; fi
  sql <<<"$acao ROLE nova_report LOGIN PASSWORD '$senha';"
  sql -c "CREATE DATABASE $BANCO OWNER nova_report ENCODING 'UTF8' TEMPLATE template0"
  sql -c "REVOKE ALL ON DATABASE $BANCO FROM PUBLIC"
fi
PORTA=$(valor NOVA_BIND_ADDR); PORTA=${PORTA##*:}

passo "Arquivos do programa"
install -m 755 "$PACOTE/arquivos/nova-report-backup" /usr/local/sbin/nova-report-backup
ANTERIOR=$(readlink "$BASE/atual" || true)
if [[ -n $ANTERIOR ]]; then
  echo "Backup antes da atualização: $(/usr/local/sbin/nova-report-backup)"
fi
DEST=versoes/$VERSAO-$(date +%Y%m%d%H%M%S)
install -d -m 755 "$BASE/$DEST"
cp -r --no-preserve=ownership "$PACOTE/nova-report-server" "$PACOTE/web" "$PACOTE/VERSAO" "$PACOTE/THIRD_PARTY.md" "$BASE/$DEST/"
install -m 644 "$PACOTE"/arquivos/*.service "$PACOTE"/arquivos/*.timer /etc/systemd/system/
ativar() { ln -sfn "$1" "$BASE/.atual" && mv -T "$BASE/.atual" "$BASE/atual"; }

passo "Serviço"
systemctl daemon-reload
systemctl stop nova-report 2>/dev/null || true
ativar "$DEST"
systemctl enable -q nova-report nova-report-backup.timer
# reset-failed: sem ele, as quedas de uma versão ruim esgotam o limite de reinícios e bloqueiam o start seguinte.
iniciar() { systemctl reset-failed nova-report 2>/dev/null || true; systemctl start nova-report || true; }
pronto() {
  for _ in $(seq 1 60); do
    curl -fs -o /dev/null "http://127.0.0.1:$PORTA/health/ready" && return 0
    # Processo caindo em sequência: não adianta esperar o prazo inteiro.
    (($(systemctl show -p NRestarts --value nova-report) < 3)) || return 1
    sleep 1
  done
  return 1
}
iniciar
if ! pronto; then
  journalctl -u nova-report -n 40 --no-pager >&2 || true
  if [[ -n $ANTERIOR ]]; then
    systemctl stop nova-report || true
    ativar "$ANTERIOR"
    iniciar
    rm -rf -- "${BASE:?}/$DEST"
    pronto && erro "a versão nova não subiu; a anterior foi reativada"
    erro "a versão nova não subiu e a anterior também não (provável migração de banco já aplicada). Veja 'Reverter' no INSTALACAO.md"
  fi
  erro "o serviço não ficou pronto; corrija a causa acima e execute de novo"
fi
systemctl start nova-report-backup.timer
echo "Serviço no ar em 127.0.0.1:$PORTA"

# A senha inicial só serve no primeiro start: sai do ambiente do serviço e fica em arquivo só do root.
if grep -q '^NOVA_ADMIN_PASSWORD=.' "$ENVF" && [[ $(sql -d "$BANCO" -c 'select count(*) from users') -gt 0 ]]; then
  (umask 077; printf 'usuario: %s\nsenha inicial: %s\n' "$(valor NOVA_ADMIN_USER)" "$(valor NOVA_ADMIN_PASSWORD)" > "$CRED")
  sed -i '/^NOVA_ADMIN_\(USER\|PASSWORD\)=/d' "$ENVF"
  systemctl restart nova-report
  pronto || erro "o serviço não voltou após remover a senha inicial; veja: journalctl -u nova-report"
fi

# Mantém as 3 versões mais recentes.
find "$BASE/versoes" -mindepth 1 -maxdepth 1 -type d -printf '%T@ %p\n' | sort -rn | tail -n +4 | cut -d' ' -f2- |
  while read -r v; do [[ $v == "$BASE/$(readlink "$BASE/atual")" ]] || rm -rf -- "$v"; done

URL=''
if [[ -n $DOMINIO ]]; then
  passo "HTTPS ($DOMINIO)"
  # nginx escuta em IPv6 só se a VPS tiver IPv6 habilitado.
  site() { sed -e "s/@DOMINIO@/$DOMINIO/g" -e "s/@PORTA@/$PORTA/g" | if [[ -e /proc/net/if_inet6 ]]; then sed 's/#IPV6 //'; else sed '/#IPV6/d'; fi; }
  install -d -m 755 /var/lib/nova-report-acme
  if command -v ufw >/dev/null && ufw status | grep -q '^Status: active'; then
    aviso "ufw ativo: confira se 80/tcp e 443/tcp estão liberadas (ufw allow 'Nginx Full')"
  fi
  if [[ ! -e /etc/letsencrypt/live/$DOMINIO/fullchain.pem ]]; then
    site < "$PACOTE/arquivos/nginx-http.conf" > "$SITE"
    nginx -t -q && systemctl enable -q --now nginx && systemctl reload nginx
    certbot certonly --webroot -w /var/lib/nova-report-acme -d "$DOMINIO" -m "$EMAIL" --agree-tos --no-eff-email -n \
      --deploy-hook 'systemctl reload nginx' ||
      erro "certificado não emitido. Confira o DNS de $DOMINIO e as portas 80/443 e execute de novo o mesmo comando. O servidor segue no ar em 127.0.0.1:$PORTA"
  fi
  cat "$PACOTE/arquivos/nginx-http.conf" "$PACOTE/arquivos/nginx-https.conf" | site > "$SITE"
  nginx -t -q
  systemctl enable -q --now nginx
  systemctl reload nginx
  URL=https://$DOMINIO
elif [[ -f $SITE ]]; then
  URL=https://$(sed -n 's/^ *server_name \(.*\);/\1/p' "$SITE" | head -1)
fi

passo "Concluído: versão $VERSAO"
if [[ -n $URL ]]; then echo "Acesso: $URL"
else
  echo "Acesso somente local. Do seu computador: ssh -L $PORTA:127.0.0.1:$PORTA usuario@IP-DA-VPS"
  echo "e abra http://127.0.0.1:$PORTA"
fi
if ((NOVO)); then
  echo
  echo "FAÇA AGORA:"
  echo " 1. Veja a senha inicial:  sudo cat $CRED   (troque-a no portal e apague o arquivo)"
  echo " 2. Copie a NOVA_MASTER_KEY para um cofre fora desta VPS:  sudo grep NOVA_MASTER_KEY $ENVF"
  echo " 3. Leve os backups de /var/backups/nova-report para fora desta VPS"
fi
