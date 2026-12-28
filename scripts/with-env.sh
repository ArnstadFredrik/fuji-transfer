#!/bin/sh
# Laster .env (NPM_TOKEN m.m.) inn i miljøet før kommandoen kjøres.
# Brukes av npm-scriptene slik at npm install av den private
# @arnstadfredrik/bilde-ui-pakken autentiserer mot GitHub Packages.
#
#   npm run tauri dev   → .env lastes automatisk
#   npm install         → kjør via denne: sh scripts/with-env.sh npm install
set -a
if [ -f .env ]; then
	. ./.env
fi
set +a
exec "$@"
