# Fuji Transfer

Tauri-app for macOS som kobler til et Fujifilm X-T1 over WiFi, lister alle bildene på kortet og overfører dem til Mac-en.

**Status: WIP — milepæl M1 (protokoll-spike).** Se [PLAN.md](PLAN.md) for undersøkelse, arkitektur og milepæler.

## Hvorfor

X-T1 (2014) har Fujis gamle WiFi-protokoll. Appene fra Fuji er upopulære, og macOS kan ikke se kameraet over WiFi (Image Capture støtter ikke Fujis varianter av PTP/IP). Dette repoet bygger en liten, rask mac-app på toppen av reverse-engineered protokollkode.

## Grunnmur

- [libfuji](https://github.com/petabyt/libfuji) (C, MIT) — reverse-engineert Fujifilm-protokoll (WiFi/USB/BLE). Støtter X-T1 eksplisitt. Submodule (trekker libpict med).
- [vcam](https://github.com/petabyt/vcam) (LGPL, kun dev/CI) — kamera-emulator slik at vi kan teste hele protokollflyten uten hardware.

## Utvikling

```bash
git clone --recurse-submodules <repo-url>
npm install
npm run tauri dev
```

Krever Rust (rustup) og Xcode Command Line Tools.

## Lisens

MIT — se [LICENSE](LICENSE). libfuji og libpict følger sine egne MIT-lisenser.
