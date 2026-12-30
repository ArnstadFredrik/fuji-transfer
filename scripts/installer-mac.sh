#!/bin/bash
# Bygger og installerer Fuji Transfer paa denne Mac-en.
#
#   sh scripts/installer-mac.sh            # bygg hvis ndvendig + installer
#   sh scripts/installer-mac.sh --force    # tvang bygg (rydd ikke cache)
#
# Forutsetninger: .env med NPM_TOKEN (se .env.example), Rust + Node installert.
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAVN="Fuji Transfer"
# Workspace-bygg legger bundlen i repo-rot/target/; src-tauri-target er
# fallback for oppsett uten rot-workspace.
APP_BUNDLE="target/release/bundle/macos/${APP_NAVN}.app"
[ -d "$APP_BUNDLE" ] || APP_BUNDLE="src-tauri/target/release/bundle/macos/${APP_NAVN}.app"
DMG="target/release/bundle/dmg/${APP_NAVN}.dmg"
MAAL="/Applications/${APP_NAVN}.app"

# .env (NPM_TOKEN for den private bilde-ui-pakken)
if [ -f .env ]; then
	set -a
	. ./.env
	set +a
fi

# Bygg hvis .app mangler, eller ved tving: --force-arg, FORCE=1-miljvariabel
# (npm run app:mac:install -- --force)
if [ ! -d "$APP_BUNDLE" ] || [ "${1:-}" = "--force" ] || [ "${FORCE:-}" = "1" ]; then
	echo "Bygger release-bundle (tar noen minutter frste gang)..."
	# Byggnummer (dato + klokkeslett) vises i innstillingene for lokal bygg
	export VITE_BYGG_NR="$(date +%Y%m%d.%H%M)"
	npm run tauri build
else
	echo "Fant eksisterende bundle: $APP_BUNDLE (bruk --force for  bygge p nytt)"
fi

if [ ! -d "$APP_BUNDLE" ]; then
	echo "FEIL: fant ikke $APP_BUNDLE  --  ble bygget?" >&2
	exit 1
fi

# Stopp kjrende instans (LaunchAgent og vanlig visning)
pkill -f "Fuji Transfer" 2>/dev/null || true
sleep 1

# Installer til /Applications
echo "Installerer til $MAAL..."
rm -rf "$MAAL"
cp -R "$APP_BUNDLE" "$MAAL"

# Ad-hoc-signering: lokal bygg uten Apple Developer-identitet
codesign --force --deep --sign - "$MAAL" 2>/dev/null || echo "ADVARSEL: codesign feilet  --  appen kan blokkeres av Gatekeeper."

echo
echo " Ferdig: $MAAL"
echo "   pne med: open \"$MAAL\""
