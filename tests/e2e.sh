#!/usr/bin/env bash
# Teste ponta a ponta contra um servidor em execução.
# Uso: BASE=http://127.0.0.1:18080 ADMIN_USER=admin ADMIN_PASSWORD=... DELIVERY_DIR=... tests/e2e.sh
# Requer: curl, python3, e o repositório irmão ../nova-report (exemplo vendas_por_regiao + vendas.db).
set -euo pipefail

BASE=${BASE:-http://127.0.0.1:8080}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
EXAMPLES="$ROOT/../nova-report/examples"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
RUN=$(date +%s)$RANDOM   # sufixo único: o roteiro pode rodar várias vezes no mesmo banco
PASS=0
FAIL=0

ok()   { PASS=$((PASS+1)); echo "  ok   $1"; }
fail() { FAIL=$((FAIL+1)); echo "  FAIL $1"; }
# check <descrição> <status esperado> <status obtido>
check() { if [[ "$2" == "$3" ]]; then ok "$1"; else fail "$1 (esperado $2, obtido $3)"; fi; }
json()  { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)"; }

req() { # req <método> <caminho> [corpo] [token] -> grava $TMP/body, imprime status
  local m=$1 p=$2 body=${3:-} tok=${4:-${TOKEN:-}}
  local args=(-s -o "$TMP/body" -w '%{http_code}' -X "$m" "$BASE$p" -H 'Content-Type: application/json')
  [[ -n "$tok" ]] && args+=(-H "Authorization: Bearer $tok")
  [[ -n "$body" ]] && args+=(--data-binary "$body")
  curl "${args[@]}"
}

echo "== aguardando servidor em $BASE"
for _ in $(seq 1 60); do curl -sf "$BASE/health/ready" >/dev/null && break; sleep 1; done
check "health/ready" 200 "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/health/ready")"

echo "== autenticação"
check "sem token -> 401" 401 "$(req GET /api/v1/reports '' '')"
check "senha errada -> 401" 401 "$(req POST /api/v1/auth/login '{"username":"admin","password":"errada-errada"}' '')"
LOGIN=$(python3 -c 'import json,os;print(json.dumps({"username":os.environ["ADMIN_USER"],"password":os.environ["ADMIN_PASSWORD"]}))')
check "login admin" 200 "$(req POST /api/v1/auth/login "$LOGIN" '')"
TOKEN=$(json 'd["access_token"]' < "$TMP/body")
check "token adulterado -> 401" 401 "$(req GET /api/v1/auth/me '' "${TOKEN}x")"
check "auth/me" 200 "$(req GET /api/v1/auth/me)"

echo "== fontes de dados (segredo cifrado, somente escrita)"
DS=$(python3 -c "import json;print(json.dumps({'name':'VENDAS_$RUN','description':'SQLite de exemplo','profile':{'provider':'sqlite','path':'$EXAMPLES/vendas.db'},'secret':'segredo-que-nao-volta'}))")
check "criar fonte" 201 "$(req POST /api/v1/data-sources "$DS")"
DS_ID=$(json 'd["id"]' < "$TMP/body")
if grep -q 'segredo-que-nao-volta' "$TMP/body"; then fail "segredo vazou na resposta"; else ok "segredo não retorna"; fi
check "has_secret=true" True "$(json 'd["has_secret"]' < "$TMP/body")"
check "nome duplicado -> 409" 409 "$(req POST /api/v1/data-sources "$DS")"
BAD_CS='{"name":"X","profile":{"provider":"postgres","connectionString":"host=a;Password=123"}}'
check "senha em connectionString -> 400" 400 "$(req POST /api/v1/data-sources "$BAD_CS")"
BAD_FIELD='{"name":"X","profile":{"provider":"postgres","connection_string":"host=a;Password=123"}}'
check "campo desconhecido no profile -> 400" 400 "$(req POST /api/v1/data-sources "$BAD_FIELD")"

echo "== publicação de relatório"
python3 - "$EXAMPLES/vendas_por_regiao.nrep" "$TMP" "$RUN" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
managed = json.loads(json.dumps(d))
for ds in managed["dataSources"]:
    ds["connectionRef"] = "VENDAS_" + sys.argv[3]; ds.get("options", {}).pop("path", None)
json.dump({"name": "Vendas por Região " + sys.argv[3], "folder": "/Comercial/Mensal", "description": "exemplo", "content": managed},
          open(sys.argv[2] + "/managed.json", "w"))
