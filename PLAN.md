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

Men «import-appen» i Fredriks arbeidsflyt er **[bilde-inject](https://github.com/ArnstadFredrik/bilde-inject)** (selvhostet på hjemmeserveren), og den har programmatisk opplastings-API:

1. `POST /import/stage` — multipart per fil (`jobb`-id, `navn`, `fil`), stager på tmp og leser EXIF-år.
2. `POST /import/fullfor` — JSON `{jobb, prosjektNavn, modus: 'exif'|'fast', aar?}`, flytter stagede filer inn i biblioteket med XMP + preview (NDJSON-progress).

**Nettverksrealiteten:** mens Mac-en er koblet på kameraets AP er hjemmenettet (og dermed bilde-inject) utilgjengelig. Dermed to-fase-flyt:

- **Fase A (på kamera-WiFi):** alle JPEG + RAF lastes ned til lokal mappe på Mac-en.
- **Fase B ( når Mac-en er på vanlig nett):** appen pusher automatisk videre til bilde-inject (stage → fullfør, prosjektnavn f.eks. «X-T1 <dato>», modus `exif`). Kjører automatisk i bakgrunnen hvis nettilgang finnes; ellers ved neste appstart.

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
- Tauri-commands: `camera_connect`, `list_objects`, `get_thumbnail`, `download_files` (progress-events), `cancel`, `sync_to_bilde_inject`.
- Frontend: SvelteKit + TypeScript (samme stack som for øvrig).
- Testing: **vcam** i CI/container (mock-kamera, X-T1-generasjon) — hele protokollflyten testes uten hardware; ekte X-T1-validering gjør Fredrik fra Mac-en via en CLI-binary (M2).

## 4. Miljøsteiner og risikoer

| Risiko | Tiltak |
|---|---|
| Gamle kameraer fryser mot «moderne» klienter (X-T1 er på lista) | libfuji har innbakt workaround; M2-validerer på ekte X-T1 |
| Vet ikke nøyaktig hvilken menymodus X-T1 gir (MULTIPLE_TRANSFER vs FULL_ACCESS) fra «WIRELESS TRANSFER» | M2 mapper menyvalgene på kameraet og logger kamera-state per valg |
| vcam krever libusb/libexif/libjpeg-dev som mangler i containeren (ingen apt) | Bygg nødvendige deps fra kilde i workspace, eller stub USB-backend (kun TCP-trengs) |
| WiFi-join må gjøres manuelt i Systeminnstillinger (macOS begrenser programmatisk join) | Appen oppdager kameraet automatisk når nettverket er borte; auto-join er strech-mål (CoreWLAN) |
| RAW over WiFi er tregt (~25 MB/fil) | Valgt likevel (intervju): alltid JPEG + RAF; progress-visning og tålmodighetskommunikasjon i UI |
| Usignert dmg + Gatekeeper | Høyreklikk → Åpne, samme rutine som web-pdf-appen |

## 6. Beslutninger (intervju med Fredrik, 2026-12-27)

- **Hovedmodus: begge** — galleri med thumbnails (koble til, se, velge, laste ned) **og** «hent alt jeg ikke har overført før» (appens egen overføringshistorikk, f.eks. SQLite med filnavn+størrelse).
- **Format: alltid JPEG + RAW (RAF)** — begge typer overføres hver gang.
- **Landingsplass: mappe**, og alle bildene skal videre til **bilde-inject** uansett (to-fase-flyt over).
- **Bygg: begge** — CI-dmg i GitHub Releases + dev-instruksjoner for lokal bygging.
- **WiFi: programmatisk auto-join forsøkes** (CoreWLAN fra appen) med manuell join som fallback hvis det er buggete.

## 7. Milepæler (justert etter intervju)

- **M0 — repo + scaffold** ✅ 2026-12-27: repo, plan, submodule-grunnmur.
- **M1 — protokoll-spike** ✅ 2026-12-27 (verdict: **VALIDERT**, se [docs/verdict-m1.md](docs/verdict-m1.md)): Rust-FFI mot libfuji, CLI (`fujicli`): connect → list → thumbnails → download av JPEG+RAF mot vcam i container — alt fungerer uten hardware.
- **M2 — hardware-validering** ✅ 2026-12-27 (verdict: **FUNGERER**, se [docs/verdict-m2.md](docs/verdict-m2.md)): ekte X-T1 over PC AutoSave — registrering, connect-datagram, PTP-listing og byte-nøyaktig nedlasting av 6 × RAF (~1,7 MB/s). AP-flyten («WIRELESS TRANSFER») dokumentert som utgat på fw 5.40.
- **M3 — GUI (Tauri + SvelteKit)** ✅ 2026-12-27: tilkobling → nedlasting med progress og avbryt (PC AutoSave-sporet).
- **M4 — bilde-inject-integrasjon** ✅ 2026-12-27: push av nedlastede filer til bilde-inject.
- **M5 — v2-omstrukturering** ✅ 2026-12-27 (se [spørsmål-dokument](../../files/fuji-transfer/sporsmal-v2.md)):
  - Lokalt bibliotek i bilde-inject-struktur `<rot>/<år>/<prosjekt>/raw|bilde`
  - **Fortløpende opplasting** per fil via nytt `POST /api/import/fil` (bilde-inject 3c48528)
  - **Gjenopptak** av avbrutte opplastingar (`state.json` per fil) + «Push alle uopplastede»
  - **Prosjekt-tre** fra server, cachet offline, oppdatert på intervall; server-prosjekter kan være push-mål
  - **Mappe-import** fra minnekort / USB-montert kamera (kopi, aldri slett)
  - År: manuelt eller første bildes EXIF/PTP-dato
- **M6 — release:** CI bygger usignert dmg (aarch64) på tag `v*`, norske release-notater. *(neste)*

### Åpne spørsmål (svar samles i spørsmåls-dokumentet)
Duplikat-sjekk på serveren ved tapte push-svar; auto-push ved oppstart; USB-PTP (kablet); RAF-årsverifisering mot ekte filer.
