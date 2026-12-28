# AGENTS.md — fuji-transfer

Retningslinjer for agenter/sesjoner som jobber i dette repoet.

## Opplastingsmål: Bilde Inject

Overførte bilder lastes opp til bilde-inject-appen på hjemmeserveren.
**Hele maskin-API-kontrakten — inkludert hash-algoritmen for
duplikatdeteksjon — ligger i bilde-inject-repoet:**
[docs/api.md](https://github.com/ArnstadFredrik/bilde-inject/blob/main/docs/api.md)
(lokalt: `/opt/data/repos/bilde-inject/docs/api.md`).

Kortversjon: SHA-256 over hele filen (rå bytes, ingen normalisering,
64 små hex-tegn). Bruk `POST /api/import/hash-sjekk` FØR opplasting
(batch, opptil 1000 hasher) og dropp duplikatene; last så opp resten med
`POST /api/import/fil` og `hash`-feltet. Les api.md før du skriver
opplastingskode — ikke gjenoppfinn kontrakten her.

## Felles UI-pakke: @arnstadfredrik/bilde-ui

Presentasjonskomponentene som skal være LIKE i begge appene
(`ArSGruppe`, `Filterbar`, `StatusListe`/`StatusIkon`/`STATUS_TEKST`,
`haptikk`, `FilStatus`/`FilFremdrift`, `HovedMeny`, `AarValg`, `StatKort`
og basisstilene i `tema.css`) bor i
`ui/`-biblioteket i bilde-inject-repoet og publiseres til GitHub
Packages ved hver `v*`-tag. Dette repoet konsumerer dem derfra —
**ALDRI kopier komponenter hit igjen.**

**Regel fremover:** enhver NY presentasjonskomponent som kan tjene begge
appene (importflyt, prosjektvisning, meny, status, kort, merker) bygges
i `ui/src/lib/` i bilde-inject-repoet (props + callbacks, aldri app-eid
tilstand) og tas i bruk herfra — ikke som lokal kopi her. Bare
fuji-spesifikke komponenter (Tauri-integrasjon, appstate-koblinger)
skrives i dette repoet.

**Installasjon krever autentisering** (pakken er privat):

1. `.npmrc` i repoet peker `@arnstadfredrik` på
   `https://npm.pkg.github.com` med `_authToken=${NPM_TOKEN}`.
2. Lokalt på Mac ligger tokenet i `.env` (`NPM_TOKEN=<PAT med
   read:packages>`). Npm-scriptene (`npm run tauri dev/build`, `dev`,
   `build`) laster `.env` automatisk via `scripts/with-env.sh`. Manuell
   `npm install` må kjøres gjennom samme laster:
   `sh scripts/with-env.sh npm install` (eller `npm run env:install`).
3. CI (ci.yml) prøver `NPM_TOKEN`-secreten først (PAT med
   read:packages); mangler den brukes workflow-ens `GITHUB_TOKEN` — da må
   **fuji-transfer-repoet være lagt til under pakken sin «Actions
   access»**: github.com/users/ArnstadFredrik/packages/npm/bilde-ui →
   Package settings → Manage Actions access → legg til fuji-transfer
   (Read). GitHub Packages svarer 404 (ikke 401) når auth mangler, så en
   404 i CI betyr som regel dette.

**Endring av en delt komponent — gjør det ALLTID i ui-biblioteket,
aldri her:**

1. Rediger komponenten i `ui/src/lib/` i **bilde-inject-repoet** (klon:
   `ArnstadFredrik/bilde-inject`). Test den der (bilde-inject-weben bruker
   samme komponent).
2. Bump `version` i `ui/package.json` og commit.
3. Tag `v*` og push taggen — release-workflowen publiserer pakken til
   GitHub Packages (sjekk at «Bygg og push image + publiser ui-pakke» er
   grønn; tidligere feilet den stille på grunn av `"private": true`).
4. Bump avhengigheten her (`npm run env:install
   @arnstadfredrik/bilde-ui@^<ny-versjon>`) og kjør `npm run check`.

**Ikke gjør dette**: rediger komponentkopier lokalt, lag nye lokale
kopier, eller rediger i `node_modules/`. Har en komponent behov for
fuji-transfer-spesifikk atferd, gi den en prop i pakken eller lag en
liten app-lokal innpakning som bruker pakke-komponenten.

App-eide komponenter (ProsjektDetalj, ImportTab, import-drawer osv.)
bor fortsatt her — bare de delte presentasjonskomponentene bor i pakken.
Ny delt komponent opprettes i `ui/src/lib/` og eksporteres fra
`ui/src/lib/index.js`.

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

## ui-sdk

Ui-komponenter bygges med **ui-sdk** (samme metodikk som bilde-inject). Før du
bruker ui-sdk: følg ui-sdk-skillen hvis den er installert, og les
`node_modules/@ui-sdk/svelte/docs/llms.txt`. For å bygge en ny komponent: søk i
`node_modules/@ui-sdk/svelte/docs/core.md` etter heading, og les `rendering.md`
som ligger ved siden av.

Installert: `@ui-sdk/svelte` + `@ui-sdk/core` + `@lucide/svelte`. Stilen
importeres én gang i `src/routes/+layout.svelte` (`import '@ui-sdk/core/web.css'`,
sammen med `../app.css`). Prosjektet bruker ikke Tailwind — ikke legg på
`@layer`-triks.

**Alt som bygges skal bygges som komponenter** etter shadcn/ui-sdk-mønsteret
(`src/lib/components/`, rotdel + deler, `data-slot` på elementer, stiler fra
state-attributter). Knapper: ui-sdk `Button` med `data-variant="solid"` /
`"destructive"` (web.css stiler attributtet — Button har selv ingen variant-prop).

## Layout og stil

- Fundamentet er ui-sdk `web.css` + `src/app.css`: semantiske fargevariabler
  (`--ui-background`, `--ui-border`, `--ui-primary`, `--ui-destructive`,
  `--ui-muted`, …) og `light-dark()` for lys/mørk — **aldri rå hex-farger
  eller egne media queries for tema**. `--ui-radius: 0.5rem` og systemfonten
  i `:root` er hele app-identiteten (kopiert fra bilde-inject).
- Side-rammeverket i `+layout.svelte`: sticky header med `hoved-meny`
  (NavigationMenu), og **`main` er 46rem bred, sentrert**; `body { overflow-x:
  clip }` holder viewporten i ro.
- Mellomrom: bruk `.stack` (kolonne, 1rem gap) og `.row` (flex-wrap, 0.75rem
  gap) fra `app.css` før ny layout-CSS skrives.
- Stiler bor scoped i komponenten; ui-sdk-deler styres via
  `[data-slot='…']`-selektorer. Klasser satt PÅ ui-sdk-komponenter (Button,
  DialogContent …) treffer ikke scoped CSS — bruk `:global(button.klasse)`.
  `class:`-direktivet virker ikke på komponenter — bruk betinget klassestreng.
- Galleri-grid i prosjektvisningen: `repeat(auto-fill, minmax(min(13rem,
  100%), 1fr))` med hardt 2-kolonne-fallback (som bilde-inject).
- Dropsonen deler data-slot-navnene med bilde-inject
  (`file-input-dropzone`, `file-input-list`, `file-input-item`) og styles
  fra `app.css` — men drag-drop drives av **Tauri webview-events**
  (`getCurrentWebview().onDragDropEvent`), ikke HTML5-events: Tauri må ha
  drag-drop aktivert for å levere absolutte stier, så dropsonens
  `[data-drag-over]` settes fra ImportTab i stedet for native drop-events.
- Mobile/muskelminne: mobilen er førsteklasses mål også her (Tauri-vinduet
  kan gjøres smalt); test med CDP-device-emulering før UI-commit.

## Kvalitetsport

- `cargo build -p fujicli` må være grønn (bygges i containeren).
- `npm run check && npm run build` for frontend.
- `cargo check -p fuji-transfer` trenger GTK-headere — kjøres i CI (ubuntu med libwebkit2gtk-4.1-dev) eller på Mac, ikke i containeren.
- Commit-meldinger på norsk, `git commit -F <fil>` (aldri inline -m med spesialtegn).
