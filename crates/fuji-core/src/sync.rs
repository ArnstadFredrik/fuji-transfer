//! Synk-orkestrering v2: kilder (kamera / mappe) → lokalt bibliotek i
//! bilde-inject-struktur (`<root>/<år>/<prosjekt>/raw|bilde`) → fortløpende
//! push til bilde-inject per fil, med gjenopptak.
//!
//! Alt ligger her (ikke i Tauri-laget) slik at det bygges og testes uten
//! GUI — CLI-en (`fujicli`) bruker samme kode som appen.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Camera, Error};

/* ---------------- konfigurasjon ---------------- */

pub struct SyncConfig {
    /// Biblioteksrot: `<library_root>/<år>/<prosjekt>/raw|bilde`
    pub library_root: PathBuf,
    /// Klientnavn — kameraet parkobles og søker senere etter dette navnet
    pub client_name: String,
    /// Prosjektnavn; None = staging — filene lagres `.fuji-transfer/staging/`
    /// og flyttes til valgt prosjekt med [`flytt_staging_til_prosjekt`]
    pub project: Option<String>,
    /// Manuelt år — None: første bildes EXIF-/PTP-år brukes for hele prosjektet
    pub year: Option<u32>,
    /// Antall samtidige opplastingsarbeidere (1-5, standard 3)
    pub samtidighet: usize,
    /// bilde-inject base-URL; None = offline (lagres bare lokalt)
    pub inject_url: Option<String>,
}

/* ---------------- hendelser ---------------- */

#[derive(Debug, Clone)]
pub enum SyncEvent {
    /// Lytter etter kamera (PC AutoSave)
    Waiting,
    /// Parkobling fullført — brukeren må starte overføring på kameraet
    Registered,
    /// Koblet til
    Connected {
        camera: String,
    },
    /// Listing av kortet
    Listing {
        count: usize,
    },
    /// Fil plassert lokalt i biblioteket
    LocalFilePlaced {
        file: String,
        year: u32,
        mappe: &'static str,
        /// Full sti til den plasserte filen (til thumbnail i draweren)
        sti: String,
    },
    /// Kamera-synk uten prosjekt: filene legges i staging til prosjektet er valgt
    Staging {
        path: String,
        year: u32,
        files: usize,
    },
    DownloadStarted {
        file: String,
        total: u64,
    },
    DownloadProgress {
        file: String,
        done: u64,
        total: u64,
    },
    DownloadDone {
        file: String,
        /// Full sti til filen (til thumbnail i draweren)
        sti: String,
        /// Plass i køen (1-basert) og totalt antall filer i jobben
        index: usize,
        total: usize,
    },
    /// Beregner SHA-256 før opplasting
    Hashing {
        file: String,
    },
    /// Opplasting startet (total = filstørrelse)
    UploadStarted {
        file: String,
        total: u64,
    },
    /// Opplastingsprogresjon (throttlet, ~256 KB)
    UploadProgress {
        file: String,
        done: u64,
        total: u64,
    },
    Skipped {
        file: String,
    },
    /// Fil pushet til bilde-inject
    Uploaded {
        file: String,
        project: String,
        index: usize,
        total: usize,
    },
    /// Push feilet — filen prøves igjen neste gang
    UploadFailed {
        file: String,
        error: String,
    },
    /// Serveren har filen fra før (hash-treff) — lastes ikke opp igjen
    UploadSkipped {
        file: String,
        reason: String,
    },
    /// Import fra mappe
    ImportStarted {
        source: String,
        files: usize,
    },
    /// Server-treet oppdatert
    TreeUpdated {
        count: usize,
    },
    Message(String),
    Done {
        placed: usize,
        skipped: usize,
        uploaded: usize,
        failed: usize,
    },
}

