# NovaReport Server: instalação em VPS

Pacote nativo (sem Docker): binário, portal web, PostgreSQL do sistema, serviço systemd, backup diário e,
opcionalmente, nginx com HTTPS.

## Requisitos
- Debian 12+ ou Ubuntu 22.04+, x86_64, com systemd e acesso root.
- Internet liberada na VPS para o `apt` e, com HTTPS, para o Let's Encrypt.
- Para publicar na internet: um domínio com DNS apontando para a VPS e as portas 80 e 443 abertas
  (no firewall da VPS **e** no painel do provedor).
- Memória e CPU dependem dos relatórios. O consumo não foi medido; valide com os relatórios reais.

## Instalar
Copie o `.tar.gz` e o `.sha256` para a VPS e, nela:
```bash
sha256sum -c nova-report-server-*.tar.gz.sha256
tar xzf nova-report-server-*.tar.gz
cd nova-report-server-*/

# Publicado com HTTPS (informar --email significa aceitar os termos do Let's Encrypt)
sudo ./instalar.sh --dominio relatorios.empresa.com --email ti@empresa.com

# Ou somente local, com acesso por túnel SSH
sudo ./instalar.sh
```
Sem domínio, o servidor não é exposto: HTTP puro na internet enviaria senhas e tokens em texto claro.
É possível rodar de novo depois, com `--dominio`, para publicar.

**Logo após instalar:**
1. `sudo cat /root/nova-report-admin.txt`: entre no portal, troque a senha no perfil e apague o arquivo.
2. Copie a `NOVA_MASTER_KEY` de `/etc/nova-report/nova-report.env` para um cofre fora da VPS. Sem ela, as senhas
   das fontes de dados não podem ser recuperadas, nem com backup do banco.
3. Configure a cópia dos backups para fora da VPS.

## Onde fica cada coisa
| Item | Local |
| :--- | :--- |
| Configuração e segredos | `/etc/nova-report/nova-report.env` (0600 root) |
| Programa (3 últimas versões) | `/opt/nova-report/versoes/`, em uso: `/opt/nova-report/atual` |
| Fontes dos relatórios | `/opt/nova-report/fontes` |
| Entregas por arquivo | `/var/lib/nova-report/entregas` |
| Arquivos SQLite/CSV/JSON | `/var/lib/nova-report/dados` |
| Backups do banco (14 dias) | `/var/backups/nova-report` |
| nginx | `/etc/nginx/conf.d/nova-report.conf` (regravado ao rodar o instalador com `--dominio`) |

## Operação
```bash
systemctl status nova-report
journalctl -u nova-report -f
sudo systemctl restart nova-report          # após editar a configuração
sudo nova-report-backup                     # backup imediato
systemctl list-timers nova-report-backup
```
- **Fontes tipográficas:** uma VPS não traz Arial, Calibri etc. Sem a fonte usada no relatório, o texto sai em outra
  família. Copie os `.ttf`/`.otf` (com licença para servidor) para `/opt/nova-report/fontes` e reinicie.
- **E-mail:** preencha as `NOVA_SMTP_*` no arquivo de configuração e reinicie.
- **Banco de dados corporativo:** a VPS precisa alcançar as fontes de dados. Prefira VPN; não abra o banco à internet.
- O serviço não acessa `/home` nem `/root` e só grava em `/var/lib/nova-report`.

## Atualizar
Extraia o pacote novo e rode `sudo ./instalar.sh`, sem opções. O instalador faz backup, troca a versão e confere a
saúde do serviço. Há uma breve parada. Se a versão nova não subir, a anterior é reativada.

### Reverter
As migrações de banco só avançam. Se a versão nova já migrou o banco, a anterior não sobe com ele: restaure também o
backup feito antes da atualização (o que foi gravado depois dele se perde).
```bash
ls -1t /opt/nova-report/versoes
sudo systemctl stop nova-report
sudo ln -sfn versoes/<VERSAO_ANTERIOR> /opt/nova-report/atual
# se precisar, restaure o banco (abaixo); depois:
sudo systemctl start nova-report
```

## Restaurar o backup
**Substitui o banco atual.** Para outra VPS, instale o pacote e copie antes a `NOVA_MASTER_KEY` original para o `.env`.
```bash
sudo nova-report-backup                     # guarda o estado atual
sudo systemctl stop nova-report
sudo cat /var/backups/nova-report/<ARQUIVO>.dump | \
  (cd / && sudo -u postgres pg_restore --clean --if-exists --single-transaction -d nova_report)
sudo systemctl start nova-report
```

## Remover
**Apaga dados.** Guarde antes um backup e a `NOVA_MASTER_KEY`.
```bash
sudo systemctl disable --now nova-report nova-report-backup.timer
sudo rm -f /etc/systemd/system/nova-report* /usr/local/sbin/nova-report-backup /etc/nginx/conf.d/nova-report.conf
sudo systemctl daemon-reload
sudo rm -rf /opt/nova-report
# dados, somente se tiver certeza:
(cd / && sudo -u postgres dropdb nova_report && sudo -u postgres dropuser nova_report)
sudo rm -rf /etc/nova-report /var/lib/nova-report /var/lib/nova-report-acme
```
