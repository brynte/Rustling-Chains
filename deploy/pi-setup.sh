#!/bin/sh
# Körs på Pi:n av deploy-pi.sh (utan sudo): packa upp, skapa databas och
# hemligheter första gången, och starta om tjänsten.
set -eu
umask 077
cd ~/rustlingchains
rm -rf new
mkdir new
tar -xzf deploy/rustlingchains-pi.tar.gz -C new
rm deploy/rustlingchains-pi.tar.gz

secret() { head -c 48 /dev/urandom | base64 | tr -d '/+=\n' | cut -c1-"$1"; }

# Egen databas och egen roll utan andra rättigheter. Hemligheterna finns bara i .env här.
if [ ! -f .env ]; then
  PW=$(secret 32)
  if [ "$(psql -d postgres -Atc "select 1 from pg_roles where rolname='rustlingchains'")" = 1 ]; then
    echo "Rollen rustlingchains finns redan men .env saknas; avbryter." >&2
    exit 1
  fi
  echo "create role rustlingchains login password '$PW'" | psql -q -d postgres -v ON_ERROR_STOP=1
  createdb -O rustlingchains rustlingchains
  cat > .env.tmp <<ENV
DATABASE_URL=postgres://rustlingchains:$PW@127.0.0.1:5432/rustlingchains
FRONTEND_PATH=/home/brynte/rustlingchains/web
ROCKET_ADDRESS=127.0.0.1
ROCKET_PORT=8110
ROCKET_SECRET_KEY=$(head -c 32 /dev/urandom | base64)
ENV
  mv .env.tmp .env
  echo "Skapade databasen rustlingchains och .env."
fi

# Variabeln hette FLUTTER_PATH när klienten var skriven i Flutter.
sed -i "s/^FLUTTER_PATH=/FRONTEND_PATH=/" .env

rm -rf old
mkdir old
[ ! -d bin ] || mv bin old/bin
[ ! -d web ] || mv web old/web
mv new/bin bin
mv new/web web
rmdir new

# Bara första gången: finns det redan en admin rörs inga lösenord.
ADMINS=0
if [ "$(psql -d rustlingchains -Atc "select to_regclass('\"user\"') is not null")" = t ]; then
  ADMINS=$(psql -d rustlingchains -Atc 'select count(*) from "user" where admin')
fi
if [ "$ADMINS" = 0 ]; then
  PW=$(secret 20)
  printf %s "$PW" | bin/create_admin brynte
  printf 'Sajt: https://rustlingchains.levandevideo.se\nAnvändare: brynte\nLösenord: %s\n' "$PW" > inlogg.txt
  echo "Adminkontot ligger i ~/rustlingchains/inlogg.txt."
fi

if ! systemctl is-enabled rustlingchains >/dev/null 2>&1; then
  echo "Tjänsten finns inte än: kör  sudo sh ~/rustlingchains/deploy/pi-install.sh  på Pi:n."
  exit 0
fi
# Tjänsten körs som brynte och systemd startar den igen (Restart=always).
pid=$(systemctl show -p MainPID --value rustlingchains)
[ "$pid" = 0 ] || kill "$pid"
sleep 6
for i in $(seq 15); do
  curl -fsS -m 2 -o /dev/null http://127.0.0.1:8110/ 2>/dev/null && { echo "rustlingchains är igång."; exit 0; }
  sleep 2
done
echo "rustlingchains kom inte upp:" >&2
journalctl -u rustlingchains -n 15 --no-pager -q >&2
exit 1