/* ---------------- state (app-db) ---------------- */

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct UploadedFile {
    pub size: u64,
    pub uploaded_at: u64,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct ProjectState {
    pub year: Option<u32>,
    /// Filnavn → opplastingsinfo (bare filer med bekreftet opplasting)
    #[serde(default)]
    pub uploaded: std::collections::BTreeMap<String, UploadedFile>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct ServerTreeEntry {
    pub year: u32,
    pub name: String,
    pub image_count: Option<u64>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct ServerTree {
    pub fetched_at: u64,
    pub projects: Vec<ServerTreeEntry>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct AppState {
    /// Per prosjekt: år + opplastede filer
    #[serde(default)]
    pub projects: std::collections::BTreeMap<String, ProjectState>,
    /// Serverens prosjekt-tre (cachet; oppdateres når serveren er tilgjengelig)
    #[serde(default)]
    pub server_tree: Option<ServerTree>,
}

/// Les state fra `<library_root>/.fuji-transfer/state.json`
pub fn load_state(library_root: &Path) -> AppState {
    let path = state_path(library_root);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_state(library_root: &Path, state: &AppState) -> Result<(), Error> {
    let path = state_path(library_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(state).map_err(|e| Error::Http(e.to_string()))?;
    std::fs::write(path, json)?;
    Ok(())
}

fn state_path(library_root: &Path) -> PathBuf {
    library_root.join(".fuji-transfer").join("state.json")
}

/* ---------------- server-tre ---------------- */

/// Hent prosjekt-treet fra bilde-inject og cache det i state.
pub fn refresh_server_tree(
    library_root: &Path,
    inject_url: &str,
    on_event: &dyn Fn(SyncEvent),
) -> Result<usize, Error> {
    let url = format!("{}/api/prosjekter", inject_url.trim_end_matches('/'));
    let resp = ureq::get(&url)
        .timeout(std::time::Duration::from_secs(20))
        .call()
        .map_err(|e| Error::Http(e.to_string()))?;
    if resp.status() != 200 {
        return Err(Error::InvalidResponse("kunne ikke hente prosjekt-tre"));
    }
    let v: serde_json::Value = resp.into_json().map_err(|e| Error::Http(e.to_string()))?;
    let mut projects = Vec::new();
    if let Some(list) = v["projects"].as_array() {
        for p in list {
            projects.push(ServerTreeEntry {
                year: p["year"].as_u64().unwrap_or(0) as u32,
                name: p["name"].as_str().unwrap_or("").to_string(),
                image_count: p["imageCount"].as_u64(),
            });
        }
    }
    let count = projects.len();
    // Server-treet caches i KATALOGEN (db) — state.json er utfaset
    if let Ok(db) = crate::katalog::aapne(&crate::katalog::katalog_sti()) {
        let json = serde_json::to_string(&ServerTree {
            fetched_at: now_secs(),
            projects,
        })
        .unwrap_or_else(|_| "{}".into());
        let _ = crate::katalog::lagre_server_tre(&db, now_secs() as i64, &json);
    }
    on_event(SyncEvent::TreeUpdated { count });
    Ok(count)
}

/* ---------------- hjelpefunksjoner ---------------- */

pub fn classify(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "raf" | "cr3" | "cr2" | "nef" | "arw" | "dng" | "rw2" | "orf" => "raw",
        "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "heic" | "avif" | "gif" | "bmp" => {
            "bilde"
        }
        _ => "other",
    }
}

/// Prosent-kod en prosjekt-/stikomponent for bruk i URL-en: mellomrom og
/// spesialtegn kodes, US-ASCII-ord og brlige strenger beholds rtt.
pub fn uri_sikker(navn: &str) -> String {
    navn.chars()
        .map(|c| {
            let s = c.to_string();
            if c.is_ascii_alphanumeric() || "_-æøåÆØÅ".contains(c) {
                s
            } else {
                s.bytes().map(|b| format!("%{b:02X}")).collect::<String>()
            }
        })
        .collect()
}

#[cfg(test)]
mod uri_sikker_tests {
    use super::uri_sikker;

    #[test]
    fn mellomrom_prosentkodes() {
        assert_eq!(uri_sikker("Familiebilder Julen 2026"), "Familiebilder%20Julen%202026");
    }

    #[test]
    fn ae_o_aa_beholds() {
        // SvelteKit tler r UTF-8 i stien — ikke dobbel-kod
        assert_eq!(uri_sikker("Se Ærø og Østro Åsen"), "Se%20Ærø%20og%20Østro%20Åsen");
    }

    #[test]
    fn spesialtegn_kodes_bytevis() {
        assert_eq!(uri_sikker("a/b"), "a%2Fb");
        assert_eq!(uri_sikker("100%"), "100%25");
        assert_eq!(uri_sikker("x?y#z"), "x%3Fy%23z");
    }

    #[test]
    fn trygge_tegn_uendret() {
        assert_eq!(uri_sikker("Jul-2026_1"), "Jul-2026_1");
        assert_eq!(uri_sikker(""), "");
    }
}

pub fn sanitize_project(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string()
}

/// Kopier en fil til biblioteket med kollisjonssuffiks; aldri overskriv.
fn copy_unique(source: &Path, target_dir: &Path, name: &str) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(target_dir)?;
    let ext = name
        .rsplit_once('.')
        .map(|(b, e)| (b.to_string(), format!(".{e}")));
    for attempt in 0..1000u32 {
        let candidate = match &ext {
            Some((b, e)) if attempt > 0 => format!("{b}-{attempt}{e}"),
            Some((b, e)) => format!("{b}{e}"),
            None if attempt > 0 => format!("{name}-{attempt}"),
            None => name.to_string(),
        };
        let target = target_dir.join(&candidate);
        if !target.exists() {
            std::fs::copy(source, &target)?;
            return Ok(target);
        }
    }
    Err(Error::InvalidResponse("fant ikke unikt filnavn"))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/* ---------------- push (bilde-inject) ---------------- */

/// Sjekk om filens innhold finnes på serveren fra før (POST
/// /api/import/hash-sjekk). Some(«2026/X (bilde/x.jpg)») = duplikat.
fn hash_finnes_allerede(
    inject_url: &str,
    hash: &str,
    on_event: &dyn Fn(SyncEvent),
) -> Result<Option<String>, Error> {
    let url = inject_url.trim_end_matches('/');
    // Nettverksfeil her skal IKKE drepe synken — serveren kan være borte;
    // selve opplastingen feiler da per fil (UploadFailed) og prøves igjen.
    let resp = match ureq::post(&format!("{url}/api/import/hash-sjekk"))
        .timeout(std::time::Duration::from_secs(10))
        .set("Content-Type", "application/json")
        .send_string(&format!("{{\"hashes\":[\"{hash}\"]}}"))
    {
        Ok(r) => r,
        Err(_) => return Ok(None),
    };
    if resp.status() != 200 {
        // Hash-sjekken er valgfri for serveren — en gammel server svarer 404
        // og da er det trygt å anta at filen er ny.
        let _ = resp.into_string();
        return Ok(None);
    }
    let v: serde_json::Value = resp.into_json().map_err(|e| Error::Http(e.to_string()))?;
    if let Some(hvor) = v["duplikater"][hash].as_str() {
        on_event(SyncEvent::Message("Serveren har bildet fra før".into()));
        return Ok(Some(hvor.to_string()));
    }
    Ok(None)
}

/// Push ÉN fil til bilde-inject (POST /api/import/fil).
/// Returnerer (år, lagretSom). En server-duplikat (hash-treff) er ikke en
/// feil: filen er allerede i biblioteket, bare et annet sted.
pub fn push_single_file(
    inject_url: &str,
    year: u32,
    project: &str,
    file: &Path,
    on_event: &dyn Fn(SyncEvent),
) -> Result<(u32, String), Error> {
    let url = inject_url.trim_end_matches('/');
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("fil")
        .to_string();

    on_event(SyncEvent::Hashing { file: name.clone() });
    let hash = crate::sha256_fil(file)?;

    // Duplikatsjekk mot serveren FØR opplasting — samme innhold er allerede
    // i biblioteket og trenger ikke lastes opp (hash-treffet er ikke feil).
    if let Some(hvor) = hash_finnes_allerede(inject_url, &hash, on_event)? {
        on_event(SyncEvent::UploadSkipped {
            file: name.clone(),
            reason: format!("finnes fra før: {hvor}"),
        });
        return Ok((year, format!("duplikat: {hvor}")));
    }

    // multipart: prosjekt + aar + hash + fil — fil-delen STREAMES fra disken
    // slik at vi kan rapportere opplastingsprogresjon (og slipper hele RAF-en
    // i minnet).
    let total = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    on_event(SyncEvent::UploadStarted {
        file: name.clone(),
        total,
    });
    let boundary = "----fujitransfer-7f3a9c2b1d";
    let mut prelude = Vec::with_capacity(1024);
    let part = |b: &mut Vec<u8>, field: &str, value: &str| {
        b.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        b.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{field}\"\r\n\r\n").as_bytes(),
        );
        b.extend_from_slice(value.as_bytes());
        b.extend_from_slice(b"\r\n");
    };
    part(&mut prelude, "prosjekt", project);
    part(&mut prelude, "aar", &year.to_string());
    part(&mut prelude, "hash", &hash);
    // Klientens sidecar-meta (rating/flag/tags) følger med opplastingen —
    // serveren skriver den inn i sidecaren, så vurderinger synker i
    // biblioteket fra første stund (se skillen: sidecar-formater).
    if let Some(Some(m)) = crate::preview::les_sidecar_meta(file)
        .map(|m| serde_json::to_string(&serde_json::json!({
            "rating": m.rating,
            "flag": m.flag,
            "tags": m.tags
        })).ok())
    {
        part(&mut prelude, "meta", &m);
    }
    prelude.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    prelude.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"fil\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    let footer = format!("\r\n--{boundary}--\r\n");

    // Leser filen og sender UploadProgress throttlet (~256 KB)
    struct TellendeLeser<'e> {
        inner: std::fs::File,
        pos: u64,
        total: u64,
        navn: String,
        sist: u64,
        on_event: &'e dyn Fn(SyncEvent),
    }
    impl std::io::Read for TellendeLeser<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.inner.read(buf)?;
            self.pos += n as u64;
            if self.pos == self.total || self.pos - self.sist >= 262_144 {
                (self.on_event)(SyncEvent::UploadProgress {
                    file: self.navn.clone(),
                    done: self.pos,
                    total: self.total,
                });
                self.sist = self.pos;
            }
            Ok(n)
        }
    }

    let les = TellendeLeser {
        inner: std::fs::File::open(file)?,
        pos: 0,
        total,
        navn: name.clone(),
        sist: 0,
        on_event,
    };
    let body_len = prelude.len() as u64 + total + footer.len() as u64;
    use std::io::Read as _;
    let body = std::io::Cursor::new(prelude)
        .chain(les)
        .chain(std::io::Cursor::new(footer));

    let resp = ureq::post(&format!("{url}/api/import/fil"))
        .timeout(std::time::Duration::from_secs(600))
        .set(
            "Content-Type",
            &format!("multipart/form-data; boundary={boundary}"),
        )
        .set("Content-Length", &body_len.to_string())
        .send(body)
        .map_err(|e| Error::Http(e.to_string()))?;
    if resp.status() != 200 {
        let status = resp.status();
        let text = resp.into_string().unwrap_or_default();
        return Err(Error::Http(format!("{status}: {text}")));
    }
    let v: serde_json::Value = resp.into_json().map_err(|e| Error::Http(e.to_string()))?;
    // Serveren kan rapportere duplikat ved opplasting (kappløp) — samme
    // semantikk som hash-treffet: filen finnes, ingenting er skrevet.
    if v["duplikat"].as_bool() == Some(true) {
        let hvor = v["duplikatAv"].as_str().unwrap_or("serveren");
        on_event(SyncEvent::UploadSkipped {
            file: name.clone(),
            reason: format!("finnes fra før: {hvor}"),
        });
        return Ok((year, format!("duplikat: {hvor}")));
    }
    let year = v["aar"].as_u64().unwrap_or(year as u64) as u32;
    let lagret_som = v["lagretSom"].as_str().unwrap_or(&name).to_string();
    let _ = lagret_som;
    Ok((year, name))
}

