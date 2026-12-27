# AGENTS.md — fuji-transfer

Retningslinjer for agenter/sesjoner som jobber i dette repoet.

## Struktur

- `crates/fuji-sys` — FFI mot libfuji (C). Bygger `libfuji/` (submodule: libfuji + libpict + fp) statisk med `cc`. C-shim i `c/shim.c` implementerer frontend-hooks og layout-sikre accessorer — **repliker aldri C-struct-layout i Rust**; `PtpRuntime`/`PtpObjectInfo`/`PtpArray` er opake.
- `crates/fuji-core` — trygt lag (`Camera`). Blokkerende kall; cancel via `Camera::cancel`.
- `crates/fujicli` — protokoll-CLI (`connect|list|thumb|download|fetch-all`), testverktøy mot vcam og ekte kamera.
- `src-tauri` + SvelteKit-frontend (`src/`) — GUI (M3+). Frontend bygger til `src-tauri/dist` via adapter-static.

## Submodule

`libfuji/` er en git-submodule. Etter `git clone`: `git submodule update --init --recursive` (trekker libpict). Host-miljøer uten SSH-nøkler: `git config --global url."https://github.com/".insteadOf "git@github.com:"` før submodule-oppdatering.

## Testing mot vcam (mock-kamera)

vcam bygger i containeren (se `/opt/data/tools/vcam`, bygget med lokale deps i `/opt/data/tools/deps`):

```sh
/opt/data/tools/vcam/build/vcam fuji_x_t2 tcp --ip 127.0.0.1 --fs <card-dir>
```

**Kritisk:** vcam aksepterer bare ÉN klient-sesjon per serverinstans — pkill + restart server mellom hvert CLI-kall (`pkill -x vcam`). Test-kort-mappe: `/opt/data/cache/scratch/vcam-card` (DCIM/100_FUJI med 2 JPEG + 1 RAF; regenereres med `/opt/data/cache/scratch/make-card.py`).

```sh
cargo run -p fujicli -- list 127.0.0.1
cargo run -p fujicli -- fetch-all 127.0.0.1 <utdir>
```

## Kvalitetsport

- `cargo build -p fujicli` må være grønn (bygges i containeren).
- `npm run check && npm run build` for frontend.
- `cargo check -p fuji-transfer` trenger GTK-headere — kjøres i CI (ubuntu med libwebkit2gtk-4.1-dev) eller på Mac, ikke i containeren.
- Commit-meldinger på norsk, `git commit -F <fil>` (aldri inline -m med spesialtegn).