json.dump({"name": "Inseguro", "folder": "/", "content": d}, open(sys.argv[2] + "/inline.json", "w"))
leak = json.loads(json.dumps(managed)); leak["dataSources"][0]["connectionStringRef"] = "NOVA_MASTER_KEY"
json.dump({"name": "Vazamento", "folder": "/", "content": leak}, open(sys.argv[2] + "/leak.json", "w"))
PY
check "fonte inline (lê arquivo local) -> 422" 422 "$(req POST /api/v1/reports "$(cat "$TMP/inline.json")")"
check "connectionStringRef (lê env) -> 422" 422 "$(req POST /api/v1/reports "$(cat "$TMP/leak.json")")"
check ".nrep malformado -> 422" 422 "$(req POST /api/v1/reports '{"name":"x","content":{"meta":1}}')"
check "pasta com .. -> 400" 400 "$(req POST /api/v1/reports '{"name":"x","folder":"/a/../b","content":{}}')"
check "publicar relatório gerenciado" 201 "$(req POST /api/v1/reports "$(cat "$TMP/managed.json")")"
REPORT_ID=$(json 'd["id"]' < "$TMP/body")

echo "== catálogo"
check "catálogo raiz" 200 "$(req GET '/api/v1/catalog?folder=/')"
check "subpasta /Comercial listada" "['/Comercial']" "$(json 'd["folders"]' < "$TMP/body")"
check "busca q=regi" 200 "$(req GET "/api/v1/reports?q=regi%C3%A3o%20$RUN")"
check "busca encontra 1" 1 "$(json 'len(d)' < "$TMP/body")"
check "busca com curinga % não casa tudo" 200 "$(req GET '/api/v1/reports?q=%25')"
check "busca % retorna 0" 0 "$(json 'len(d)' < "$TMP/body")"
check "parâmetros do relatório" 200 "$(req GET "/api/v1/reports/$REPORT_ID/parameters")"