/// Push alle uopplastede filer i et lokalt prosjekt.
/// Prosjektets år leses fra mappenavnet (`<root>/<år>/<prosjekt>/`).
/// Returnerer (pushet, feilet).
pub fn push_pending_project(
    library_root: &Path,
    year: u32,
    project: &str,
    inject_url: &str,
    on_event: &dyn Fn(SyncEvent),
) -> Result<(usize, usize), Error> {
    let project_dir = library_root
        .join(year.to_string())
        .join(sanitize_project(project));
    if !project_dir.is_dir() {
        return Ok((0, 0));
    }

    // Uopplastede filer leses fra KATALOG-DB (opplastet=0) — state.json er utfaset
    let db = crate::katalog::aapne(&crate::katalog::katalog_sti()).map_err(|e| Error::Json(e))?;
    let mut pending: Vec<(PathBuf, String, u64)> = Vec::new();
    {
        let mut stmt = db
            .prepare(
                "SELECT subfolder, fil, size FROM fil
                 WHERE ar = ?1 AND navn = ?2 AND opplastet = 0",
            )
            .map_err(|e| Error::Json(e.to_string()))?;
        let rader: Vec<(String, String, i64)> = stmt
            .query_map(rusqlite::params![year as i64, sanitize_project(project)], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
            })
            .map(|r| r.filter_map(|x| x.ok()).collect())
            .map_err(|e| Error::Json(e.to_string()))?;
        for (sub, fil, size) in rader {
            let sti = project_dir.join(&sub).join(&fil);
            if sti.is_file() {
                pending.push((sti, fil, size as u64));
            }
        }
    }

    let mut pushed = 0usize;
    let mut failed = 0usize;
    for (path, name, size) in pending {
        let res = push_single_file(inject_url, year, project, &path, on_event);
        match res {
            Ok(_) => {
                pushed += 1;
                // Markering i KATALOG-DB (opplastet=1) — per fil, ingen
                // last-write-wins-tap mellom samtidige pushere (SQLite-serie).
                if let Ok(kat) = crate::katalog::aapne(&crate::katalog::katalog_sti()) {
                    let sub = path
                        .parent()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "raw".into());
                    let _ = crate::katalog::oppdater_fil(
                        &kat,
                        year as i64,
                        &sanitize_project(project),
                        &sub,
                        &name,
                        None,
                        true,
                        Some(now_secs() as i64),
                    );
                }
                on_event(SyncEvent::Uploaded {
                    file: name,
                    project: project.to_string(),
                    index: 0,
                    total: 0,
                });
            }
            Err(e) => {
                failed += 1;
                on_event(SyncEvent::UploadFailed {
                    file: name,
                    error: e.to_string(),
                });
            }
        }
    }
    Ok((pushed, failed))
}

