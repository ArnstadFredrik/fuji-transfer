//! SQLite-katalog — appens ekstern-filsystem-uavhengige oversikt over
//! prosjekter, filer og synk-tilstand.
//!
//! Db-en ligger i `~/.fuji-transfer/katalog.db` (ikke i biblioteket!) slik
//! at prosjekt-treet og opplastingsstatusen overlever biblioteksomdøping og
//! sletting. Filsystemet er sannheten for selve filene; katalogen er bare
//! en peker/tilstandsdesk — **aldri automatisk sletting** basert på den.
//!
//! Migrering: eksisterende `<bibliotek>/.fuji-transfer/state.json`
//! (uploaded-kart + cachet server-tre) leses inn ved første oppstart.

use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// Default-sti: `~/.fuji-transfer/katalog.db`
pub fn katalog_sti() -> PathBuf {
    let hjem = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()));
    hjem.join(".fuji-transfer").join("katalog.db")
}

/// Åpne db-en og sikre skjema. Idempotent.
pub fn aapne(sti: &Path) -> Result<Connection, String> {
    if let Some(parent) = sti.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let db = Connection::open(sti).map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS prosjekt (
             ar INTEGER NOT NULL,
             navn TEXT NOT NULL,
             on_server INTEGER NOT NULL DEFAULT 0,
             lokal_sti TEXT,
             sist_aapnet INTEGER,
             PRIMARY KEY (ar, navn)
         );
         CREATE TABLE IF NOT EXISTS fil (
             ar INTEGER NOT NULL,
             navn TEXT NOT NULL,
             subfolder TEXT NOT NULL,
             fil TEXT NOT NULL,
             hash TEXT,
             opplastet INTEGER NOT NULL DEFAULT 0,
             rating INTEGER NOT NULL DEFAULT 0,
             flag INTEGER NOT NULL DEFAULT 0,
             tags TEXT NOT NULL DEFAULT '[]',
             rotasjon INTEGER NOT NULL DEFAULT 0,
             sidecar_mtime_ms INTEGER NOT NULL DEFAULT 0,
             meta_endret_ms INTEGER NOT NULL DEFAULT 0,
             server_meta_endret_ms INTEGER,
             server_hash TEXT,
             sist_sett INTEGER,
             PRIMARY KEY (ar, navn, subfolder, fil)
         );
         CREATE TABLE IF NOT EXISTS server_tre (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             fetched_at INTEGER NOT NULL,
             json TEXT NOT NULL
         );",
    )
    .map_err(|e| e.to_string())?;
    // Migrering: fil-strrelse (til tre-telling i online-modus)
    let _ = db.execute("ALTER TABLE fil ADD COLUMN size INTEGER NOT NULL DEFAULT 0", []);
    Ok(db)
}

/// én rad i `fil`
#[derive(Debug, Clone, PartialEq)]
pub struct FilRad {
    pub ar: i64,
    pub navn: String,
    pub subfolder: String,
    pub fil: String,
    pub hash: Option<String>,
    pub opplastet: bool,
    pub rating: i64,
    pub flag: bool,
    pub tags: Vec<String>,
    pub rotasjon: i64,
    pub sidecar_mtime_ms: i64,
    pub meta_endret_ms: i64,
    pub server_meta_endret_ms: Option<i64>,
    pub server_hash: Option<String>,
    pub sist_sett: Option<i64>,
    pub size: i64,
}

const FIL_KOLONNER: &str = "ar, navn, subfolder, fil, hash, opplastet, rating, flag, tags, rotasjon, sidecar_mtime_ms, meta_endret_ms, server_meta_endret_ms, server_hash, sist_sett, size";

fn rad_til_fil(rad: &rusqlite::Row<'_>) -> Result<FilRad, rusqlite::Error> {
    let tags: String = rad.get(8)?;
    Ok(FilRad {
        ar: rad.get(0)?,
        navn: rad.get(1)?,
        subfolder: rad.get(2)?,
        fil: rad.get(3)?,
        hash: rad.get(4)?,
        opplastet: rad.get::<_, i64>(5)? == 1,
        rating: rad.get(6)?,
        flag: rad.get::<_, i64>(7)? == 1,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        rotasjon: rad.get(9)?,
        sidecar_mtime_ms: rad.get(10)?,
        meta_endret_ms: rad.get(11)?,
        server_meta_endret_ms: rad.get(12)?,
        server_hash: rad.get(13)?,
        sist_sett: rad.get(14)?,
        size: rad.get(15)?,
    })
}

