# M2-verdict: ekte X-T1 (fw 5.40)

**Resultat: FUNGERER** — ende-til-ende overføring fra ekte X-T1 til Mac over PC AutoSave, 2026-12-27.

## Hva som fungerer

| Steg | Resultat |
|---|---|
| PC AutoSave-registrering (SSDP 51542 → NOTIFY → invite) | ✅ «Registration completed» på kameraet |
| Connect-datagram på 51541 («Searching for Destination PC») | ✅ kameraet søker med `DISCOVER fujicli` (klientnavnet fra registreringen) — hvert ~10. sekund |
| PTP-kobling mot kameraet | ✅ port 55740 (kameraet sender `DSCPORT:$` — ingen verdi, fallback brukes) |
| Oppsett med transport `FUJI_FEATURE_AUTOSAVE` | ✅ kamera-state 3 (PC_AUTO_SAVE), 6 objekter i kø |
| Listing (implicit handles + events) | ✅ |
| Nedlasting JPEG/RAF med GetPartialObject 1 MB-chunks | ✅ 6 × RAF à ~33,5 MB, byte-nøyaktige, ~1,7 MB/s |
| «Hopp over filer som finnes fra før» | ✅ |

**Merk:** avspillingsmenyens **PC AUTO SAVE** (ikke setup-menyens **PC AUTO SAVE SETTING**) er utløseren for connect-fasen — SETTING gjør alltid registrering på nytt.

## Hva som IKKE fungerer (dokumentert for ettertiden)

Kamera-AP-flyten («WIRELESS TRANSFER» → Mac kobler til kameraets nettverk):

- X-T1 melder `remote_version=0x20001` og `DF00=6`; libfuji velger da mode 5 (fjernstyring) → svart skjerm, kortet nekter alt (0x2009 AccessDenied), 0 handles.
- Modusskifte i etterkant (DF01=2/0, DF00=2) aksepteres men ignoreres — state 11 sitter fast.
- Gammelflyt-patch (hoppe over remote-modus, DF22-echo) gir ren state 6, men GetStorageIDs/GetObjectHandles/GetObjectInfo gir fortsatt 0/AccessDenied.
- **Konklusjon:** X-T1 fw 5.40 eksponerer aldri kortet i AP-modus for denne klienten. PC AutoSave er veien. (Mulig fw-avhengig — malc0mn/ptp-ip verifiserte fjernstyring på fw 5.51; eksperimenter ikke gjenprøvd på nyere fw.)

## Praktisk flyt (M2, CLI)

1. Én gang: kamera → PC AUTO SAVE SETTING → konfigurer hjemmenettet (SIMPLE/MANUAL), og gjennomfør registrering mens `fujicli autosave` lytter.
2. Hver gang: `FUJI_DEBUG=1 cargo run -p fujicli -- autosave <mappe>` → velg **PC AUTO SAVE** i avspillingsmenyen på kameraet → nedlasting automatisk.

## Åpne ting

- Bare RAF ble overført — kameraets bildeoverføringsrekkefølge styrer hva som标记es; sjekk kamerainnstilling for JPEG+RAF-par.
- GUI (M3) bygger på `Camera::wait_autosave` + samme nedlastingsflyt.
