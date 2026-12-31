# «Slett lokal kopi» — krav og implementering

Funksjonen lar brukeren slette den **lokale** kopien av et prosjekt som er
lastet opp til serveren, i online-modus. Serverkopien røres aldri.

## Krav

1. **Kun online med lokal kopi**: knappen vises bare når prosjektet har en
   lokal kopi, er lagret på serveren og appen er online.
2. **Bekreftelse**: sletting krever eksplisitt bekreftelse (dialog med
   filantall og advarsel).
3. **Hash-sjekk før sletting**: hver lokale fils SHA-256 sammenlignes med
   serverens hash for samme fil (`vurder_sletting` i fuji-core).
   - lokal fil som ikke finnes på serveren → avbryt
   - lokal fil hvis hash er ulik serverens → avbryt
   - fil som ikke kan leses → avbryt
   - server-hash mangler (uopplastet fil) → avbryt
   - **lokale filer med uopplastede/fremmede filer kan ALDRI slettes** —
     sletting krever FullMatch (hver eneste lokal fil verifisert)
4. **Rapport ved avbrudd**: alle avvik skrives til en loggfil under
   `<bibliotek>/.fuji-transfer/`, en toast med lenke til loggen vises, og
   **ingenting slettes**.
5. **OS-papirkurv**: slettede filer flyttes til macOS-papirkurven som
   ekstra sikkerhetstrinn. **Aldri `rm`/CLI-sletting.**
6. **Biblioteks-invarianten**: koden i `src/lib/server/library/` (og
   fuji-core) skriver aldri sletting mot biblioteket utenom denne
   funksjonen; sidecarer og previews følger bildefilene til papirkurven.
7. **Serveren er sannheten**: om appen er offline eller hash-sjekken
   mislykkes, slettes ingenting.

## Implementering

- Ren logikk: `crates/fuji-core/src/slett.rs` (`vurder_sletting`)
  — sammenligning av lokale/server-hasher, enhetstestet.
- Orkestrering (fs + nett): `slett_lokal_kopi`-kommandoen i
  `src-tauri/src/lib.rs` — leser lokale filer, henter server-strømmen,
  kaller `vurder_sletting`, flytter til papirkurv ved FullMatch,
  skriver rapport-logg ved Avbrutt.
- UI: «Slett lokal kopi»-knapp + bekreftelsesdialog i ProsjektDetalj.

## Tester

Enhetstester i `slett.rs` dekker: full match sletter; ulik hash avbryter;
fil bare lokalt avbryter; server-hash mangler (uopplastet) avbryter;
uleselig fil avbryter; tom lokal liste avbryter; flere avvik rapporteres.
