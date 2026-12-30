# Plan: SQLite-katalog + Online/Offline-modus + «Slett lokal kopi»

Status: PLAN (venter godkjenning). Følger repoets fasetterte arbeidsflyt —
hver fase har testlinje og kan committes/pushes for seg.

## 1. Bakgrunn og problem

Appen har i dag to tilstandslagre:

| Lagre | Sted | Innhold |
| :-- | :-- | :-- |
| `innstillinger.json` | `~/.fuji-transfer/` | server-URL, biblioteksrot, client-name (leser også LaunchAgent) |
| `state.json` | **`<bibliotek>/.fuji-transfer/`** | uploaded-kart per prosjekt + cachet server-tre (`fetched_at`, projects) |

Det siste er feil plassert: katalogen (prosjekt-tre, opplastingsstatus,
server-cache) bor **inni biblioteket** den beskriver. Symptom — omdøpes
biblioteket forsvinner hele prosjekttreet, selv om appen er online og
serveren har alt. Det samme gjør opplastingsstatusen («n av 798
opplastet») og agentens avhengighet av at biblioteksrot-navnet stemmer.

I tillegg: vurderingsmeta finnes i dag i lokale sidecarer (`.xmp` +
`.rrdata`) — og for server-synk via `meta_endret_ms`. En katalog i db gir
oss et **ekstern-filsystem-uavhengig bilde** av «hva er hvor», og gjør
«Slett lokal kopi» trygt.

## 2. Datamodell (fase 0)

Ny SQLite-db via `rusqlite` i `fuji-core` — **`~/.fuji-transfer/katalog.db`**
(samme sted som innstillinger; overlever biblioteksbytte, follows appen).

```sql
CREATE TABLE prosjekt (
    ar INTEGER NOT NULL,
    navn TEXT NOT NULL,
    on_server INTEGER NOT NULL DEFAULT 0,
    lokal_sti TEXT,               -- NULL = ingen lokal kopi
    sist_aapnet INTEGER,          -- epoch ms
    PRIMARY KEY (ar, navn)
);

CREATE TABLE fil (
    ar INTEGER NOT NULL,
    navn TEXT NOT NULL,           -- prosjektnøkkel
    subfolder TEXT NOT NULL,      -- raw / bilde
    fil TEXT NOT NULL,
    hash TEXT,                    -- SHA-256, satt ved opplasting
    opplastet INTEGER NOT NULL DEFAULT 0,
    -- sidecar-tilstand (siste-vinner mot serverens meta_endret_ms)
    rating INTEGER NOT NULL DEFAULT 0,
    flag INTEGER NOT NULL DEFAULT 0,
    tags TEXT NOT NULL DEFAULT '[]',
    rotasjon INTEGER NOT NULL DEFAULT 0,
    sidecar_mtime_ms INTEGER NOT NULL DEFAULT 0,
    meta_endret_ms INTEGER NOT NULL DEFAULT 0,
    -- server-tilstand (cachet fra /bilder ved hver synk)
    server_meta_endret_ms INTEGER,
    server_hash TEXT,
    sist_sett INTEGER,            -- epoch ms; NULL = ikke på disk lenger
    PRIMARY KEY (ar, navn, subfolder, fil)
);

CREATE TABLE server_tre (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    fetched_at INTEGER NOT NULL,
    json TEXT NOT NULL            -- cachet ServerTree (uendret format)
);
```

Prinsipper:

- **db er katalogen, filsystemet er sannheten for filer.** En scan av
  biblioteket (`list_prosjekt_bilder`-looper) oppdaterer rader; filer som
  forsvinner fra disk beholder raden med `lokal_sti`-bevissthet (slettet =
  `sist_sett` fremdeles gammel), de **slettes aldri automatisk**.
- `innstillinger.json` forblir JSON i fase 0–2 (LaunchAgent og push-all
  leser den; flytting til db er fase 4-valg).
- `state.json` migreres: eksisterende uploaded-kart + server_tree leses
  inn i db ved første oppstart av ny kode (idempotent), og filen beholdes
  skrivebeskyttet som sikkerhetskopi til fase 1 er verifisert.

## 3. Moduser

- **Offline** (ingen server-URL lagret): ren import til lokal mappe
  (år/prosjekt), flagg/rating → sidecar. Ingen opplasting, ingen server-K.
  Atferden i dag — ikke endret.
- **Online** (server-URL lagret): serveren styrer. Import → lokal kopi →
  opplasting → synk (meta begge veier, nyest vinner). **Prosjekt-treet
  kommer fra db + server, ikke fra filsystemet**: treet og bildene vises
  normalt også når lokal kopi mangler, med bilder fra serverens previews.
  Rating/flagg på bilder uten lokal kopi går direkte til serveren
  (hash-meta-varianten, allerede implementert).

## 4. Faser

### Fase 0 — db-grunnmur + migrering
- `rusqlite` (bundled) i `fuji-core`; `katalog.rs` med åpne/migrer/CRUD.
- Første kjøring: importer eksisterende `<bibliotek>/.fuji-transfer/state.json`
  (uploaded-kart, server_tree) + full scan av biblioteket inn i db.