echo "== execução (engine nova-report)"
RENDER='{"format":"pdf","parameters":{"data_inicio":"2024-01-01","data_fim":"2024-12-31"}}'
code=$(curl -s -o "$TMP/out.pdf" -w '%{http_code}' -X POST "$BASE/api/v1/reports/$REPORT_ID/render" \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' --data-binary "$RENDER")
check "render PDF" 200 "$code"
check "arquivo é PDF" "%PDF" "$(head -c 4 "$TMP/out.pdf")"
code=$(curl -s -o "$TMP/out.xlsx" -w '%{http_code}' -X POST "$BASE/api/v1/reports/$REPORT_ID/render" \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  --data-binary '{"format":"xlsx","parameters":{"data_inicio":"2024-01-01","data_fim":"2024-12-31"}}')
check "render XLSX" 200 "$code"
check "arquivo é ZIP/XLSX" "PK" "$(head -c 2 "$TMP/out.xlsx")"
check "formato inválido -> 400" 400 "$(req POST "/api/v1/reports/$REPORT_ID/render" '{"format":"exe"}')"

echo "== versionamento e concorrência otimista"
UPD=$(python3 -c "import json;d=json.load(open('$TMP/managed.json'));print(json.dumps({'content':d['content'],'expected_version':1}))")
check "nova versão" 200 "$(req PATCH "/api/v1/reports/$REPORT_ID" "$UPD")"
check "versão = 2" 2 "$(json 'd["version"]' < "$TMP/body")"
check "conflito de versão -> 409" 409 "$(req PATCH "/api/v1/reports/$REPORT_ID" "$UPD")"
check "histórico" 200 "$(req GET "/api/v1/reports/$REPORT_ID/versions")"
check "2 versões" 2 "$(json 'len(d)' < "$TMP/body")"

echo "== RBAC"
check "criar usuário browser" 201 "$(req POST /api/v1/users '{"username":"leitor_'"$RUN"'","password":"leitor-senha-123","roles":["browser"]}')"
LEITOR_ID=$(json 'd["id"]' < "$TMP/body")
check "senha curta -> 400" 400 "$(req POST /api/v1/users '{"username":"fraco","password":"123"}')"
check "papel inexistente -> 400" 400 "$(req POST /api/v1/users '{"username":"y","password":"senha-longa-123","roles":["root"]}')"
req POST /api/v1/auth/login '{"username":"LEITOR_'"$RUN"'","password":"leitor-senha-123"}' '' >/dev/null
LT=$(json 'd["access_token"]' < "$TMP/body")
check "browser lista relatórios" 200 "$(req GET /api/v1/reports '' "$LT")"
check "browser não publica -> 403" 403 "$(req POST /api/v1/reports "$(cat "$TMP/managed.json")" "$LT")"
check "browser não vê fontes -> 403" 403 "$(req GET /api/v1/data-sources '' "$LT")"
check "browser não lista usuários -> 403" 403 "$(req GET /api/v1/users '' "$LT")"
check "browser não se promove -> 403" 403 "$(req PATCH "/api/v1/users/$LEITOR_ID" '{"roles":["admin"]}' "$LT")"
check "browser executa" 200 "$(req POST "/api/v1/reports/$REPORT_ID/render" "$RENDER" "$LT")"
check "browser vê só as próprias execuções" 200 "$(req GET /api/v1/executions '' "$LT")"
check "1 execução do browser" 1 "$(json 'len(d)' < "$TMP/body")"
ADMIN_ID=$(TOKEN=$TOKEN req GET /api/v1/auth/me >/dev/null; json 'd["user"]["id"]' < "$TMP/body")
check "não remove último admin -> 409" 409 "$(req PATCH "/api/v1/users/$ADMIN_ID" '{"is_active":false}')"
check "desativar browser" 200 "$(req PATCH "/api/v1/users/$LEITOR_ID" '{"is_active":false}')"
check "token de usuário desativado -> 401 imediato" 401 "$(req GET /api/v1/reports '' "$LT")"

echo "== assinaturas e agendador"
SUB=$(python3 -c "import json;print(json.dumps({'report_id':'$REPORT_ID','cron_expression':'* * * * *','timezone':'America/Sao_Paulo','format':'csv','parameters':{'data_inicio':'2024-01-01','data_fim':'2024-12-31'},'delivery_kind':'file','delivery_config':{'path':'comercial'}}))")
check "cron inválido -> 400" 400 "$(req POST /api/v1/subscriptions "$(echo "$SUB" | sed 's/\* \* \* \* \*/0 8 * */')")"
check "path traversal na entrega -> 400" 400 "$(req POST /api/v1/subscriptions "$(echo "$SUB" | sed 's/comercial/..\/..\/etc/')")"
check "email sem SMTP -> 400" 400 "$(req POST /api/v1/subscriptions "$(echo "$SUB" | sed 's/"file"/"email"/')")"
check "criar assinatura (a cada minuto)" 201 "$(req POST /api/v1/subscriptions "$SUB")"
SUB_ID=$(json 'd["id"]' < "$TMP/body")
echo "  ... aguardando o agendador (até 75s)"
for _ in $(seq 1 25); do
  sleep 3
  req GET "/api/v1/subscriptions/$SUB_ID" >/dev/null
  [[ "$(json 'd["last_status"]' < "$TMP/body")" != "None" ]] && break
done
check "assinatura executada" succeeded "$(json 'd["last_status"]' < "$TMP/body")"
if [[ -n "${DELIVERY_DIR:-}" ]] && ls "$DELIVERY_DIR"/comercial/*.csv >/dev/null 2>&1; then ok "CSV entregue em disco"; else fail "CSV não encontrado em ${DELIVERY_DIR:-?}/comercial"; fi
check "log de execução da assinatura" 200 "$(req GET "/api/v1/executions?report_id=$REPORT_ID")"
check "origem subscription registrada" True "$(json "any(e['source']=='subscription' and e['status']=='succeeded' for e in d)" < "$TMP/body")"
check "parâmetros não logados por padrão (LGPD)" True "$(json "all(e['parameters'] is None for e in d)" < "$TMP/body")"
check "excluir assinatura" 204 "$(req DELETE "/api/v1/subscriptions/$SUB_ID")"

echo "== limpeza"
check "fonte em uso pode ser excluída (relatório falha na execução, não no banco)" 204 "$(req DELETE "/api/v1/data-sources/$DS_ID")"
check "execução sem fonte -> 422" 422 "$(req POST "/api/v1/reports/$REPORT_ID/render" "$RENDER")"
check "excluir relatório" 204 "$(req DELETE "/api/v1/reports/$REPORT_ID")"

echo
echo "resultado: $PASS ok, $FAIL falha(s)"
[[ $FAIL -eq 0 ]]
