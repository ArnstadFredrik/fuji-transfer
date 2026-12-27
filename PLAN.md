# Plan: Fuji Transfer

Tauri-app for macOS som kobler til Fujifilm X-T1 over WiFi, lister alle bilder og overfører dem til Mac-en. Sist oppdatert: 2026-12-27.

## 1. Undersøkelse — kan libfuji brukes?

**Ja.** `libfuji.json` (libfuji sin enhetsmanifest) lister X-T1 eksplisitt, og `src/fuji.c` har X-T1 i workaround-lista for kjente WiFi-frysproblemer («countermeasure for Camera Remote connection failure» — gamle kameraer frøs mot moderne klienter, libfuji håndterer dette). libfuji ble startet i 2023 for [Fudge](https://github.com/petabyt/fudge)-prosjektet, som nettopp målrettet eldre kameraer, og ble refaktorert som frittstående bibliotek i 2025. Aktivt: siste push 2026-12-22. MIT-lisens.

| Kandidat | Språk | X-T1-støtte | Vurdering |
|---|---|---|---|
| **petabyt/libfuji** | C (+ eksperimentelle Rust-bindings) | **Ja, eksplisitt** (products-liste + frys-workaround) | **Valgt grunnmur.** Mest komplette implementasjon: galleri, thumbnails, nedlasting, PC AutoSave, fjernstyring. Under aktiv vedlikehold. |
| petabyt/fudge | C/Java (Android) | Ja | GUI-referanse for hvordan libfuji brukes; ikke gjenbrukbart for macOS |
| petabyt/vcam | C | Emulerer X-T1-generasjonen (x_t2, x_t20, x_h1, x_a2) | **Testgrunnmur** — kjørbar mock-kamera i CI/container uten hardware |
| malc0mn/ptp-ip | Go | Ja (fw 5.51 eksplisitt nevnt) | Fjernstyring-fokus; beviste porter 55740/55741/55742. Godt dokumentasjonsgrunnlag, men ingen galleri-nedlasting |
| hkr/mzealey fuji-cam-wifi-tool | C++ | Delvis (X-T10-fokus) | sovende prosjekt, fjernstyring-fokus |
| Th0rgal/fuji-bridge | Rust | Usikker (nyere kameraer) | Ser flott ut (Rust ville passet Tauri), men personlig repo med ukjent kvalitet/proveniens — ikke valgt |
| maam00/fujikit | Swift | Nei (støtter kun nye kameraer, «refuses to guess on untested bodies») | hadde vært naturlig for mac-native, men X-T1 er utelatt |
| gphoto/libgphoto2 | C | Delvis (event-port-hack) | Fuji-WiFi er aldri ferdigstilt der |

### Protokollfakta (X-T1 / «gammel» protokoll)

- Kameraet starter eget WiFi-AP (SSID `FUJIFILM-X-T1-XXXX`); Mac-en kobler til dette nettverket (ingen internett i den tilstanden).
- Fujis PTP/IP-varianter kjører på `192.168.0.1`: **55740** (kommando/data), **55741** (events), 55742 (stream). Ikke standard PTP/IP: ISO REQ/ACK-rammer, men USB-stil PTP-pakker inni.
- Tilkoblingsflyt: klient kobler til → kamera viser klientnavn på skjermen → **bruker må trykke OK på kameraet** → EventsList sjekkes → versjonspropertieter settes → galleri klart.
- Kameraets tilstand-property avgjør modus: `MULTIPLE_TRANSFER` (kameraet har en kø av valgte bilder som pushes én og én) eller `FULL_ACCESS` (hele kortet kan browses/nedlastes). libfuji håndterer begge.
- Thumbnails og filer hentes med standard PTP-operasjoner; file nedlasting via GetPartialObject med **maks 0x100000 (1 MB) chunk**.
- Overføringshastighet er begrenset (~16 Mbps iflg. Fudge-dok; reelt ~2–4 MB/s) — RAW (RAF ~25 MB/fil) er tregt over WiFi.
- **PC AutoSave** (2014+, finnes på X-T1): kameraet kobler seg på hjemmenettet og pusher nye bilder (inkl. RAF) til et program som annonserer seg over SSDP/UPnP. libfuji støtter det (`fuji_discover_thread`). Kandidat for en «auto-import»-modus i fase 2 — da trenger ikke Mac-en koble seg bort fra nettet.

## 2. Svar på «kan vi dytte rett inn i import-appen?»

macOS sin native kamera-importpipeline (Bilder/Image Capture) kan **ikke** se X-T1 over WiFi — den snakker standard PTP/IP, ikke Fujis variant. Direkte WiFi-import via systemets innfelt er dermed umulig uavhengig av app.

Mulig i praksis likevel, via appen:

1. **Mappe + auto-import:** appen laster ned til en mappe, og kjører etterpå `osascript` mot Bilder.app (`tell application "Photos" to import …`). Merkbart som vanlig import i Bilder. → foreslått som valgbar toggle.
2. **Mappe uten import:** filene lander i `~/Pictures/Fuji/` (eller valgfri sti), brukeren importerer selv.
3. **Fase 2 — PC AutoSave-modus:** kameraet pusher selv over hjemmenettet; appen kan da ligge i bakgrunnen og auto-importere etter hvert som bilder kommer. Nærmest «import-app»-opplevelsen, men krever PC-AutoSave-oppsett på kameraet.

## 3. Arkitektur

```
┌────────────────────────────────────────────────┐
│ Tauri v2 (macOS)                               │
│  ┌──────────────────┐   ┌───────────────────┐  │
│  │ SvelteKit/TS UI  │◄──┤ Rust backend      │  │
│  │ tilkobling, gal- │   │ (fuji-core crate) │  │
│  │ leri, nedlasting │   │  ┌─────────────┐  │  │
│  └──────────────────┘   │  │ libfuji (C) │──┼──┼──► 192.168.0.1:55740
│                         │  │ + libpict   │  │  │    (kameraets AP)
│                         │  └─────────────┘  │  │
│                         └───────────────────┘  │
└────────────────────────────────────────────────┘
```

- **libfuji** som git-submodule (trekker libpict med som egen submodule), bygget statisk inn i Rust-backend via `build.rs` (cmake/cc).
- Rust-bindings: libfuji leverer `rust/libfuji-sys` (eksperimentell, «no linking» — vi tar ansvar for linking og skriver et tynt, trygt lag over).
- **libfuji sine frontend-hooks** gir oss integrasjonspunktene: `app_ptp_download_file` (progress → Tauri events), `fuji_discovery_check_cancel` (avbryt-kanal), `app_send_cam_name` osv. Blokkerende C-kjøring på bakgrunnstråd (`spawn_blocking`).
- Tauri-commands: `camera_connect`, `list_objects`, `get_thumbnail`, `download_files` (progress-events), `cancel`, `import_to_photos`.
- Frontend: SvelteKit + TypeScript (samme stack som for øvrig).
- Testing: **vcam** i CI/container (mock-kamera, X-T1-generasjon) — hele protokollflyten testes uten hardware; ekte X-T1-validering gjør Fredrik fra Mac-en via en CLI-binary (M2).

## 4. Miljøsteiner og risikoer

| Risiko | Tiltak |
|---|---|
| Gamle kameraer fryser mot «moderne» klienter (X-T1 er på lista) | libfuji har innbakt workaround; M2-validerer på ekte X-T1 |
| Vet ikke nøyaktig hvilken menymodus X-T1 gir (MULTIPLE_TRANSFER vs FULL_ACCESS) fra «WIRELESS TRANSFER» | M2 mapper menyvalgene på kameraet og logger kamera-state per valg |
| vcam krever libusb/libexif/libjpeg-dev som mangler i containeren (ingen apt) | Bygg nødvendige deps fra kilde i workspace, eller stub USB-backend (kun TCP-trengs) |
| WiFi-join må gjøres manuelt i Systeminnstillinger (macOS begrenser programmatisk join) | Appen oppdager kameraet automatisk når nettverket er borte; auto-join er strech-mål (CoreWLAN) |
| RAW over WiFi er tregt (~25 MB/fil) | JPEG default; RAW valgbart |
| Usignert dmg + Gatekeeper | Høyreklikk → Åpne, samme rutine som web-pdf-appen |

## 5. Milepæler

- **M0 — repo + scaffold** ✅ 2026-12-27: repo, plan, submodule-grunnmur, CI (rust+frontend build).
- **M1 — protokoll-spike:** Rust FFI mot libfuji, CLI (`fujicli`): connect → list → thumbnails → download mot vcam i container. Verdict-dokument i `docs/`.
- **M2 — hardware-validering:** Fredrik kjører CLI mot ekte X-T1 fra Mac-en; lander menyflyt, OK-trykk, kamera-state, hastighet (JPEG + RAF). Denne avgjør om libfuji-strategien holder.
- **M3 — GUI:** tilkoblingsskjerm → galleri med thumbnails → velg/bare-alle → nedlasting med progress og avbryt.
- **M4 — polering:** settings (destinasjon, JPEG/RAW, auto-import til Bilder), feilhåndtering/gjenopptak, tom-kort/avbrutt-tilkobling.
- **M5 — release:** CI bygger usignert dmg (aarch64) på tag `v*`, norske release-notater.

## 6. Åpne spørsmål (landes i intervju)

- Hovedmodus: galleri-browsing, «hent alt nye», eller begge?
- JPEG kun eller JPEG + RAF?
- Landingsplass: mappe, auto-import i Bilder.app, eller begge valgbart?
- Bygg: CI-dmg, lokalt på Mac, eller begge?
- WiFi-flyt: manuell join + auto-oppdagelse OK?