- Tauri-kommandoen `katalog_status()` (db-sti, radteller, migrert?) for diagnose.
- **Testlinje**: fuji-core-tester — migrering fra syntetisk state.json, CRUD,
  re-scan endrer ikke slettede rader, at db i `~/.fuji-transfer/` overlever
  biblioteksomdøping.

### Fase 1 — prosjekt-tre og status fra db
- Prosjektoversikten og opplastingsstatus leses fra db (ikke fs).
- `refresh_tree`/`list_projects` skriver db-rader; online: server-tre cacher
  i db (`server_tre`-tabellen) og prosjekter uten lokal kopi listes likevel.
- Prosjektvisning i online-modus: bilder med lokal kopi fra `preview://`,
  uten lokal kopi fra serverens preview-URL; evalueringsknapper bruker
  hash-meta (Fase 2 i denne planen avklarer knappe-tillatelser).
- **Testlinje**: fuji-core (db-lesefunksjoner) + manuell verifisering på Mac:
  omdøp bibliotek → treet og server-bildene eksisterer fortsatt; omdøp
  tilbake → lokale kopier finnes igjen, ingen data-tap.

### Fase 2 — modusindikator og atferdsgårder
- Menyen/oversikten viser modus («Offline» / «Online · <server>»).
- Online uten lokal kopi: `oppdater_lokal_meta`/push-nevres — kan ikke skrive
  sidecar; rating går via server-meta (hash). Kortene får en «server»-merking.
- Import i online-modus uten biblioteksrot valgt: innstillingsvisningen ber
  om rot først (import trenger en lokal destinasjon — server-migrering av
  rene server-importer er ut av scope).
- **Testlinje**: svelte-check + manuell: online + manglende bibliotek =
  prosjekt åpnes, bilder vises fra server, rating lagres på serveren
  (verifisert i web-appen).

### Fase 3 — «Slett lokal kopi»
- Knapp i prosjektvisningen (kun online + `opplastet` fullstendig) →
  bekreftelsesmodal med tekst om hva som slettes og at det går til papirkurven.
- Rust `slett_lokal_kopi(ar, navn)`:
  1. **Hash-sjekk**: hent serverens bilder (NDJSON, med `hash`); beregn
     SHA-256 av hver lokal fil (med fremdriftshendelser til modalen).
     Kriterier for å fortsette: serveren svarer 200 **og** hver lokal fil
     har en server-rade med lik hash **og** antall lokale == antall server.
  2. **Ved avbrudd/mismatch**: ingenting slettes; rapport skrives til
     `~/.fuji-transfer/logs/slett-<tidspunkt>.log` (filer som manglet på
     serveren, mismatcher, uopplastede); toast med «Åpne logg»-knapp
     (åpner filen).
  3. **Sletting**: prosjektmappen flyttes til **macOS papirkurven** via
     Finder (`osascript tell application "Finder" to delete POSIX file …`)
     — aldri `rm`/`fs::remove`. Papirkurven er det siste sikkerhetsnettet.
  4. db: prosjektens rader beholder `on_server = 1`, `lokal_sti = NULL`.
- **Testlinje**: fuji-core-enheter for match/mismatch-logikken (syntetiske
  hasher); manuell: mismatch-case (endre en lokal fil) → rapport + toast,
  ingen sletting; match-case → mappe i papirkurven, prosjektet vises fra
  serveren umiddelbart etterpå.

### Fase 4 (valgfri, senere) — innstillinger i db + agent
- Flytt `innstillinger.json` inn i db, oppdater LaunchAgent-lesingen
  (`--agent-run` leser db via samme fuji-core-modul). Først etter fase 0–3
  er stabile.

## 5. Åpne valg — AVKLART (Fredrik, 2026-12-30)

Alle fire anbefalte valgene er godkjent:
1. Innstillinger forblir JSON til fase 4 ✓
2. «Slett lokal kopi» sletter hele prosjektmappen ✓
3. Sletting via Finder-osascript (papirkurv) ✓
4. Rating/flagg på bilder uten lokal kopi går rett til serveren via hash-meta ✓

Tidligere tekst (arkivert):

1. **Innstillinger forbli JSON til fase 4** — enig? (anbefalt: ja)
2. **«Slett lokal kopi» sletter hele prosjektmappen** (raw + bilde +
   `.preview` + sidecarer) — enig? (anbefalt: ja; sidecar-vurderinger
   eksisterer på serveren via meta_endret_ms-synken)
3. **Papirkurv via Finder-osascript** — enig? (anbefalt: ja; synlig i
   papirkurven og gjenopprettbar)
4. **Rating på bilder uten lokal kopi** skal gå rett til serveren (hash-
   meta) — bekreft at det er ønsket atferd.

## 6. Risiko / avklarte sikkerhetsregler

- Katalog-db er **les-only** mht. biblioteket — alle skrivelydende
  operasjoner (sidecarer) følger de eksisterende reglene (aldri røre
  bildefilen, aldri overskrive).
- Ingen automatisk sletting basert på db — db er kun katalog; sletting
  skjer utelukkende via «Slett lokal kopi»-flyten med hash-sjekk.
- `state.json` migreres, men slettes ikke — rollback er å slette
  `katalog.db` og starte gammel kode.
