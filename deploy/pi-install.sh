#!/bin/sh
# Rotstegen på Pi:n, en gång (efter deploy-pi.sh). Går att köra om, t.ex. när
# DNS för rustlingchains.levandevideo.se har börjat peka på Pi:n:
#   sudo sh ~/rustlingchains/deploy/pi-install.sh
set -eu
HOST=rustlingchains.levandevideo.se
SITE=/etc/nginx/sites-available/rustlingchains
cd /home/brynte/rustlingchains/deploy
cp rustlingchains.service /etc/systemd/system/rustlingchains.service
systemctl daemon-reload
systemctl enable rustlingchains
systemctl restart rustlingchains

# Skriv inte över en konfiguration som certbot redan har lagt till 443 i.
if [ ! -f "$SITE" ] || ! grep -q ssl_certificate "$SITE"; then
  cp nginx-rustlingchains.conf "$SITE"
fi
ln -sf "$SITE" /etc/nginx/sites-enabled/rustlingchains
if ! nginx -t; then
  rm /etc/nginx/sites-enabled/rustlingchains
  echo "nginx-ändringen återställd." >&2
  exit 1
fi
systemctl reload nginx

if ! certbot --nginx -d "$HOST" --redirect --non-interactive --keep-until-expiring; then
  echo "Inget certifikat än: pekar DNS för $HOST hit? Kör skriptet igen om en stund."
fi
sleep 3
curl -fsS -o /dev/null http://127.0.0.1:8110/ && echo "Rustling Chains är igång på Pi:n."