/// Hent alle fil-rader for ett prosjekt.
pub fn filer_for_prosjekt(db: &Connection, ar: i64, navn: &str) -> Vec<FilRad> {
    let mut stmt = match db.prepare(&format!(
        "SELECT {FIL_KOLONNER} FROM fil WHERE ar = ?1 AND navn = ?2 ORDER BY subfolder, fil"
    )) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rader = stmt
        .query_map(rusqlite::params![ar, navn], rad_til_fil)
        .map(|r| r.filter_map(|x| x.ok()).collect::<Vec<_>>())
        .unwrap_or_default();
    rader
}

/// Sett inn eller oppdater én fil-rade (scan/opplasting/meta). Ikke-
/// nevnte feltene beholder sine verdier (rating/flag/tags/… skrives av
/// egne kall).
#[allow(clippy::too_many_arguments)]
pub fn oppdater_fil(
    db: &Connection,
    ar: i64,
    navn: &str,
    subfolder: &str,
    fil: &str,
    hash: Option<&str>,
    opplastet: bool,
    sist_sett: Option<i64>,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO fil (ar, navn, subfolder, fil, hash, opplastet, sist_sett)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(ar, navn, subfolder, fil) DO UPDATE SET
             hash = COALESCE(excluded.hash, hash),
             opplastet = MAX(opplastet, excluded.opplastet),
             sist_sett = COALESCE(excluded.sist_sett, sist_sett)",
        rusqlite::params![ar, navn, subfolder, fil, hash, opplastet as i64, sist_sett],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Oppdater vurderingsmeta på én fil-rade (fra sidecar-scan eller server-synk).
#[allow(clippy::too_many_arguments)]
pub fn set_meta(
    db: &Connection,
    ar: i64,
    navn: &str,
    subfolder: &str,
    fil: &str,
    rating: i64,
    flag: bool,
    tags: &[String],
    rotasjon: i64,
    sidecar_mtime_ms: i64,
    meta_endret_ms: i64,
) -> Result<(), String> {
    db.execute(
        "UPDATE fil SET rating = ?5, flag = ?6, tags = ?7, rotasjon = ?8,
             sidecar_mtime_ms = ?9, meta_endret_ms = ?10
         WHERE ar = ?1 AND navn = ?2 AND subfolder = ?3 AND fil = ?4",
        rusqlite::params![
            ar,
            navn,
            subfolder,
            fil,
            rating,
            flag as i64,
            serde_json::to_string(tags).unwrap_or_else(|_| "[]".into()),
            rotasjon,
            sidecar_mtime_ms,
            meta_endret_ms
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Server-tilstand på én fil (fra /bilder-strmmen).
pub fn set_server_meta(
    db: &Connection,
    ar: i64,
    navn: &str,
    subfolder: &str,
    fil: &str,
    server_meta_endret_ms: i64,
    server_hash: Option<&str>,
) -> Result<(), String> {
    db.execute(
        "UPDATE fil SET server_meta_endret_ms = ?5, server_hash = ?6
         WHERE ar = ?1 AND navn = ?2 AND subfolder = ?3 AND fil = ?4",
        rusqlite::params![ar, navn, subfolder, fil, server_meta_endret_ms, server_hash],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Registrér/oppdatér et prosjekt.
/// Scan-rad: filen finnes p disk med en strrelse. Bevarer opplastet,
/// hash og vurderingsmeta (ingen nullstilling) — en re-scan nullstiller aldri.
pub fn sett_fil_scan(
    db: &Connection,
    ar: i64,
    navn: &str,
    subfolder: &str,
    fil: &str,
    size: i64,
    sist_sett: i64,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO fil (ar, navn, subfolder, fil, size, sist_sett)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(ar, navn, subfolder, fil) DO UPDATE SET
             size = excluded.size,
             sist_sett = excluded.sist_sett",
        rusqlite::params![ar, navn, subfolder, fil, size, sist_sett],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Full biblioteksscan inn i katalogen: r/*/* (raw/bilde, ikke sidecarer).
/// Returnerer (prosjekter, filer). Kaller aldri sletting.
pub fn scan_bibliotek(db: &Connection, library_root: &Path) -> Result<(usize, usize), String> {
    let naa = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let mut n_prosjekter = 0usize;
    let mut n_filer = 0usize;
    let years = match std::fs::read_dir(library_root) {
        Ok(rd) => rd,
        Err(_) => return Ok((0, 0)),
    };
    for year_entry in years.flatten() {
        let year_dir = year_entry.path();
        if !year_dir.is_dir() {
            continue;
        }
        let ar: i64 = match year_entry.file_name().to_string_lossy().parse() {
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
            let navn = p.file_name().to_string_lossy().to_string();
            if navn.starts_with('.') {
                continue;
            }
            set_prosjekt(db, ar, &navn, false, Some(&project_dir.to_string_lossy()))?;
            n_prosjekter += 1;
            for sub in ["raw", "bilde"] {
                if let Ok(rd) = std::fs::read_dir(project_dir.join(sub)) {
                    for f in rd.flatten() {
                        let fname = f.file_name().to_string_lossy().to_lowercase();
                        if fname.starts_with('.')
                            || fname.ends_with(".xmp")
                            || fname.ends_with(".rrdata")
                        {
                            continue;
                        }
                        if !f.path().is_file() {
                            continue;
                        }
                        let size = f.metadata().map(|m| m.len()).unwrap_or(0) as i64;
                        sett_fil_scan(
                            db,
                            ar,
                            &navn,
                            sub,
                            &f.file_name().to_string_lossy(),
                            size,
                            naa,
                        )?;
                        n_filer += 1;
                    }
                }
            }
        }
    }
    Ok((n_prosjekter, n_filer))
}

pub fn set_prosjekt(
    db: &Connection,
    ar: i64,
    navn: &str,
    on_server: bool,
    lokal_sti: Option<&str>,
) -> Result<(), String> {
    db.execute(
        "INSERT INTO prosjekt (ar, navn, on_server, lokal_sti)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(ar, navn) DO UPDATE SET
             on_server = MAX(on_server, excluded.on_server),
             lokal_sti = COALESCE(excluded.lokal_sti, lokal_sti)",
        rusqlite::params![ar, navn, on_server as i64, lokal_sti],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Cache server-treet (uendret JSON-format fra sync.rs).
pub fn lagre_server_tre(db: &Connection, fetched_at: i64, json: &str) -> Result<(), String> {
    db.execute(
        "INSERT INTO server_tre (id, fetched_at, json) VALUES (1, ?1, ?2)
         ON CONFLICT(id) DO UPDATE SET fetched_at = excluded.fetched_at, json = excluded.json",
        rusqlite::params![fetched_at, json],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn les_server_tre(db: &Connection) -> Option<(i64, String)> {
    db.query_row("SELECT fetched_at, json FROM server_tre WHERE id = 1", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .ok()
}

/// Migrer eksisterende `<bibliotek>/.fuji-transfer/state.json` (uploaded-kart
/// + cachet server-tre) inn i db. Idempotent: rader med samme nøkkel opp-
/// dateres (opplastet-status MAX bevares).
pub fn migrer_state_json(db: &Connection, library_root: &Path) -> Result<usize, String> {
    let sti = library_root.join(".fuji-transfer").join("state.json");
    let json = match std::fs::read_to_string(&sti) {
        Ok(j) => j,
        Err(_) => return Ok(0), // ingenting  migrere
    };
    let state: crate::sync::AppState =
        serde_json::from_str(&json).map_err(|e| format!("ugyldig state.json: {e}"))?;
    let mut n = 0;
    for (navn, ps) in &state.projects {
        let ar = ps.year.unwrap_or(0) as i64;
        set_prosjekt(db, ar, navn, true, None)?;
        for (fil, up) in &ps.uploaded {
            oppdater_fil(db, ar, navn, "raw", fil, None, true, Some(up.uploaded_at as i64))?;
            n += 1;
        }
    }
    if let Some(tree) = &state.server_tree {
        let json = serde_json::to_string(tree).map_err(|e| e.to_string())?;
        lagre_server_tre(db, tree.fetched_at as i64, &json)?;
    }
    Ok(n)
}

/// Diagnose: (antall prosjekter, antall filer, server_tre cachet?)
pub fn katalog_status(db: &Connection) -> (i64, i64, bool) {
    let prosjekter: i64 = db
        .query_row("SELECT COUNT(*) FROM prosjekt", [], |r| r.get(0))
        .unwrap_or(0);
    let filer: i64 = db
        .query_row("SELECT COUNT(*) FROM fil", [], |r| r.get(0))
        .unwrap_or(0);
    let tre = les_server_tre(db).is_some();
    (prosjekter, filer, tre)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(navn: &str) -> (Connection, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ft-katalog-test-{navn}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = aapne(&dir.join("katalog.db")).unwrap();
        (db, dir)
    }

    #[test]
    fn crud_og_scan_bevarer_rader() {
        let (db, dir) = temp_db("crud");
        set_prosjekt(&db, 2026, "Test", true, Some("/noe/bib/2026/Test")).unwrap();
        oppdater_fil(&db, 2026, "Test", "raw", "DSCF0001.RAF", Some("aa64"), true, Some(100))
            .unwrap();
        set_meta(&db, 2026, "Test", "raw", "DSCF0001.RAF", 3, true, &["jul".into()], 0, 500, 500)
            .unwrap();
        set_server_meta(&db, 2026, "Test", "raw", "DSCF0001.RAF", 600, Some("aa64")).unwrap();

        let rad = &filer_for_prosjekt(&db, 2026, "Test")[0];
        assert!(rad.opplastet && rad.flag && rad.rating == 3 && rad.server_hash.as_deref() == Some("aa64"));

        // Re-scan uten fil: raden BEVARES (aldri automatisk sletting)
        oppdater_fil(&db, 2026, "Test", "raw", "DSCF0001.RAF", Some("aa64"), true, None).unwrap();
        assert_eq!(filer_for_prosjekt(&db, 2026, "Test").len(), 1);

        // db overlever "biblioteksomdping": katalogen er ikke i biblioteket
        assert!(dir.join("katalog.db").exists());
        assert!(!dir.join("raw").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrerer_state_json() {
        let (db, dir) = temp_db("migrer");
        // Syntetisk bibliotek med state.json
        let bib = dir.join("bib");
        std::fs::create_dir_all(bib.join(".fuji-transfer")).unwrap();
        std::fs::write(
            bib.join(".fuji-transfer/state.json"),
            r#"{
  "projects": {
    "Familiebilder": { "year": 2026, "uploaded": { "DSCF1756.RAF": { "size": 123, "uploaded_at": 1700000000 } } }
  },
  "server_tree": { "fetched_at": 1700000100, "projects": [ { "year": 2026, "name": "Familiebilder", "image_count": 1 } ] }
}"#,
        )
        .unwrap();
        let n = migrer_state_json(&db, &bib).unwrap();
        assert_eq!(n, 1);
        let rad = &filer_for_prosjekt(&db, 2026, "Familiebilder")[0];
        assert!(rad.opplastet);
        let (fetched_at, _) = les_server_tre(&db).unwrap();
        assert_eq!(fetched_at, 1700000100);
        // Idempotent: migrering nr 2 endrer ingenting negativt
        assert_eq!(migrer_state_json(&db, &bib).unwrap(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod utvidet_tests {
    use super::*;

    fn temp_db(navn: &str) -> (Connection, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ft-katalog-utv-{navn}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        (aapne(&dir.join("katalog.db")).unwrap(), dir)
    }

    #[test]
    fn meta_roundtrip_med_tags_og_rotasjon() {
        let (db, dir) = temp_db("meta");
        set_prosjekt(&db, 2026, "P", false, Some("/bib/2026/P")).unwrap();
        oppdater_fil(&db, 2026, "P", "raw", "A.RAF", None, false, Some(10)).unwrap();
        set_meta(&db, 2026, "P", "raw", "A.RAF", 4, false, &["tag1".into(), "T2".into()], 90, 111, 222)
            .unwrap();
        let rad = &filer_for_prosjekt(&db, 2026, "P")[0];
        assert_eq!(rad.rating, 4);
        assert_eq!(rad.tags, vec!["tag1", "T2"]);
        assert_eq!(rad.rotasjon, 90);
        assert_eq!(rad.sidecar_mtime_ms, 111);
        assert_eq!(rad.meta_endret_ms, 222);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn oppdater_fil_bevarer_hash_ved_none_og_max_av_opplastet() {
        let (db, dir) = temp_db("coalesce");
        oppdater_fil(&db, 2026, "P", "raw", "A.RAF", Some("ha"), true, Some(5)).unwrap();
        // Ny oppdatering uten hash: hash og opplastet bevares
        oppdater_fil(&db, 2026, "P", "raw", "A.RAF", None, true, Some(6)).unwrap();
        let rad = &filer_for_prosjekt(&db, 2026, "P")[0];
        assert_eq!(rad.hash.as_deref(), Some("ha"));
        assert!(rad.opplastet);
        // opplastet kan aldri gr tilbake
        oppdater_fil(&db, 2026, "P", "raw", "A.RAF", None, false, Some(7)).unwrap();
        assert!(filer_for_prosjekt(&db, 2026, "P")[0].opplastet);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn server_meta_og_server_tre_rundtur() {
        let (db, dir) = temp_db("server");
        oppdater_fil(&db, 2026, "P", "raw", "A.RAF", None, true, Some(1)).unwrap();
        set_server_meta(&db, 2026, "P", "raw", "A.RAF", 999, Some("sh")).unwrap();
        let rad = &filer_for_prosjekt(&db, 2026, "P")[0];
        assert_eq!(rad.server_meta_endret_ms, Some(999));
        assert_eq!(rad.server_hash.as_deref(), Some("sh"));

        lagre_server_tre(&db, 1234, r#"{"fetched_at":1234,"projects":[]}"#).unwrap();
        let (fa, json) = les_server_tre(&db).unwrap();
        assert_eq!(fa, 1234);
        assert!(json.contains("fetched_at"));
        // Oppdatering overskriver
        lagre_server_tre(&db, 5678, "{}").unwrap();
        assert_eq!(les_server_tre(&db).unwrap().0, 5678);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn prosjekt_lokal_sti_null_etter_sletting() {
        let (db, dir) = temp_db("slett");
        set_prosjekt(&db, 2026, "P", true, Some("/bib/2026/P")).unwrap();
        // "Slett lokal kopi": lokal_sti settes NULL
        db.execute("UPDATE prosjekt SET lokal_sti = NULL WHERE ar = 2026 AND navn = 'P'", [])
            .unwrap();
        let (ar, navn, on_server, lokal_sti): (i64, String, i64, Option<String>) = db
            .query_row(
                "SELECT ar, navn, on_server, lokal_sti FROM prosjekt WHERE ar = 2026 AND navn = 'P'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!((ar, navn.as_str(), on_server, lokal_sti), (2026, "P", 1, None));
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;

    #[test]
    fn scan_bibliotek_fyller_prosjekter_filer_og_size() {
        let dir = std::env::temp_dir().join(format!("ft-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bib = dir.join("bib");
        // Prosjekt med 2 RAW-filer og 1 JPEG + sidecarer som SKAL hoppes over
        let raw = bib.join("2026/Julen/raw");
        let bilde = bib.join("2026/Julen/bilde");
        std::fs::create_dir_all(&raw).unwrap();
        std::fs::create_dir_all(&bilde).unwrap();
        std::fs::write(raw.join("DSCF0001.RAF"), vec![0u8; 1000]).unwrap();
        std::fs::write(raw.join("DSCF0002.RAF"), vec![0u8; 2000]).unwrap();
        std::fs::write(raw.join("DSCF0002.RAF.xmp"), b"<x/>").unwrap();
        std::fs::write(bilde.join("DSCF0001.JPG"), vec![0u8; 500]).unwrap();
        // Ar-prosjekt til
        let raw2 = bib.join("2025/Vinter/raw");
        std::fs::create_dir_all(&raw2).unwrap();
        std::fs::write(raw2.join("DSCF0100.RAF"), vec![0u8; 300]).unwrap();

        let db = aapne(&dir.join("katalog.db")).unwrap();
        let (p, f) = scan_bibliotek(&db, &bib).unwrap();
        assert_eq!((p, f), (2, 4));

        // File-count/bytes/size fra db
        let (files, bytes): (i64, i64) = db
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(size), 0) FROM fil WHERE ar = 2026 AND navn = 'Julen'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((files, bytes), (3, 3500));
        // Lokal_sti satt p prosjekt-radene
        let lokal: Option<String> = db
            .query_row(
                "SELECT lokal_sti FROM prosjekt WHERE ar = 2026 AND navn = 'Julen'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(lokal.unwrap().ends_with("2026/Julen"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rescan_bevarer_opplastet_og_hash() {
        let dir = std::env::temp_dir().join(format!("ft-scan2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bib = dir.join("bib");
        let raw = bib.join("2026/P/raw");
        std::fs::create_dir_all(&raw).unwrap();
        std::fs::write(raw.join("DSCF0001.RAF"), vec![0u8; 100]).unwrap();
        let db = aapne(&dir.join("katalog.db")).unwrap();
        // Filen er opplastet med hash (fra fr)
        set_prosjekt(&db, 2026, "P", true, None).unwrap();
        oppdater_fil(&db, 2026, "P", "raw", "DSCF0001.RAF", Some("behold"), true, Some(1)).unwrap();
        // Re-scan: opplastet og hash bevarers
        scan_bibliotek(&db, &bib).unwrap();
        let rad = &filer_for_prosjekt(&db, 2026, "P")[0];
        assert!(rad.opplastet);
        assert_eq!(rad.hash.as_deref(), Some("behold"));
        assert_eq!(rad.size, 100);
        std::fs::remove_dir_all(&dir).ok();
    }
}