/// Push alle lokale prosjekter som har uopplastede filer.
pub fn push_all_pending(
    library_root: &Path,
    inject_url: &str,
    on_event: &dyn Fn(SyncEvent),
) -> Result<(usize, usize), Error> {
    let years = match std::fs::read_dir(library_root) {
        Ok(rd) => rd,
        Err(_) => return Ok((0, 0)),
    };
    let mut total_pushed = 0usize;
    let mut total_failed = 0usize;
    for year_entry in years.flatten() {
        let year_dir = year_entry.path();
        if !year_dir.is_dir() {
            continue;
        }
        let year: u32 = match year_entry.file_name().to_string_lossy().parse() {
            Ok(y) if (1900..2100).contains(&y) => y,
            _ => continue,
        };
        let projects = match std::fs::read_dir(&year_dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for p in projects.flatten() {
            if !p.path().is_dir() {
                continue;
            }
            let name = p.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let (pushed, failed) =
                push_pending_project(library_root, year, &name, inject_url, on_event)?;
            total_pushed += pushed;
            total_failed += failed;
        }
    }
    Ok((total_pushed, total_failed))
}

/* ---------------- prosjektliste ---------------- */

#[cfg(test)]
mod json_kontrakt_tests {
    use super::*;

    /// Frontend leser camelCase (rad.onServer, rad.uploadedAt) — serde m
    /// ikke levere snake_case. Denne kontrakten brakk seg etter sletteflyten
    /// (onServer undefined skippet server-grenen); testen vakter mot regresjon.
    #[test]
    fn project_info_json_er_camelcase() {
        let p = ProjectInfo {
            year: 2026,
            name: "testbilder".into(),
            files: 36,
            bytes: 1208641024,
            uploaded: 36,
            uploaded_at: Some(1798740000),
            on_server: true,
        };
        let j = serde_json::to_value(&p).expect("serialisering");
        for nokkel in ["onServer", "uploadedAt"] {
            assert!(j.get(nokkel).is_some(), "mangler {nokkel}: {j}");
        }
        for forbudt in ["on_server", "uploaded_at"] {
            assert!(j.get(forbudt).is_none(), "snake-case lekket: {forbudt} i {j}");
        }
        assert_eq!(j["onServer"], serde_json::json!(true));
        assert_eq!(j["uploadedAt"], serde_json::json!(1798740000));
    }

    /// LokalBilde sine felt er kontrakten mot ProsjektDetalj
    /// (file/subfolder/raw/rating/flag/tags/size/uploaded/meta_mtime_ms).
    #[test]
    fn lokal_bilde_json_matcher_frontend_kontrakt() {
        let b = crate::preview::LokalBilde {
            file: "DSCF0001.RAF".into(),
            subfolder: "raw".into(),
            raw: true,
            rating: 3,
            flag: true,
            tags: vec!["hjt".into()],
            size: 33000000,
            uploaded: true,
            meta_mtime_ms: 1234567,
        };
        let j = serde_json::to_value(&b).expect("serialisering");
        for nokkel in [
            "file", "subfolder", "raw", "rating", "flag", "tags", "size", "uploaded", "meta_mtime_ms",
        ] {
            assert!(j.get(nokkel).is_some(), "mangler {nokkel}: {j}");
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub year: u32,
    pub name: String,
    pub files: usize,
    pub bytes: u64,
    pub uploaded: usize,
    /// Unix-tid for siste push, hvis kjent
    pub uploaded_at: Option<u64>,
    /// Finnes prosjektet på serveren (i cachet tre)?
    pub on_server: bool,
}

/// List lokale prosjekter (år/prosjekt-mapper) med opplastingsstatus
/// og om de finnes i det cachete server-treet.
pub fn list_local_projects(library_root: &Path) -> Vec<ProjectInfo> {
    // Opplastingsstatus + server-tre fra KATALOG-DB (state.json er utfaset)
    let db = crate::katalog::aapne(&crate::katalog::katalog_sti()).ok();
    let mut server: Vec<(u32, String)> = Vec::new();
    if let Some(db) = &db {
        if let Some((_, json)) = crate::katalog::les_server_tre(db) {
            if let Ok(tree) = serde_json::from_str::<ServerTree>(&json) {
                server = tree
                    .projects
                    .iter()
                    .map(|p| (p.year, p.name.clone()))
                    .collect();
            }
        }
    }
    let status: std::collections::HashMap<String, (usize, usize)> = db
        .as_ref()
        .and_then(|db| {
            let mut stmt = db
                .prepare(
                    "SELECT navn, COUNT(*), SUM(CASE WHEN opplastet = 1 THEN 1 ELSE 0 END)
                     FROM fil GROUP BY navn",
                )
                .ok()?;
            let rader: Vec<(String, i64, i64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .ok()?
                .filter_map(|x| x.ok())
                .collect();
            Some(
                rader.into_iter()
                    .map(|(n, tot, upp)| (n, (tot as usize, upp as usize)))
                    .collect(),
            )
        })
        .unwrap_or_default();

    let mut out = Vec::new();
    let years = match std::fs::read_dir(library_root) {
        Ok(rd) => rd,
        Err(_) => return out,
    };
    for year_entry in years.flatten() {
        let year_dir = year_entry.path();
        if !year_dir.is_dir() {
            continue;
        }
        let year: u32 = match year_entry.file_name().to_string_lossy().parse() {
            Ok(y) => y,
            Err(_) => continue,
        };
        let projects = match std::fs::read_dir(&year_dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for p in projects.flatten() {
            let project_dir = p.path();
            if !project_dir.is_dir() {
                continue;
            }
            let name = p.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let mut files = 0usize;
            let mut bytes = 0u64;
            for sub in ["raw", "bilde"] {
                if let Ok(rd) = std::fs::read_dir(project_dir.join(sub)) {
                    for f in rd.flatten() {
                        let navn = f.file_name().to_string_lossy().to_string();
                        // Sidecarer (.xmp/.rrdata) er ikke bilder — de skal
                        // ikke i fil-/bytes-tellingen (806 vs 798-feilen).
                        let er_sidecar = navn.to_lowercase().ends_with(".xmp")
                            || navn.to_lowercase().ends_with(".rrdata");
                        if let Ok(md) = f.metadata() {
                            if md.is_file() && !navn.starts_with('.') && !er_sidecar {
                                files += 1;
                                bytes += md.len();
                            }
                        }
                    }
                }
            }
            let (uploaded, uploaded_at) = db
                .as_ref()
                .and_then(|db| {
                    let mut stmt = db
                        .prepare(
                            "SELECT SUM(CASE WHEN opplastet = 1 THEN 1 ELSE 0 END),
                                    MAX(CASE WHEN opplastet = 1 THEN sist_sett_ms END)
                             FROM fil WHERE ar = ?1 AND navn = ?2",
                        )
                        .ok()?;
                    stmt.query_row(rusqlite::params![year as i64, name], |r| {
                        Ok((r.get::<_, i64>(0).unwrap_or(0), r.get::<_, Option<i64>>(1).unwrap_or(None)))
                    })
                    .ok()
                })
                .map(|(upp, sist)| (upp as usize, sist.map(|s| (s / 1000) as u64)))
                .unwrap_or_else(|| {
                    let (u, _) = status.get(&name).copied().unwrap_or((0, 0));
                    (u, None)
                });
            let on_server = server.iter().any(|(y, n)| *y == year && n == &name);
            out.push(ProjectInfo {
                year,
                name,
                files,
                bytes,
                uploaded,
                uploaded_at,
                on_server,
            });
        }
    }
    out.sort_by(|a, b| (b.year, &a.name).cmp(&(b.year, &b.name)));
    out
}

/* ---------------- kamerakilde ---------------- */

/// Kjør hele kameraflyten: vent på kamera, last ned filene til
/// `<library_root>/<år>/<prosjekt>/raw|bilde`, push fortløpende.
/// Blokkerer til ferdig eller [`crate::cancel_sync`] kalles.
/// Returnerer (plassert, hoppet over, pushet, feilet).
/// Push én fil med prving ved nettverksfeil (Broken pipe / reset /
/// timeout). Retrien er trygg: hvis opplastingen faktisk gikk gjennom
/// men svaret gikk tapt, fanger hash-duplikatsjekken det som "finnes fra
/// for" og vi fortsetter som opplastet.
pub fn push_med_retrier(
inject_url: &str,
year: u32,
project: &str,
file: &Path,
) -> Result<(u32, String), Error> {
let mut pause = std::time::Duration::from_millis(1500);
for forsk in 0..3 {
        match push_single_file(inject_url, year, project, file, &|_| {}) {
            Ok(ok) => return Ok(ok),
            Err(e) => {
                let tekst = e.to_string().to_lowercase();
                let nett = [
                    "broken pipe",
                    "connection reset",
                    "reset by peer",
                    "timed out",
                    "timeout",
                    "refused",
                    "unreachable",
                    "connection",
                ]
                .iter()
                .any(|k| tekst.contains(k));
                if !nett || forsk == 2 {
                    return Err(e);
                }
                std::thread::sleep(pause);
                pause *= 2;
            }
        }
}
unreachable!()
}

/// Opplastingsarbeider: tar (subfolder, sti) fra kanalen til den lukkes.
/// Flere arbeidere kan dele samme mottaker (Mutex) for samtidige
/// opplastinger.
fn push_arbeider(
push_rx: &std::sync::Mutex<std::sync::mpsc::Receiver<(String, PathBuf)>>,
url: &str,
year: u32,
project: &str,
lib: &Path,
idx: &std::sync::atomic::AtomicUsize,
total: usize,
ev_tx: &std::sync::mpsc::Sender<SyncEvent>,
) -> (usize, usize) {
use std::sync::atomic::Ordering;
let mut u = 0usize;
let mut f2 = 0usize;
loop {
        let job = push_rx.lock().ok().and_then(|g| g.recv().ok());
        let Some((sub, sti)) = job else { break };
        match push_med_retrier(url, year, project, Path::new(&sti)) {
            Ok(_) => {
                let filnavn = Path::new(&sti)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if let Ok(kat) = crate::katalog::aapne(&crate::katalog::katalog_sti()) {
                    let hash = crate::sha256_fil(Path::new(&sti)).ok();
                    let _ = crate::katalog::oppdater_fil(
                        &kat,
                        year as i64,
                        project,
                        &sub,
                        &filnavn,
                        hash.as_deref(),
                        true,
                        Some(now_secs() as i64),
                    );
                }
                let n = idx.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = ev_tx.send(SyncEvent::Uploaded {
                    file: filnavn,
                    project: project.to_string(),
                    index: n,
                    total,
                });
                u += 1;
            }
            Err(e) => {
                f2 += 1;
                let filnavn = Path::new(&sti)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let _ = ev_tx.send(SyncEvent::Message(format!(
                    "Opplasting av {} feilet etter prving: {}. Bildet kan ha kommet frem — det sjekkes mot serveren ved neste synk.",
                    filnavn, e
                )));
            }
        }
}
(u, f2)
}


pub fn run_camera_sync(
    cfg: &SyncConfig,
    on_event: &dyn Fn(SyncEvent),
) -> Result<(usize, usize, usize, usize), Error> {
    crate::reset_cancel();
    std::fs::create_dir_all(&cfg.library_root)?;

    on_event(SyncEvent::Message("Venter på kamera (PC AutoSave) …".into()));
    let mut cam = Camera::wait_autosave(&cfg.client_name, &on_event)?;

    let camera = cam.camera_name();
    on_event(SyncEvent::Connected { camera });

    on_event(SyncEvent::Message("Lister kortet …".into()));
    let files = cam.list_files()?;
    on_event(SyncEvent::Listing { count: files.len() });

    // År: manuelt override, ellers første bildes PTP-dato, ellers i år
    let year = cfg.year.unwrap_or_else(|| {
        files
            .iter()
            .find(|f| !f.is_directory())
            .and_then(|f| crate::year_from_ptp_date(&f.date_created))
            .unwrap_or_else(|| crate::today_date().parse().unwrap_or(2026))
    });

    // Prosjekt: valgt på forhånd → rett inn i `<aar>/<prosjekt>/`; ellers
    // staging (`.fuji-transfer/staging/…`) og prosjektet velges etterpå.
    let project = cfg
        .project
        .as_deref()
        .map(sanitize_project)
        .filter(|p| !p.is_empty());
    let target_base = match &project {
        Some(p) => {
            let dir = cfg.library_root.join(year.to_string()).join(p);
            on_event(SyncEvent::Message("Laster ned til prosjektet …".into()));
            dir
        }
        None => {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let dir = cfg
                .library_root
                .join(".fuji-transfer")
                .join("staging")
                .join(format!("kamera-{ms}"));
            on_event(SyncEvent::Staging {
                path: dir.to_string_lossy().to_string(),
                year,
                files: files.iter().filter(|f| !f.is_directory()).count(),
            });
            dir
        }
    };

    let total_files = files.iter().filter(|f| !f.is_directory()).count();
    let mut placed = 0usize;
    let mut skipped = 0usize;
    let mut uploaded = 0usize;
    let mut failed = 0usize;

// Opplastingen kjrer i egen trd: importen fortsetter mot kameraet
    // mens filer pushes (fase: import og opplasting i parallell).
    let (push_tx, push_rx) = std::sync::mpsc::channel::<(String, PathBuf)>();
    let (ev_tx, ev_rx) = std::sync::mpsc::channel::<SyncEvent>();
    let delte_mottakere = if let (Some(url), Some(p)) = (&cfg.inject_url, &project) {
        let url = url.clone();
        let project = p.clone();
        let library_root = cfg.library_root.clone();
        let ev_tx = ev_tx.clone();
        let push_rx = std::sync::Arc::new(std::sync::Mutex::new(push_rx));
        let idx = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let antall = cfg.samtidighet.clamp(1, 5);
        Some((0..antall)
                .map(|_| {
                    let push_rx = std::sync::Arc::clone(&push_rx);
                    let idx = std::sync::Arc::clone(&idx);
                    let ev_tx = ev_tx.clone();
                    let url = url.clone();
                    let project = project.clone();
                    let library_root = library_root.clone();
                    std::thread::spawn(move || {
                        push_arbeider(
                            &push_rx,
                            &url,
                            year as u32,
                            &project,
                            &library_root,
                            &idx,
                            total_files,
                            &ev_tx,
                        )
                    })
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };

    for f in &files {
        if f.is_directory() {
            continue;
        }
        // Videreformidle opplastings-events fra upload-trden
        while let Ok(ev) = ev_rx.try_recv() {
            on_event(ev);
        }
        let sub = if f.is_raw() { "raw" } else { "bilde" };
        let target_dir = target_base.join(sub);
        std::fs::create_dir_all(&target_dir)?;
        let target = target_dir.join(&f.filename);

        if target.exists() && std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0) == f.size {
            skipped += 1;
            on_event(SyncEvent::Skipped {
                file: f.filename.clone(),
            });
        } else {
            on_event(SyncEvent::DownloadStarted {
                file: f.filename.clone(),
                total: f.size,
            });
            let tmp = target_dir.join(format!(".{}.part", f.filename));
            let name = f.filename.clone();
            let res = cam.download(f.handle, &tmp, |done, total| {
                on_event(SyncEvent::DownloadProgress {
                    file: name.clone(),
                    done,
                    total,
                });
            });
            match res {
                Ok(()) => {
                    // Kollisjonssikkert endelig navn
                    let final_path = if target.exists() {
                        copy_unique(&tmp, &target_dir, &f.filename)?
                    } else {
                        std::fs::rename(&tmp, &target)?;
                        target.clone()
                    };
                    let _ = std::fs::remove_file(&tmp);
                    placed += 1;
                    if let Some(p) = &project {
                        // Katalog-db: prosjektets år registreres her
                        if let Ok(kat) = crate::katalog::aapne(&crate::katalog::katalog_sti()) {
                            let _ = crate::katalog::set_prosjekt(
                                &kat,
                                year as i64,
                                &crate::sync::sanitize_project(p),
                                false,
                                Some(&target_base.to_string_lossy()),
                            );
                        }
                    }
                    on_event(SyncEvent::LocalFilePlaced {
                        file: final_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("?")
                            .to_string(),
                        year,
                        mappe: if f.is_raw() { "raw" } else { "bilde" },
                        sti: final_path.to_string_lossy().to_string(),
                    });
                    let index = placed + skipped;
                    on_event(SyncEvent::DownloadDone {
                        file: f.filename.clone(),
                        sti: final_path.to_string_lossy().to_string(),
                        index,
                        total: total_files,
                    });
                    if project.is_some() {
                        let _ = push_tx.send((
                            if f.is_raw() { "raw".to_string() } else { "bilde".to_string() },
                            final_path.clone(),
                        ));
                    }
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    let _ = e;
                    on_event(SyncEvent::Message("Nedlasting feilet".into()));
                    return Err(Error::InvalidResponse("nedlasting feilet"));
                }
            }
        }

    }

    // Opplastingen skjer i upload-trden (parallelt med nedlastingen) —
    // import-lkken blokkeres aldri av hashing/opplasting.
    drop(push_tx);
    if let Some(hender) = delte_mottakere {
        loop {
            while let Ok(ev) = ev_rx.try_recv() {
                on_event(ev);
            }
            if hender.iter().all(|h| h.is_finished()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        while let Ok(ev) = ev_rx.try_recv() {
            on_event(ev);
        }
        for h in hender {
            match h.join() {
                Ok((u, f2)) => {
                    uploaded += u;
                    failed += f2;
                }
                Err(_) => failed += 1,
            }
        }
    }

    // Oppdater server-treet hvis vi er online
    if let Some(url) = &cfg.inject_url {
        let _ = refresh_server_tree(&cfg.library_root, url, &*on_event);
    }

    // PENT frakobling: CloseSession til kameraet (i stedet for  bare
    // lukke forbindelsen), med melding om utfallet.
    on_event(SyncEvent::Message("Importen er fullfrt — kobler fra kameraet …".into()));
    let pent = cam.frakobl();
    on_event(SyncEvent::Message(
        if pent {
            "Kameraet er frakoblet (CloseSession bekreftet).".into()
        } else {
            "Kameraet er frakoblet. (X-T1 kan vise «Connection lost» — kameraet bekreftet ikke avslutningen.)".into()
        },
    ));

    on_event(SyncEvent::Done {
        placed,
        skipped,
        uploaded,
        failed,
    });
    Ok((placed, skipped, uploaded, failed))
}

/// Flytt filene fra en staging-mappe (`.fuji-transfer/staging/…`) inn i et
/// prosjekt (`<aar>/<prosjekt>/raw|bilde`), og push hvis online.
/// Returnerer (flyttet, hoppet over, pushet, feilet).
pub fn flytt_staging_til_prosjekt(
    library_root: &Path,
    staging: &Path,
    year: u32,
    project: &str,
    inject_url: Option<&str>,
    on_event: &dyn Fn(SyncEvent),
) -> Result<(usize, usize, usize, usize), Error> {
    crate::reset_cancel();
    let project = sanitize_project(project);
    if project.is_empty() {
        return Err(Error::InvalidResponse("prosjektnavn mangler"));
    }
    let mut moved = 0usize;
    let mut skipped = 0usize;
    for sub in ["raw", "bilde"] {
        let from_dir = staging.join(sub);
        let to_dir = library_root.join(year.to_string()).join(&project).join(sub);
        let rd = match std::fs::read_dir(&from_dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        std::fs::create_dir_all(&to_dir)?;
        for entry in rd.flatten() {
            let fra = entry.path();
            if !fra.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let til = to_dir.join(&name);
            if til.exists()
                && std::fs::metadata(&fra).map(|m| m.len()).unwrap_or(0)
                    == std::fs::metadata(&til).map(|m| m.len()).unwrap_or(0)
            {
                // Allerede der (samme størrelse) — dropp stagede kopien
                let _ = std::fs::remove_file(&fra);
                skipped += 1;
                continue;
            }
            if std::fs::rename(&fra, &til).is_err() {
                copy_unique(&fra, &to_dir, &name)?;
                let _ = std::fs::remove_file(&fra);
            }
            moved += 1;
            on_event(SyncEvent::LocalFilePlaced {
                file: name,
                year,
                mappe: if sub == "raw" { "raw" } else { "bilde" },
                sti: til.to_string_lossy().to_string(),
            });
        }
    }
    // Rydd staging-mappen hvis tom (raw/ + bilde/ + roten)
    for p in [
        staging.join("raw"),
        staging.join("bilde"),
        staging.to_path_buf(),
    ] {
        let _ = std::fs::remove_dir(&p);
    }

    // Katalog-db: prosjektet registreres med lokal sti (staging flyttet)
    let lokal_sti = library_root
        .join(year.to_string())
        .join(&project)
        .to_string_lossy()
        .to_string();
    if let Ok(kat) = crate::katalog::aapne(&crate::katalog::katalog_sti()) {
        let _ = crate::katalog::set_prosjekt(
            &kat,
            year as i64,
            &project,
            false,
            Some(&lokal_sti),
        );
    }

    let mut uploaded = 0usize;
    let mut failed = 0usize;
    if let Some(url) = inject_url {
        let (p, f2) = push_pending_project(library_root, year, &project, url, on_event)?;
        uploaded = p;
        failed = f2;
        let _ = refresh_server_tree(library_root, url, on_event);
    }

    // Previews i bakgrunnen — prosjektet er klart for galleriet straks
    let prosjekt_dir = library_root.join(year.to_string()).join(&project);
    crate::preview::generer_previews_bg(&prosjekt_dir);

    on_event(SyncEvent::Done {
        placed: moved,
        skipped,
        uploaded,
        failed,
    });
    Ok((moved, skipped, uploaded, failed))
}

/* ---------------- mappe-import (minnekort / USB-montert) ---------------- */

/// Importer filer fra en mappe (minnekort, USB-montert kamera) inn i
/// biblioteket, med fortløpende push. Kopierer — aldri sletter fra kilden.
/// Returnerer (plassert, hoppet over, pushet, feilet).
pub fn run_folder_import(
    cfg: &SyncConfig,
    source_dir: &Path,
    on_event: std::sync::Arc<dyn Fn(SyncEvent) + Send + Sync>,
) -> Result<(usize, usize, usize, usize), Error> {
    // Samle media-filer rekursivt
    let mut media: Vec<PathBuf> = Vec::new();
    let mut stack = vec![source_dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let rd = match std::fs::read_dir(&d) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if classify(&entry.file_name().to_string_lossy()) != "other" {
                media.push(p);
            }
        }
    }
    media.sort();
    let source_label = source_dir.to_string_lossy().to_string();
    ingest_paths(cfg, media, &source_label, on_event)
}

/// Importer en eksplisitt liste av filer (drag & drop fra appen).
pub fn run_files_import(
    cfg: &SyncConfig,
    files: &[PathBuf],
    on_event: std::sync::Arc<dyn Fn(SyncEvent) + Send + Sync>,
) -> Result<(usize, usize, usize, usize), Error> {
    let mut media: Vec<PathBuf> = files
        .iter()
        .filter(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            classify(&name) != "other"
        })
        .cloned()
        .collect();
    media.sort();
    ingest_paths(cfg, media, "valgte filer", on_event)
}

/// Felles ingest-pipeline: år → plassering → fortløpende push.
fn ingest_paths(
    cfg: &SyncConfig,
    media: Vec<PathBuf>,
    source_label: &str,
    on_event: std::sync::Arc<dyn Fn(SyncEvent) + Send + Sync>,
) -> Result<(usize, usize, usize, usize), Error> {
    crate::reset_cancel();
    std::fs::create_dir_all(&cfg.library_root)?;

    on_event(SyncEvent::ImportStarted {
        source: source_label.to_string(),
        files: media.len(),
    });
    if media.is_empty() {
        on_event(SyncEvent::Done {
            placed: 0,
            skipped: 0,
            uploaded: 0,
            failed: 0,
        });
        return Ok((0, 0, 0, 0));
    }

    // År: manuelt, ellers første bildes EXIF/mtime-år
    let year = cfg.year.unwrap_or_else(|| {
        media
            .first()
            .map(|p| crate::year_from_file(p))
            .unwrap_or_else(|| crate::today_date().parse().unwrap_or(2026))
    });

    // Prosjekt: valgt → rett plassering; ellers staging (som kamerakilden)
    let project = cfg
        .project
        .as_deref()
        .map(sanitize_project)
        .filter(|p| !p.is_empty());
    let target_base = match &project {
        Some(p) => cfg.library_root.join(year.to_string()).join(p),
        None => {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let dir = cfg
                .library_root
                .join(".fuji-transfer")
                .join("staging")
                .join(format!("import-{ms}"));
            on_event(SyncEvent::Staging {
                path: dir.to_string_lossy().to_string(),
                year,
                files: media.len(),
            });
            dir
        }
    };

    let mut placed = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;

    // Push-arbeidertråd: kjører PARALLELT med kopieringen og pusher
    // plasserte filer fortløpende (serveren støtter flere opplastingar).
    // Kopier-løkken varsler per fil over en kanal; når kanalen lukkes tar
    // arbeideren en siste runde og summerer.
    let (push_tx, push_rx) = std::sync::mpsc::channel::<(String, PathBuf)>();
    let (ev_tx, ev_rx) = std::sync::mpsc::channel::<SyncEvent>();
    let total_filer = media.len();
    let antall_arbeidere = if let (Some(url), Some(p)) = (cfg.inject_url.clone(), project.clone()) {
        let lib = cfg.library_root.clone();
        let push_rx = std::sync::Arc::new(std::sync::Mutex::new(push_rx));
        let idx = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let antall = cfg.samtidighet.clamp(1, 5);
        Some(
            (0..antall)
                .map(|_| {
                    let push_rx = std::sync::Arc::clone(&push_rx);
                    let idx = std::sync::Arc::clone(&idx);
                    let ev_tx = ev_tx.clone();
                    let url = url.clone();
                    let p = p.clone();
                    let lib = lib.clone();
                    std::thread::spawn(move || {
                        push_arbeider(&push_rx, &url, year, &p, &lib, &idx, total_filer, &ev_tx)
                    })
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };

    for src in &media {
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("fil")
            .to_string();
        let sub = if classify(&name) == "raw" {
            "raw"
        } else {
            "bilde"
        };
        let size = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
        let target = target_base.join(sub).join(&name);

        if target.exists() && std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0) == size {
            skipped += 1;
            on_event(SyncEvent::Skipped { file: name });
        } else {
            let final_path = copy_unique(src, &target_base.join(sub), &name)?;
            placed += 1;
            if let Some(p) = &project {
                // Katalog-db: prosjektets år registreres
                if let Ok(kat) = crate::katalog::aapne(&crate::katalog::katalog_sti()) {
                    let _ = crate::katalog::set_prosjekt(
                        &kat,
                        year as i64,
                        &crate::sync::sanitize_project(p),
                        false,
                        Some(&target_base.to_string_lossy()),
                    );
                }
            }
            on_event(SyncEvent::LocalFilePlaced {
                file: final_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("?")
                    .to_string(),
                year,
                mappe: if sub == "raw" { "raw" } else { "bilde" },
                sti: final_path.to_string_lossy().to_string(),
            });
            // NB: push skjer i arbeidertrådene parallelt med kopieringen
            let _ = push_tx.send((sub.to_string(), final_path));
        }
    }

    // Kanalen lukkes: arbeiderne tar siste runder og avslutter
    drop(push_tx);
    let mut uploaded = 0usize;
    if let Some(hender) = antall_arbeidere {
        loop {
            while let Ok(ev) = ev_rx.try_recv() {
                on_event(ev);
            }
            if hender.iter().all(|h| h.is_finished()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        while let Ok(ev) = ev_rx.try_recv() {
            on_event(ev);
        }
        for h in hender {
            match h.join() {
                Ok((u, f)) => {
                    uploaded = u;
                    failed += f;
                }
                Err(_) => return Err(Error::InvalidResponse("opplastingstråd krasjet")),
            }
        }
    }
    if let Some(url) = &cfg.inject_url {
        let _ = refresh_server_tree(&cfg.library_root, url, &*on_event);
    }

    // Previews i bakgrunnen for prosjektimporter
    if let Some(_p) = &project {
        crate::preview::generer_previews_bg(&target_base);
    }

    on_event(SyncEvent::Done {
        placed,
        skipped,
        uploaded,
        failed,
    });
    Ok((placed, skipped, uploaded, failed))
}

/* ---------------- bakoverkompatibelt ---------------- */

/// Hverdato (UTC) «YYYY-MM-DD» uten chrono-avhengighet
pub fn today_date() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    let mut y = 1970i64;
    let mut rem = days as i64;
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let len = if leap { 366 } else { 365 };
        if rem < len {
            break;
        }
        rem -= len;
        y += 1;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let month_lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut m = 0usize;
    while rem >= month_lengths[m] {
        rem -= month_lengths[m];
        m += 1;
    }
    format!("{y:04}-{:02}-{:02}", m + 1, rem + 1)
}
