#!/bin/sh
# Bygg här, lägg allt på Pi:n i ~/rustlingchains och starta om.
# Första gången: kör också  sudo sh ~/rustlingchains/deploy/pi-install.sh  på Pi:n.
set -eu
cd "$(dirname "$0")/.."
PI="${PI:-pi.levandevideo.se}"
deploy/build-pi.sh
ssh "$PI" 'mkdir -p ~/rustlingchains/deploy'
scp -q deploy/pi/rustlingchains-pi.tar.gz deploy/pi-install.sh deploy/pi-setup.sh \
  deploy/rustlingchains.service deploy/nginx-rustlingchains.conf "$PI:rustlingchains/deploy/"
ssh "$PI" 'sh ~/rustlingchains/deploy/pi-setup.sh'
