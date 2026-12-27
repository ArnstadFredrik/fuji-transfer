# M1-verdict: Rust + libfuji-strategien

**Resultat: VALIDERT.** Hele protokollflyten (tilkobling → galleri-listing → thumbnail → full nedlasting av JPEG + RAF) kjørt ende-til-ende mot [vcam](https://github.com/petabyt/vcam) (mock-kamera, X-T2-modell) i containeren — uten hardware.

## Hva som ble testet

| Operasjon | Resultat | Bevis |
|---|---|---|
| `Camera::connect` (handshake, versjonsprops, galleri-konfig) | ✅ | «Koblet til: X-T2», tilstand = REMOTE_ACCESS(6), DeviceInfo JSON |
| `list_files` | ✅ | 4 objekter med filnavn/størrelse/format (RAF + JPEG gjenkjent) |
| `download` (GetPartialObject 1 MB-chunks) | ✅ | Byte-nøyaktig: JPEG 390684 B (`ff d8 ff e1 …Exif`), RAF 204800 B (`FUJIFILMCCD-RAW`) |
| `fetch-all` (alle filer, hopp over eksisterende) | ✅ | 2 media-filer lastet ned; mapper filtrert |
| `thumbnail` | ✅ | JPEG (SOI-normalisert) |
| Avbrudds-kanal (`shim_set_cancel`) | Bygget inn | libfuji sjekker hooken i oppsetts-/nedlastingsløkker |

## Hvordan

- `crates/fuji-sys`: bygger libfuji + libpict + fp statisk med `cc` (speiler libfuji sitt CMake oppsett, med `no_usb.c` i stedet for libusb — kun WiFi/TCP trengs), pluss en liten C-shim (`c/shim.c`) som implementerer frontend-hookene og eksponerer layout-sikre accessorer. `PtpRuntime`/`PtpObjectInfo`/`PtpArray` holdes opake i Rust.
- `crates/fuji-core`: trygt lag (`Camera` med connect/list/thumbnail/download + progress-callback + cancel).
- `crates/fujicli`: CLI (`connect|list|thumb|download|fetch-all`) for tester mot vcam og ekte X-T1.

## Overraskelser / fallgruver

1. **`fuji_reset_ptp` allokerer `priv`** — tilgang til priv før reset = segfault. Løst med `fuji_ptp_new` (= ptp_new + reset) før transport/ip settes.
2. **vcam tillater én sesjon per serverinstans** — andre tilkobling henger i libfuji sitt WAIT_FOR_ACCESS-loop (den venter på «OK»-trykk som vcam bare emulerer første gang). Testing må derfor restarte serveren mellom CLI-kall. På ekte hardware løser brukerens OK-trykk det samme loopet.
3. **WAIT_FOR_ACCESS-loopen i libfuji har ingen timeout eller cancel-sjekk** — app-laget (M3) må ha egen ytre timeout rundt `connect`.
4. **Thumbnails kan ha en container-header før JPEG-data** (12 B i vcam-emulasjonen; en del real-Fuji-varianter også) — SOI-normalisering (`ff d8 ff`-søk) i `Camera::thumbnail`.
5. **Mappelister kommer som objekter** (obj_format 0x3001) — filtreres i listing/nedlasting.

## M2-funn (ekte X-T1, 2026-12-27)

- Tilkobling til ekte X-T1 fungerer: handshake, versjonsprops, gallerimodus (DF01=11, `REMOTE_IMG_VIEW`), RemoteVersion 0x20001.
- **X-T1 rapporterer ObjectCount (D222) = 0** i events — ulikt X-T2-emulasjonen (D222=123). Dermed feiler libfuji sin implisitte handle-liste med PTP_RUNTIME_ERR (-6).
- Fiks: fallback-kjede i `list_files` — libfuji-vei → ekstra events-poll → **standard GetObjectHandles (0x1007)**. Regresjonstestet mot vcam.

## Anbefaling for videre bygg

- Strategien holder: libfuji C statisk lenket inn i Rust, ingen struct-layout-replikering, progress/cancel via hooks.
- M2 (ekte X-T1 fra Mac) avgjør resten: menymodus, OK-trykk-UX, hastighet med JPEG+RAF.
- CLI-en er testverktøyet for M2: `cargo run -p fujicli -- fetch-all 192.168.0.1 ~/Pictures/Fuji`.
