# Fuji Transfer

Tauri-app for macOS som kobler til et Fujifilm X-T1 over WiFi, lister alle bildene på kortet og overfører dem til Mac-en.

**Status: WIP — milepæl M1 (protokoll-spike).** Se [PLAN.md](PLAN.md) for undersøkelse, arkitektur og milepæler.

## Hvorfor

X-T1 (2014) har Fujis gamle WiFi-protokoll. Appene fra Fuji er upopulære, og macOS kan ikke se kameraet over WiFi (Image Capture støtter ikke Fujis varianter av PTP/IP). Dette repoet bygger en liten, rask mac-app på toppen av reverse-engineered protokollkode.

## Grunnmur

- [bilde-inject](https://github.com/ArnstadFredrik/bilde-inject) — den selvhostede server-webappen denne appen synkroniserer mot (opplasting, vurderingsmeta, previews). API-kontrakten: [docs/api.md](https://github.com/ArnstadFredrik/bilde-inject/blob/main/docs/api.md).
- [@arnstadfredrik/bilde-ui](https://github.com/ArnstadFredrik/bilde-inject/tree/main/ui#readme) — den felles ui-pakken som begge appene bygger på (samme galleri, kort, menyer).
- [libfuji](https://github.com/petabyt/libfuji) (C, MIT) — reverse-engineert Fujifilm-protokoll (WiFi/USB/BLE). Støtter X-T1 eksplisitt. Submodule (trekker libpict med).
- [vcam](https://github.com/petabyt/vcam) (LGPL, kun dev/CI) — kamera-emulator slik at vi kan teste hele protokollflyten uten hardware.

## Installere (macOS)

Last ned `Fuji-Transfer_<versjon>_aarch64.dmg` fra
[Releases](https://github.com/ArnstadFredrik/fuji-transfer/releases), dropp
appen i Programmer — eller bygg og installer selv:

```bash
npm run app:mac:install            # bygg hvis ndvendig + installer
npm run app:mac:install -- --force # tving nytt bygg
```

## Utvikling

```bash
git clone --recurse-submodules https://github.com/ArnstadFredrik/fuji-transfer.git
cd fuji-transfer
cp .env.example .env            # fyll inn NPM_TOKEN (read:packages)
npm install
npm run tauri dev
```

Krever Rust (rustup) og Xcode Command Line Tools. Frontend-komponentene
ligger i den private pakken [`@arnstadfredrik/bilde-ui`](https://github.com/ArnstadFredrik/bilde-inject)
(GitHub Packages) — `NPM_TOKEN` kreves for `npm install`.

## Release

Push en tag (`git tag v0.0.1 && git push origin v0.0.1`) — workflowen
`.github/workflows/release.yml` bygger macOS-bundle og legger DMG + APP-zip
p GitHub Release. Versjonen tas fra taggen.

## Lisens

MIT — se [LICENSE](LICENSE). libfuji og libpict følger sine egne MIT-lisenser.
