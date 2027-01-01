use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use fuji_core::{self as fc, SyncConfig, SyncEvent};

/// Antall kjørende jobber (flere importer kan gå samtidig)
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// libfuji tåler bare én tråd per kamera-tilkobling — én kamera-synk om gangen
static KAMERA_SYNC: AtomicBool = AtomicBool::new(false);

/// Biblioteksroten — brukes av preview-protokollen for å tillate
/// kun filer i biblioteket. Oppdateres av list- og sync-kommandoene.
static BIBLIOTEK_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);


/// Innstillingsfil: `~/.fuji-transfer/innstillinger.json` — Rust-lesbar
/// (LaunchAgent/headless kan lese den uten GUI) og levekstid uavhengig av
/// webview-profilen. Erstatter localStorage.
const INNSTILLINGER_FIL: &str = ".fuji-transfer/innstillinger.json";

fn innstillinger_sti() -> PathBuf {
    hjem().join(INNSTILLINGER_FIL)
}

fn les_innstillingsfil() -> serde_json::Value {
    std::fs::read_to_string(innstillinger_sti())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(serde_json::json!({}))
}

#[tauri::command]
fn les_innstillinger() -> serde_json::Value {
    les_innstillingsfil()
}

#[tauri::command]
fn skriv_innstillinger(data: serde_json::Value) -> Result<(), String> {
    let sti = innstillinger_sti();
    if let Some(parent) = sti.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tekst = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    std::fs::write(sti, tekst).map_err(|e| e.to_string())
}

fn husk_biblioteksrot(dir: &str) {
    let rot = expand_dir(dir);
    if let Ok(mut guard) = BIBLIOTEK_ROOT.lock() {
        *guard = Some(rot);
    }
}

/// Preview-protokoll: `preview://localhost/?sti=<urlencoded abs-sti>`
/// serverer preview-bytes for filer i biblioteket — RAF-er serveres som
/// den innebygde JPEG-en (sammen med XMP-meta vises de i galleriet).
fn preview_protocol(request: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    // spørringsparametre: sti=<urlencoded abs-sti> ELLER url=<server-URL>
    let query = uri.query().unwrap_or("");
    let par = |navn: &str| -> Option<String> {
        query
            .split('&')
            .find_map(|p| p.strip_prefix(&format!("{navn}=")))
            .map(percent_decode)
    };

    // Server-preview: hentes via ureq — WebKit blokkerer http fra
    // tauri://-opphav, så ALT server-trafikk går gjennom Rust.
    if let Some(url) = par("url") {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return tauri::http::Response::builder()
                .status(403)
                .body(Vec::new())
                .unwrap();
        }
        return match ureq::get(&url)
            .timeout(std::time::Duration::from_secs(30))
            .call()
        {
            Ok(resp) => {
                let mime = resp
                    .header("Content-Type")
                    .unwrap_or("image/webp")
                    .to_string();
                let mut data = Vec::new();
                use std::io::Read as _;
                let _ = resp
                    .into_reader()
                    .take(20 * 1024 * 1024)
                    .read_to_end(&mut data);
                tauri::http::Response::builder()
                    .header("Content-Type", mime)
                    .header("Cache-Control", "private, max-age=3600")
                    .body(data)
                    .unwrap()
            }
            Err(_) => tauri::http::Response::builder()
                .status(404)
                .body(Vec::new())
                .unwrap(),
        };
    }

    let sti = par("sti").map(|s| expand_dir(&s)).unwrap_or_default();

    let ok_sti = |sti: &PathBuf| -> bool {
        if sti.as_os_str().is_empty() {
            return false;
        }
        // Kun bilde/RAF-utvidelser, og kun inne i biblioteksroten
        let navn = sti
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if fc::classify(&navn) == "other" {
            return false;
        }
        match BIBLIOTEK_ROOT.lock().ok().and_then(|g| g.clone()) {
            Some(rot) => sti.starts_with(&rot),
            None => {
                // Self-heal: roten er husket frst ved frste biblioteks-kall;
                // les den fra innstillingsfilen s previews virker umiddelbart
                // etter omstart (import-drawers thumbnails etc.).
                let d = les_innstillingsfil()
                    .get("dir")
                    .and_then(|v| v.as_str())
                    .map(expand_dir);
                match d {
                    Some(rot) if sti.starts_with(&rot) => {
                        husk_biblioteksrot(&rot.to_string_lossy());
                        true
                    }
                    _ => false,
                }
            }
        }
    };

    if !ok_sti(&sti) {
        return tauri::http::Response::builder()
            .status(403)
            .body(Vec::new())
            .unwrap();
    }
    // webp-previews i .preview/ — identisk med serverens konvensjon
    // (<prosjekt>/.preview/<fil>.webp): genereres ved behov og gjenbrukes.
    // Samtidighetsgrense: maks 8 parallelle preview-genereringer, ellers
    // kan mange samtidige img-forespørsler starte like mange dekodetråder.
    const MAKS_PARALLELE: usize = 8;
    static PREVIEW_KOE: std::sync::OnceLock<
        std::sync::Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
    > = std::sync::OnceLock::new();
    let ko = PREVIEW_KOE.get_or_init(|| {
        std::sync::Arc::new((std::sync::Mutex::new(0usize), std::sync::Condvar::new()))
    });
    {
        let (lock, cvar) = &**ko;
        let mut teller = lock.lock().unwrap();
        while *teller >= MAKS_PARALLELE {
            teller = cvar.wait(teller).unwrap();
        }
        *teller += 1;
    }
    struct SlippKo(std::sync::Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>);
    impl Drop for SlippKo {
        fn drop(&mut self) {
            let (lock, cvar) = &*self.0;
            let mut teller = lock.lock().unwrap();
            *teller -= 1;
            cvar.notify_one();
        }
    }
    let _vakt = SlippKo(ko.clone());

    let subfolder = sti
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string());
    let project_dir = sti
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());
    let entry = sti
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    match (project_dir, subfolder, entry) {
        (Some(pdir), Some(sub), entry) if !entry.is_empty() => {
            match fc::preview_bytes(&pdir, &sub, &entry) {
                Ok((data, mime)) => tauri::http::Response::builder()
                    .header("Content-Type", mime)
                    .header("Cache-Control", "private, max-age=3600")
                    .body(data)
                    .unwrap(),
                Err(_) => tauri::http::Response::builder()
                    .status(404)
                    .body(Vec::new())
                    .unwrap(),
            }
        }
        _ => tauri::http::Response::builder()
            .status(404)
            .body(Vec::new())
            .unwrap(),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut ut = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        ut.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        ut.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                ut.push(b' ');
                i += 1;
            }
            b => {
                ut.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&ut).to_string()
}

#[derive(Serialize, Clone)]
struct SyncEventPayload {
    #[serde(rename = "type")]
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    year: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mappe: Option<String>,
    sti: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<usize>,
}

fn payload(kind: &str) -> SyncEventPayload {
    SyncEventPayload {
        kind: kind.into(),
        camera: None,
        file: None,
        done: None,
        index: None,
        total: None,
        count: None,
        year: None,
        mappe: None,
        sti: None,
        project: None,
        reason: None,
        text: None,
    }
}

fn map_event(ev: SyncEvent, app: &AppHandle) {
    let p = match ev {
        SyncEvent::Waiting => payload("waiting"),
        SyncEvent::Registered => payload("registered"),
        SyncEvent::Connected { camera } => {
            let mut p = payload("connected");
            p.camera = Some(camera);
            p
        }
        SyncEvent::Listing { count } => {
            let mut p = payload("listing");
            p.count = Some(count);
            p
        }
        SyncEvent::LocalFilePlaced {
            file,
            year,
            mappe,
            sti,
        } => {
            let mut p = payload("local-file-placed");
            p.file = Some(file);
            p.year = Some(year);
            p.mappe = Some(mappe.to_string());
            p.sti = Some(sti);
            p
        }
        SyncEvent::Staging { path, year, files } => {
            let mut p = payload("staging");
            p.text = Some(path);
            p.year = Some(year);
            p.count = Some(files);
            p
        }
        SyncEvent::DownloadStarted { file, total } => {
            let mut p = payload("download-started");
            p.file = Some(file);
            p.total = Some(total);
            p
        }
        SyncEvent::DownloadProgress { file, done, total } => {
            let mut p = payload("download-progress");
            p.file = Some(file);
            p.done = Some(done);
            p.total = Some(total);
            p
        }
        SyncEvent::DownloadDone { file, sti, index, total } => {
            let mut p = payload("download-done");
            p.file = Some(file);
            p.sti = Some(sti);
            p.index = Some(index);
            p.total = Some(total as u64);
            p
        }
        SyncEvent::Hashing { file } => {
            let mut p = payload("hashing");
            p.file = Some(file);
            p
        }
        SyncEvent::UploadStarted { file, total } => {
            let mut p = payload("upload-started");
            p.file = Some(file);
            p.total = Some(total);
            p
        }
        SyncEvent::UploadProgress { file, done, total } => {
            let mut p = payload("upload-progress");
            p.file = Some(file);
            p.done = Some(done);
            p.total = Some(total);
            p
        }
        SyncEvent::Skipped { file } => {
            let mut p = payload("skipped");
            p.file = Some(file);
            p
        }
        SyncEvent::Uploaded { file, project, index, total } => {
            let mut p = payload("uploaded");
            p.file = Some(file);
            p.project = Some(project);
            p.index = Some(index);
            p.total = Some(total as u64);
            p
        }
        SyncEvent::UploadFailed { file, error } => {
            let mut p = payload("upload-failed");
            p.file = Some(file);
            p.reason = Some(error);
            p
        }
        SyncEvent::UploadSkipped { file, reason } => {
            let mut p = payload("upload-skipped");
            p.file = Some(file);
            p.reason = Some(reason);
            p
        }
        SyncEvent::ImportStarted { source, files } => {
            let mut p = payload("import-started");
            p.text = Some(source);
            p.count = Some(files);
            p
        }
        SyncEvent::TreeUpdated { count } => {
            let mut p = payload("tree-updated");
            p.count = Some(count);
            p
        }
        SyncEvent::Message(text) => {
            let mut p = payload("message");
            p.text = Some(text.to_string());
            p
        }
        SyncEvent::Done {
            placed,
            skipped,
            uploaded,
            failed,
        } => {
            let mut p = payload("done");
            p.count = Some(placed);
            p.total = Some(skipped as u64);
            p.done = Some(uploaded as u64);
            p.year = Some(failed as u32);
            p
        }
    };
    let _ = app.emit("sync-event", &p);
}

fn expand_dir(dir: &str) -> PathBuf {
    if let Some(rest) = dir.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(dir)
}

fn begin_job() -> Result<(), String> {
    // Flere importer kan kjøre samtidig (kilder og mål er separate jobber).
    // RUNNING er nå en TELLER (kan ikke blokkere) — sync_running rapporterer
    // "noe kjører", ikke "neste er blokkert". Kameraet har egen lås (libfuji
    // tåler bare én tråd per kamera-tilkobling).
    RUNNING.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

fn finish_job(
    app: &AppHandle,
    project: &str,
    res: Result<(usize, usize, usize, usize), fc::Error>,
) {
    RUNNING.fetch_sub(1, Ordering::SeqCst);
    match res {
        Ok((placed, skipped, uploaded, failed)) => {
            let _ = app.emit(
                "sync-finished",
                serde_json::json!({
                    "project": project,
                    "placed": placed,
                    "skipped": skipped,
                    "uploaded": uploaded,
                    "failed": failed,
                }),
            );
        }
        Err(e) => {
            let cancelled = matches!(e, fc::Error::Cancelled);
            let _ = app.emit(
                "sync-failed",
                serde_json::json!({ "cancelled": cancelled, "error": e.to_string() }),
            );
        }
    }
}

#[tauri::command]
fn start_sync(
    app: AppHandle,
    dir: String,
    project: Option<String>,
    year: Option<u32>,
    client_name: Option<String>,
    inject_url: Option<String>,
    samtidighet: Option<usize>,
) -> Result<(), String> {
    // libfuji tåler bare én tråd per kamera-tilkobling — én kamera-synk om gangen
    if KAMERA_SYNC.swap(true, Ordering::SeqCst) {
        return Err("Kameraet synkroniserer allerede".into());
    }
    begin_job()?;

    let cfg = SyncConfig {
        library_root: expand_dir(&dir),
        client_name: client_name.unwrap_or_else(|| "Skrivebordsapp".into()),
        project: project
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty()),
        year,
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
        samtidighet: samtidighet.unwrap_or(3).clamp(1, 5),
    };

    let handle = app.clone();
    std::thread::spawn(move || {
        let res = fc::run_camera_sync(&cfg, &|ev| map_event(ev, &handle));
        KAMERA_SYNC.store(false, Ordering::SeqCst);
        finish_job(&handle, &cfg.project.clone().unwrap_or_default(), res);
    });
    Ok(())
}

#[tauri::command]
fn import_folder(
    app: AppHandle,
    source_dir: String,
    dir: String,
    project: String,
    year: Option<u32>,
    client_name: Option<String>,
    inject_url: Option<String>,
    samtidighet: Option<usize>,
) -> Result<(), String> {
    let project = project.trim().to_string();
    if project.is_empty() {
        return Err("Prosjektnavn mangler".into());
    }
    begin_job()?;

    let cfg = SyncConfig {
        library_root: expand_dir(&dir),
        client_name: client_name.unwrap_or_else(|| "Skrivebordsapp".into()),
        project: Some(project),
        year,
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
        samtidighet: samtidighet.unwrap_or(3).clamp(1, 5),
    };

    let handle = app.clone();
    let navn = cfg.project.clone().unwrap_or_default();
    std::thread::spawn(move || {
        let ev_handle = handle.clone();
        let on_event: std::sync::Arc<dyn Fn(fc::SyncEvent) + Send + Sync> =
            std::sync::Arc::new(move |ev| map_event(ev, &ev_handle));
        let res = fc::run_folder_import(&cfg, &expand_dir(&source_dir), on_event);
        finish_job(&handle, &navn, res);
    });
    Ok(())
}

#[tauri::command]
fn import_files(
    app: AppHandle,
    files: Vec<String>,
    dir: String,
    project: String,
    year: Option<u32>,
    client_name: Option<String>,
    inject_url: Option<String>,
    samtidighet: Option<usize>,
) -> Result<(), String> {
    let project = project.trim().to_string();
    if project.is_empty() {
        return Err("Prosjektnavn mangler".into());
    }
    if files.is_empty() {
        return Err("Ingen filer valgt".into());
    }
    begin_job()?;

    let cfg = SyncConfig {
        library_root: expand_dir(&dir),
        client_name: client_name.unwrap_or_else(|| "Skrivebordsapp".into()),
        project: Some(project),
        year,
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
        samtidighet: samtidighet.unwrap_or(3).clamp(1, 5),
    };
    let paths: Vec<PathBuf> = files.iter().map(|f| expand_dir(f)).collect();

    let handle = app.clone();
    let navn = cfg.project.clone().unwrap_or_default();
    std::thread::spawn(move || {
        let ev_handle = handle.clone();
        let on_event: std::sync::Arc<dyn Fn(fc::SyncEvent) + Send + Sync> =
            std::sync::Arc::new(move |ev| map_event(ev, &ev_handle));
        let res = fc::run_files_import(&cfg, &paths, on_event);
        finish_job(&handle, &navn, res);
    });
    Ok(())
}

#[tauri::command]
fn push_all_pending(app: AppHandle, dir: String, inject_url: String) -> Result<(), String> {
    begin_job()?;
    let library_root = expand_dir(&dir);
    let handle = app.clone();
    std::thread::spawn(move || {
        let res = fc::push_all_pending(&library_root, &inject_url, &|ev| map_event(ev, &handle));
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        match res {
            Ok((pushed, failed)) => {
                let _ = handle.emit(
                    "sync-finished",
                    serde_json::json!({ "placed": 0, "skipped": 0, "uploaded": pushed, "failed": failed }),
                );
                // Dedikert event for auto-push-jobben — deterministisk
                // kobling (globale sync-finished-events fra andre jobber
                // avsluttet ellers feil jobb).
                let _ = handle.emit(
                    "auto-push-finished",
                    serde_json::json!({ "pushed": pushed, "failed": failed }),
                );
            }
            Err(e) => {
                let _ = handle.emit(
                    "auto-push-finished",
                    serde_json::json!({ "pushed": 0, "failed": 0, "error": e.to_string() }),
                );
            }
        }
    });
    Ok(())
}

#[tauri::command]
async fn refresh_tree(app: AppHandle, _dir: String, inject_url: String) -> Result<usize, String> {
    let _ = app;
    // Hent live og cache KUN i katalogen — aldri state.json i biblioteket
    // (treet skal overleve biblioteksomdping/-sletting).
    let inject = inject_url;
    tauri::async_runtime::spawn_blocking(move || {
        let url = format!(
            "{}/api/prosjekter",
            inject.trim_end_matches('/')
        );
        let resp = ureq::get(&url)
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .map_err(|e| format!("kunne ikke naa serveren: {e}"))?;
        if resp.status() != 200 {
            return Err(format!("serveren svarte {}", resp.status()));
        }
        let v: serde_json::Value =
            resp.into_json().map_err(|e| format!("ugyldig respons: {e}"))?;
        let mut projects = Vec::new();
        if let Some(list) = v["projects"].as_array() {
            for p in list {
                projects.push(fc::ServerTreeEntry {
                    year: p["year"].as_u64().unwrap_or(0) as u32,
                    name: p["name"].as_str().unwrap_or("").to_string(),
                    image_count: p["imageCount"].as_u64(),
                });
            }
        }
        let count = projects.len();
        let tree = fc::ServerTree {
            fetched_at: now_secs() as u64,
            projects,
        };
        let db = fc::katalog::aapne(&fc::katalog::katalog_sti()).map_err(|e| e.to_string())?;
        let json = serde_json::to_string(&tree).map_err(|e| e.to_string())?;
        fc::katalog::lagre_server_tre(&db, tree.fetched_at as i64, &json)?;
        Ok(count)
    })
    .await
    .map_err(|e| format!("trdfeil: {e}"))?
}

#[tauri::command]
async fn list_projects(_app: AppHandle, dir: String) -> Result<Vec<fc::ProjectInfo>, String> {
    let start = std::time::Instant::now();
    eprintln!("[list_projects] start {dir}");
    let library_root = expand_dir(&dir);
    let online = !les_innstillingsfil()
        .get("injectUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .is_empty();
    // Tungt arbeid (scan av hele biblioteket) skal IKKE p main-trden
    tauri::async_runtime::spawn_blocking(move || {
    let db = fc::katalog::aapne(&fc::katalog::katalog_sti()).map_err(|e| e.to_string())?;

    if !online {
        // Offline: treet kan ligge i biblioteket (state.json) — uendret.
        return Ok(fc::list_local_projects(&library_root));
    }

    // Online: katalogen er kilden. Fyll den fra biblioteket (scan bevarer
    // opplastet/meta) og les treet fra db — prosjekter uten lokal mappe
    // (bare server) vises likevel.
    let _ = fc::katalog::migrer_state_json(&db, &library_root);
    let _ = fc::katalog::scan_bibliotek(&db, &library_root);
    let mut stmt = db
        .prepare(
            "SELECT ar, navn, on_server, lokal_sti FROM prosjekt ORDER BY ar, navn",
        )
        .map_err(|e| e.to_string())?;
    let rader: Vec<(i64, String, i64, Option<String>)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map(|r| r.filter_map(|x| x.ok()).collect())
        .map_err(|e| e.to_string())?;
    eprintln!("[list_projects] scan+db ferdig p {} ms", start.elapsed().as_millis());
    let mut ut = Vec::new();
    for (ar, navn, on_server, lokal_sti) in rader {
        // lokal_sti valideres mot NVRENDE biblioteksrot: etter bytte/omdping
        // er den gamle stien foreldet — da er lokal kopi borte (db-nullstilles)
        // og prosjektet vises fra serveren.
        let sti_gyldig = lokal_sti
            .as_deref()
            .map(|s| {
                !s.is_empty()
                    && std::fs::metadata(s).map(|m| m.is_dir()).unwrap_or(false)
                    && Path::new(s).starts_with(&library_root)
            })
            .unwrap_or(false);
        if lokal_sti.is_some() && !sti_gyldig {
            let _ = db.execute(
                "UPDATE prosjekt SET lokal_sti = NULL WHERE ar = ?1 AND navn = ?2",
                rusqlite::params![ar, navn],
            );
        }
        let har_lokal = sti_gyldig;
        let (files, bytes, opplastede): (i64, i64, i64) = db
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(size), 0),
                        SUM(CASE WHEN opplastet = 1 THEN 1 ELSE 0 END)
                 FROM fil WHERE ar = ?1 AND navn = ?2",
                rusqlite::params![ar, navn],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap_or((0, 0, 0));
        ut.push(fc::ProjectInfo {
            year: ar as u32,
            name: navn,
            // Uten gyldig lokal kopi er filene kun p serveren
            files: if har_lokal { files as usize } else { 0 },
            bytes: if har_lokal { bytes as u64 } else { 0 },
            uploaded: opplastede as usize,
            uploaded_at: None,
            on_server: on_server == 1,
        });
    }
    eprintln!("[list_projects] ferdig p {} ms", start.elapsed().as_millis());
    Ok(ut)
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

#[tauri::command]
async fn get_server_tree(_dir: String) -> Result<Option<fc::ServerTree>, String> {
    // Katalogen (db) er primr — den overlever biblioteksomdping.
    // Async + spawn_blocking: db/fs-lesing skal ikke ligge p main-trden.
    tauri::async_runtime::spawn_blocking(move || {
        let db = fc::katalog::aapne(&fc::katalog::katalog_sti()).map_err(|e| e.to_string())?;
        if let Some((_, json)) = fc::katalog::les_server_tre(&db) {
            if let Ok(t) = serde_json::from_str::<fc::ServerTree>(&json) {
                return Ok(Some(t));
            }
        }
        let state = fc::load_state(&expand_dir(&_dir));
        Ok(state.server_tree)
    })
    .await
    .map_err(|e| format!("trdfeil: {e}"))?
}

/// Monterte volumer som kan være minnekort / kamera (/Volumes på macOS,
/// /media og /mnt som fallback). Kandidater til import-forslag.
#[derive(serde::Serialize)]
pub struct MountInfo {
    pub path: String,
    pub name: String,
    /// "kamera" | "sd" | "usb" | "disk" — styrer ikonet i kildekortene
    pub kind: String,
}

#[tauri::command]
async fn list_mounts() -> Result<Vec<MountInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || {
    let mut out = Vec::new();
    let roots = ["/Volumes", "/media", "/mnt"];
    for root in roots {
        let rd = match std::fs::read_dir(root) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            // Utfyllingsvolumer som alltid finnes på macOS kan aldri være
            // importkilder; "Macintosh HD" og dataskiver skal ikke foreslås.
            if root == "/Volumes" && (name == "Macintosh HD" || name.contains("Recovery")) {
                continue;
            }
            let path_s = path.to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            let kind = if path.join("DCIM").is_dir()
                || lower.contains("camera")
                || lower.contains("kamera")
                || lower.contains("fuji")
                || lower.contains("eos")
            {
                "kamera"
            } else if lower.contains("sd") || lower.contains("sdhc") || lower.contains("kort") {
                "sd"
            } else if lower.contains("usb") || lower.contains("pennie") {
                "usb"
            } else {
                "disk"
            };
            out.push(MountInfo {
                path: path_s,
                name,
                kind: kind.to_string(),
            });
        }
    }
    Ok(out)
    })
    .await
    .map_err(|e| format!("trdfeil: {e}"))?
}

/// Skriv vurdering/tagg til sidecaren i det lokale prosjektet
/// (samme XMP-format som bilde-inject).
#[tauri::command]
async fn oppdater_lokal_meta(
    dir: String,
    year: u32,
    project: String,
    subfolder: String,
    file: String,
    rating: i32,
    tags: Vec<String>,
    flag: bool,
) -> Result<(), String> {
    // Sidecar-skrivning (XMP/RRDATA) p egen trd — ikke main
    tauri::async_runtime::spawn_blocking(move || {
    let bilde = expand_dir(&dir)
        .join(year.to_string())
        .join(&project)
        .join(&subfolder)
        .join(&file);
    // Ivakt: bare filer i det lokale biblioteket
    let canonical = bilde.canonicalize().map_err(|e| e.to_string())?;
    let root = expand_dir(&dir).canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root) {
        return Err("Filen er utenfor biblioteksroten".into());
    }
    fc::oppdater_sidecar(&canonical, &fc::BildeMeta { rating, flag, tags: tags.clone() })
        .map_err(|e| e.to_string())?;
    // .rrdata ved siden av — slik at rating/flagg registreres i RapidRAW
    // (RapidRAW leser sitt eget JSON-format, XMP er ikke alltid nok).
    fc::skriv_rrdata(&canonical, &fc::BildeMeta { rating, flag, tags })
        .map(|_| ())
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("trdfeil: {e}"))?
}

#[tauri::command]
fn assign_staging(
    app: AppHandle,
    staging: String,
    dir: String,
    project: String,
    year: Option<u32>,
    inject_url: Option<String>,
) -> Result<(), String> {
    let project = project.trim().to_string();
    if project.is_empty() {
        return Err("Prosjektnavn mangler".into());
    }
    begin_job()?;

    let library_root = expand_dir(&dir);
    let staging_path = expand_dir(&staging);
    let inject = inject_url.filter(|u| !u.trim().is_empty());
    let y = year.unwrap_or_else(|| {
        fc::today_date()
            .get(0..4)
            .and_then(|s| s.parse().ok())
            .unwrap_or(2026)
    });

    let handle = app.clone();
    std::thread::spawn(move || {
        let res = fc::flytt_staging_til_prosjekt(
            &library_root,
            &staging_path,
            y,
            &project,
            inject.as_deref(),
            &|ev| map_event(ev, &handle),
        );
        finish_job(&handle, &project, res);
    });
    Ok(())
}

/// Tunge kommandoer er `async` — synkrone Tauri-kommandoer kjører på
/// main-tråden og fryser hele appen mens nettverkslesing pågår.
#[tauri::command]
async fn list_local_bilder(
    _app: AppHandle,
    dir: String,
    year: u32,
    project: String,
) -> Result<Vec<fc::LokalBilde>, String> {
    husk_biblioteksrot(&dir);
    tauri::async_runtime::spawn_blocking(move || {
        fc::list_prosjekt_bilder(&expand_dir(&dir), year, &project).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// Push én lokal fil til bilde-inject (brukes når brukeren rater/flagger
/// en fil som ikke er lastet opp ennå — så kan meta-endepunktet ta den).
#[tauri::command]
async fn push_fil(
    dir: String,
    year: u32,
    project: String,
    subfolder: String,
    file: String,
    inject_url: String,
) -> Result<(), String> {
    husk_biblioteksrot(&dir);
    let bilde = expand_dir(&dir)
        .join(year.to_string())
        .join(&project)
        .join(&subfolder)
        .join(&file);
    let size = std::fs::metadata(&bilde)
        .map(|m| m.len())
        .map_err(|e| e.to_string())?;
    let rot = expand_dir(&dir);
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        fc::push_single_file(&inject_url, year, &project, &bilde, &|_| {})
            .map_err(|e| e.to_string())?;
        fc::mark_uploaded_file(&rot, year, &project, &file, size).map_err(|e| e.to_string())?;
        // Katalogen: filen er opplastet, med innholds-hash
        let db = fc::katalog::aapne(&fc::katalog::katalog_sti()).map_err(|e| e.to_string())?;
        fc::katalog::set_prosjekt(&db, year as i64, &project, true, None)?;
        let hash = fc::sha256_fil(&bilde).ok();
        fc::katalog::oppdater_fil(
            &db,
            year as i64,
            &fc::sync::sanitize_project(&project),
            &subfolder,
            &file,
            hash.as_deref(),
            true,
            Some(now_ms()),
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// Hent et prosjekts bilder fra serveren (NDJSON-strømmen) via ureq —
/// WebKit blokkerer http fra tauri://-opphav, så fetch fra frontend
/// fungerer ikke mot LAN-serveren. Hvert bilde sendes til frontend via
/// Channel idet linjen ankommer — grid-et bygges fortløpende.
#[tauri::command]
async fn hent_server_bilder(
    inject_url: String,
    year: u32,
    project: String,
) -> Result<Vec<serde_json::Value>, String> {
    // NB: nullstiller IKKE biblioteksroten her (tidligere husk("")) — tom
    // rot brt previews og bibliotekskall i senere kall.
    // Returnerer ALLE bilder i ett svar: Tauri-Channel-send fra
    // spawn_blocking kunne henge/deadlocke mot WebKit og frys appen.
    let start = std::time::Instant::now();
    eprintln!("[hent_server_bilder] start {} {}", year, project);
    tauri::async_runtime::spawn_blocking(move || {
        let mut bilder: Vec<serde_json::Value> = Vec::new();
        let url = format!(
            "{}/prosjekt/{year}/{}/bilder",
            inject_url.trim_end_matches('/'),
            fc::sync::uri_sikker(&project)
        );
        let resp = ureq::get(&url)
            .timeout(std::time::Duration::from_secs(60))
            .call()
            .map_err(|e| format!("kunne ikke nå serveren: {e}"))?;
        if resp.status() != 200 {
            return Err(format!("serveren svarte {}", resp.status()));
        }
        let reader = resp.into_reader();
        let mut antall = 0usize;
        use std::io::BufRead as _;
        for linje in std::io::BufReader::new(reader).lines() {
            let linje = linje.map_err(|e| format!("lesefeil: {e}"))?;
            if linje.trim().is_empty() {
                continue;
            }
            if !linje.trim_start().starts_with('{') {
                // HTML-feilside (gateway-pålogging? appens 404?) — si det
                // som det er, i stedet for serde-json-murmur.
                let forst = linje.trim_start().chars().take(80).collect::<String>();
                return Err(format!(
                    "serveren svarte ikke med bildeliste (fikk HTML? {forst}…)"
                ));
            }
            let v: serde_json::Value =
                serde_json::from_str(&linje).map_err(|e| format!("ugyldig respons: {e}"))?;
            if v.get("ferdig").is_some() {
                break;
            }
            bilder.push(v);
            antall += 1;
        }
        eprintln!("[hent_server_bilder] ferdig: {} bilder p {} ms", antall, start.elapsed().as_millis());
        Ok(bilder)
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// Hent serverens bilde-hash for ett prosjekt: (subfolder, file, hash).
/// Krever respons NDJSON med hash-felt (v0.9.7+ server).
fn hent_server_hashes(
    inject_url: &str,
    year: u32,
    project: &str,
) -> Result<Vec<(String, String, Option<String>)>, String> {
    let url = format!(
        "{}/prosjekt/{year}/{}/bilder",
        inject_url.trim_end_matches('/'),
        fc::sync::uri_sikker(project)
    );
    let resp = ureq::get(&url)
        .timeout(std::time::Duration::from_secs(120))
        .call()
        .map_err(|e| format!("kunne ikke naa serveren: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("serveren svarte {}", resp.status()));
    }
    let mut ut = Vec::new();
    use std::io::BufRead as _;
    for linje in std::io::BufReader::new(resp.into_reader()).lines() {
        let linje = linje.map_err(|e| format!("lesefeil: {e}"))?;
        if linje.trim().is_empty() {
            continue;
        }
        let v: serde_json::Value =
            serde_json::from_str(&linje).map_err(|e| format!("ugyldig respons: {e}"))?;
        if v.get("ferdig").is_some() {
            break;
        }
        let subfolder = v
            .get("subfolder")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let file = v.get("file").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let hash = v.get("hash").and_then(|x| x.as_str()).map(|s| s.to_string());
        ut.push((subfolder, file, hash));
    }
    Ok(ut)
}

fn skriv_slett_rapport(
    year: u32,
    project: &str,
    antall_lokale: usize,
    rapport: &[String],
    mismatch: usize,
) -> Result<serde_json::Value, String> {
    let logg_sti = slett_logg_sti();
    std::fs::create_dir_all(logg_sti.parent().unwrap()).ok();
    let innhold = format!(
        "Sletting av lokal kopi avbrutt {}\nProsjekt: {}/{}\nLokale filer: {}\nMismatch: {}\n\n{}\n",
        tid_kort(),
        year,
        project,
        antall_lokale,
        mismatch,
        rapport.join("\n")
    );
    std::fs::write(&logg_sti, innhold)
        .map_err(|e| format!("kunne ikke skrive rapport: {e}"))?;
    Ok(serde_json::json!({
        "slettet": false,
        "rapport": logg_sti.to_string_lossy(),
        "mismatch": mismatch
    }))
}

fn slett_logg_sti() -> PathBuf {
    hjem()
        .join(".fuji-transfer/logs")
        .join(format!("slett-{}.log", tid_kort()))
}

/// Lokal tid (YYYYMMDD-HHMMSS) — macOS `date`.
fn tid_kort() -> String {
    let ut = std::process::Command::new("date")
        .arg("+%Y%m%d-%H%M%S")
        .output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    String::from_utf8_lossy(&ut).trim().to_string()
}

/// Flytt en sti til macOS papirkurven via Finder (gjenopprettbar, aldri rm).
fn papirkurv_via_finder(sti: &Path) -> Result<(), String> {
    // Native FileManager.trashItem (trash-crate) — rask; Finder-AppleScript
    // tok 30+ sekunder for et prosjekt og ga en fryst-opplevelse.
    match trash::delete(sti) {
        Ok(()) => Ok(()),
        Err(e) => {
            eprintln!("[slett] trash-crate feilet ({e}) — fallback til Finder");
            let script = format!(
                "tell application \"Finder\" to delete POSIX file \"{}\"",
                sti.to_string_lossy()
            );
            let ut = std::process::Command::new("osascript")
                .args(["-e", &script])
                .output()
                .map_err(|err| format!("kunne ikke kjoere osascript: {err}"))?;
            if !ut.status.success() {
                return Err(format!(
                    "Finder-flytting feilet: {}",
                    String::from_utf8_lossy(&ut.stderr)
                ));
            }
            Ok(())
        }
    }
}

/// "Slett lokal kopi": hash-sjekk hver lokal fil mot serveren, og ved FULL
/// match flyttes prosjektmappen til macOS papirkurven (Finder) — aldri rm.
/// Ved mismatch/utilgjengelig server: ingenting slettes; rapport i loggfil.
/// Frontend-feillogg: append til ~/.fuji-transfer/frontend.log —
/// overlever krsj/omstart (addLog i JS er kun in-memory).
#[tauri::command]
fn logg_linje(tekst: String) {
    let sti = innstillinger_sti()
        .parent()
        .map(|p| p.join("frontend.log"))
        .unwrap_or_else(|| std::path::PathBuf::from("frontend.log"));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(sti) {
        use std::io::Write as _;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ts}] {tekst}");
    }
}

#[tauri::command]
async fn slett_forbered(
    dir: String,
    year: u32,
    project: String,
) -> Result<serde_json::Value, String> {
    let prosjekt_sti = expand_dir(&dir).join(year.to_string()).join(&project);
    tauri::async_runtime::spawn_blocking(move || {
        slett_forbered_sync(&prosjekt_sti, &inject_url_fra_innstillinger(), year, &project)
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

#[tauri::command]
async fn slett_fullfor(
    dir: String,
    year: u32,
    project: String,
) -> Result<serde_json::Value, String> {
    let library_root = expand_dir(&dir);
    let prosjekt_sti = library_root.join(year.to_string()).join(&project);
    tauri::async_runtime::spawn_blocking(move || {
        slett_fullfor_sync(&prosjekt_sti, &library_root, year, &project)
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

fn inject_url_fra_innstillinger() -> String {
    les_innstillingsfil()
        .get("injectUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn slett_forbered_sync(
    prosjekt_sti: &Path,
    inject_url: &str,
    year: u32,
    project: &str,
) -> Result<serde_json::Value, String> {
    // 1) Samle lokale bildefiler (raw/bilde, ikke sidecar)
    let mut lokale: Vec<(String, String, PathBuf)> = Vec::new();
    for sub in ["raw", "bilde"] {
        let sub_dir = prosjekt_sti.join(sub);
        if let Ok(rd) = std::fs::read_dir(&sub_dir) {
            for e in rd.flatten() {
                let navn = e.file_name().to_string_lossy().to_lowercase();
                if navn.starts_with('.') || navn.ends_with(".xmp") || navn.ends_with(".rrdata") {
                    continue;
                }
                if e.path().is_file() {
                    lokale.push((
                        sub.to_string(),
                        e.file_name().to_string_lossy().to_string(),
                        e.path(),
                    ));
                }
            }
        }
    }
    if lokale.is_empty() {
        return Ok(serde_json::json!({
            "ok": false, "antall": 0, "mismatch": 1,
            "rapport": "Ingen lokale filer  slette (prosjektet mangler lokal kopi allerede?)."
        }));
    }

    // 2) Serverens hashes — serveren m svare, ellers avbrytes alt
    let server = hent_server_hashes(inject_url, year, project)
        .map_err(|e| format!("Hash-sjekk mot serveren feilet: {e}. Ingenting slettes."))?;

    // 3) Sammenlign hver lokal fil mot serverens hash (fuji-core::slett)
    let lokale_filer: Vec<fc::slett::LokalFil> = lokale
        .iter()
        .map(|(sub, file, sti)| fc::slett::LokalFil {
            subfolder: sub.clone(),
            fil: file.clone(),
            hash: fc::sha256_fil(sti).ok(),
        })
        .collect();
    let server_filer: Vec<fc::slett::ServerFil> = server
        .iter()
        .map(|(sub, file, hash)| (sub.clone(), file.clone(), hash.clone()))
        .collect();
    match fc::slett::vurder_sletting(&lokale_filer, &server_filer) {
        fc::slett::SlettKonklusjon::FullMatch => Ok(serde_json::json!({
            "ok": true, "antall": lokale.len(), "mismatch": 0
        })),
        fc::slett::SlettKonklusjon::Avbrutt(rapport, mismatch) => {
            eprintln!("slett-forbered: {} avvik", mismatch);
            let fil = skriv_slett_rapport(year, project, lokale.len(), &rapport, mismatch);
            Ok(serde_json::json!({
                "ok": false, "antall": lokale.len(), "mismatch": mismatch,
                "rapport": fil.unwrap_or_else(|e| serde_json::Value::String(e))
            }))
        }
    }
}

/// Fullfr slettingen FORUTSATT at slett_forbered nettopp ga FullMatch
/// (hash-sjekken gjres i forbered-fasen; mellom de to fasene er filene
/// uendret — frontend kaller fullfor sekunder etterp).
fn slett_fullfor_sync(
    prosjekt_sti: &Path,
    library_root_for_state: &Path,
    year: u32,
    project: &str,
) -> Result<serde_json::Value, String> {
    let antall = std::fs::read_dir(prosjekt_sti.join("raw"))
        .map(|rd| rd.count())
        .unwrap_or(0)
        + std::fs::read_dir(prosjekt_sti.join("bilde"))
            .map(|rd| rd.count())
            .unwrap_or(0);
    if antall == 0 {
        return Err("Prosjektmappen mangler allerede — oppdater prosjektlisten.".into());
    }

    papirkurv_via_finder(prosjekt_sti)?;

    // Katalogen: lokal kopi borte (server-kopien bestar)
    let db = fc::katalog::aapne(&fc::katalog::katalog_sti()).map_err(|e| e.to_string())?;
    db.execute(
        "UPDATE prosjekt SET lokal_sti = NULL WHERE ar = ?1 AND navn = ?2",
        rusqlite::params![year as i64, project],
    )
    .map_err(|e| e.to_string())?;

    Ok(serde_json::json!({"slettet": true, "antall": antall}))
}

/// Vis en fil/logg i Finder (for "pne logg"-knappen i toasts).

/// Vis en fil/logg i Finder (for "pne logg"-knappen i toasts).
#[tauri::command]
async fn apne_i_finder(sti: String) -> Result<(), String> {
    // osascript kan ta sekunder — aldri p main-trden
    tauri::async_runtime::spawn_blocking(move || {
    let script = format!(
        "tell application \"Finder\" to reveal POSIX file \"{}\"\nactivate application \"Finder\"",
        sti
    );
    let ut = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if !ut.status.success() {
        return Err(String::from_utf8_lossy(&ut.stderr).to_string());
    }
    Ok(())
    })
    .await
    .map_err(|e| format!("trdfeil: {e}"))?
}

// uri_sikker ligger i fuji-core::sync (med enhetstester)''


/// SHA-256 av en lokal fil — brukes til hash-basert meta-oppdatering
/// (uten å sende hele bildet på nytt).
#[tauri::command]
async fn bilde_hash(
    dir: String,
    year: u32,
    project: String,
    subfolder: String,
    file: String,
) -> Result<String, String> {
    let bilde = expand_dir(&dir)
        .join(year.to_string())
        .join(&project)
        .join(&subfolder)
        .join(&file);
    // Ivakt: bare filer i det lokale biblioteket
    let canonical = bilde.canonicalize().map_err(|e| e.to_string())?;
    let root = expand_dir(&dir).canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root) {
        return Err("Filen er utenfor biblioteksroten".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        fc::sha256_fil(&canonical).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// Splash-skjermen vet ikke når frontend er klar — frontend sier ifra.
/// Viser hovedvinduet og lukker splash-en.
#[tauri::command]
async fn vis_hovedvindu(app: AppHandle) -> Result<(), String> {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.set_focus();
    }
    if let Some(splash) = app.get_webview_window("splash") {
        let _ = splash.close();
    }
    Ok(())
}

/// POST meta (rating/flag/tags) til serveren.
#[tauri::command]
async fn server_meta(
    inject_url: String,
    year: u32,
    project: String,
    file: Option<String>,
    subfolder: Option<String>,
    hash: Option<String>,
    rating: i32,
    tags: Vec<String>,
    flag: bool,
    rotasjon: i32,
    endret_tid: Option<u64>,
) -> Result<(), String> {
    let url = format!(
        "{}/prosjekt/{year}/{}/meta",
        inject_url.trim_end_matches('/'),
        fc::sync::uri_sikker(&project)
    );
    // Enten hash (bildet finnes på serveren fra før — ingen 30 MB-opplasting
    // for å flagge/rate) eller file+subfolder (vanlig meta etter push).
    let mut body = if let Some(h) = hash {
        serde_json::json!({
            "hash": h,
            "rating": rating,
            "tags": tags,
            "flag": flag,
            "rotasjon": rotasjon
        })
    } else {
        serde_json::json!({
            "file": file,
            "subfolder": subfolder,
            "rating": rating,
            "tags": tags,
            "flag": flag,
            "rotasjon": rotasjon
        })
    };
    // Siste-vinner-konflikten: klientens endringstid — serveren avviser en
    // ELDRE endring (web-appens nyere vinner).
    if let Some(t) = endret_tid {
        body["endretTid"] = serde_json::json!(t);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let resp = ureq::post(&url)
            .timeout(std::time::Duration::from_secs(60))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
            .map_err(|e| format!("kunne ikke nå serveren: {e}"))?;
        if resp.status() != 200 {
            return Err(format!("serveren svarte {}", resp.status()));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// POST visningsrotasjon (±90) til serveren.
#[tauri::command]
async fn server_roter(
    inject_url: String,
    year: u32,
    project: String,
    file: String,
    subfolder: String,
    delta: i32,
) -> Result<i32, String> {
    let url = format!(
        "{}/prosjekt/{year}/{}/roter",
        inject_url.trim_end_matches('/'),
        fc::sync::uri_sikker(&project)
    );
    let body = serde_json::json!({ "file": file, "subfolder": subfolder, "delta": delta });
    tauri::async_runtime::spawn_blocking(move || {
        let resp = ureq::post(&url)
            .timeout(std::time::Duration::from_secs(60))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
            .map_err(|e| format!("kunne ikke nå serveren: {e}"))?;
        if resp.status() != 200 {
            return Err(format!("serveren svarte {}", resp.status()));
        }
        let v: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
        Ok(v["rotasjon"].as_i64().unwrap_or(0) as i32)
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// Generer webp-previews for et prosjekt i bakgrunnen, med Channel-event per
/// ferdig fil (også ferdige fra før) slik at frontend kan animerere dem inn.
#[tauri::command]
async fn generer_previews(
    dir: String,
    year: u32,
    project: String,
    on_ferdig: tauri::ipc::Channel<fc::PreviewFremdrift>,
) -> Result<usize, String> {
    husk_biblioteksrot(&dir);
    tauri::async_runtime::spawn_blocking(move || {
        let prosjekt_dir = expand_dir(&dir).join(year.to_string()).join(&project);
        Ok(fc::generer_previews_prosjekt(&prosjekt_dir, |f| {
            let _ = on_ferdig.send(f);
        }))
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/// Opplastingsstatus per prosjekt fra state.json + filtelling: hvor mange av
/// hvert prosjekts filer som er lastet opp. Lar frontend vise fremdrift også
/// når opplastingen kjører i bakgrunnsjobben (utenfor appen).
#[derive(serde::Serialize)]
struct OpplastStatus {
    prosjekt: String,
    year: Option<u32>,
    total: usize,
    opplastet: usize,
}

#[tauri::command]
async fn hent_opplasting_status(dir: String) -> Result<Vec<OpplastStatus>, String> {
    husk_biblioteksrot(&dir);
    tauri::async_runtime::spawn_blocking(move || {
        let rot = expand_dir(&dir);
        // KATALOG-DB ER KILDEN for opplastingsstatus (fil-rader med
        // opplastet-flagg) — state.json i biblioteket er legacy og ryddes
        // ved sletting, s den kan vise foreldet status.
        let mut ut: Vec<OpplastStatus> = Vec::new();
        if let Ok(db) = fc::katalog::aapne(&fc::katalog::katalog_sti()) {
            let mut stmt = db
                .prepare(
                    "SELECT p.ar, p.navn, p.lokal_sti,
                            (SELECT COUNT(*) FROM fil f WHERE f.ar = p.ar AND f.navn = p.navn),
                            (SELECT COUNT(*) FROM fil f WHERE f.ar = p.ar AND f.navn = p.navn
                             AND f.opplastet = 1)
                     FROM prosjekt p ORDER BY p.ar, p.navn",
                )
                .map_err(|e| e.to_string())?;
            let rader: Vec<(i64, String, Option<String>, i64, i64)> = stmt
                .query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })
                .map(|r| r.filter_map(|x| x.ok()).collect())
                .map_err(|e| e.to_string())?;
            for (ar, navn, lokal_sti, db_total, db_opplastet) in rader {
                // total = faktiske lokale filer (read_dir er oppdatert under
                // import; db-radene fyller ut etter scan/push)
                let prosjekt_dir = rot.join(ar.to_string()).join(&navn);
                let mut lokal = 0usize;
                for sub in ["raw", "bilde"] {
                    if let Ok(rd) = std::fs::read_dir(prosjekt_dir.join(sub)) {
                        lokal += rd
                            .flatten()
                            .filter(|e| {
                                let n = e.file_name().to_string_lossy().to_lowercase();
                                !n.starts_with('.') && !n.ends_with(".xmp") && !n.ends_with(".rrdata")
                            })
                            .count();
                    }
                }
                let lokal_kopi = lokal_sti
                    .as_deref()
                    .map(|s| std::fs::metadata(s).map(|m| m.is_dir()).unwrap_or(false))
                    .unwrap_or(false);
                let total = if lokal_kopi { lokal.max(db_total as usize) } else { 0 };
                let opplastet = if lokal_kopi { db_opplastet.max(0) as usize } else { 0 };
                let year = lokal_sti
                    .as_deref()
                    .and_then(|s| s.rsplit('/').nth(1))
                    .and_then(|s| s.parse().ok());
                ut.push(OpplastStatus {
                    prosjekt: navn.clone(),
                    year,
                    total,
                    opplastet,
                });
            }
        }
        // Fallback: state.json hvis katalogen er tom (gammel flyt, ingen migrering enn)
        if ut.is_empty() {
            let state = fc::load_state(&rot);
            for (navn, ps) in &state.projects {
                let year = ps.year;
                let prosjekt_dir = rot
                    .join(year.map(|y| y.to_string()).unwrap_or_default())
                    .join(navn);
                let mut total = 0usize;
                for sub in ["raw", "bilde"] {
                    if let Ok(rd) = std::fs::read_dir(prosjekt_dir.join(sub)) {
                        total += rd
                            .flatten()
                            .filter(|e| {
                                let n = e.file_name().to_string_lossy().to_lowercase();
                                !n.starts_with('.') && !n.ends_with(".xmp") && !n.ends_with(".rrdata")
                            })
                            .count();
                    }
                }
                ut.push(OpplastStatus {
                    prosjekt: navn.clone(),
                    year,
                    total,
                    opplastet: ps.uploaded.len(),
                });
            }
        }
        ut.sort_by(|a, b| b.opplastet.cmp(&a.opplastet));
        Ok(ut)
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Katalog-diagnose: db-sti + radteller + server_tre-cache.
#[tauri::command]
async fn katalog_status() -> Result<serde_json::Value, String> {
    let db = tauri::async_runtime::spawn_blocking(move || {
        let db = fc::katalog::aapne(&fc::katalog::katalog_sti())?;
        // Migrer gammel state.json ved behov (idempotent)
        let i = les_innstillingsfil();
        if let Some(d) = i.get("dir").and_then(|v| v.as_str()) {
            let _ = fc::katalog::migrer_state_json(&db, &expand_dir(d));
        }
        Ok::<_, String>(fc::katalog::katalog_status(&db))
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))??;
    let (prosjekter, filer, tre) = db;
    Ok(serde_json::json!({
        "sti": fc::katalog::katalog_sti().to_string_lossy(),
        "prosjekter": prosjekter,
        "filer": filer,
        "server_tre": tre
    }))
}

/// GET /api/duplikater fra serveren — grupper av samme innhold (SHA-256)
/// lagret flere steder. Les-only oversikt, som web-uiens Duplikater-side.
#[tauri::command]
async fn hent_duplikater(inject_url: String) -> Result<serde_json::Value, String> {
    let url = format!("{}/api/duplikater", inject_url.trim_end_matches('/'));
    tauri::async_runtime::spawn_blocking(move || {
        let resp = ureq::get(&url)
            .timeout(std::time::Duration::from_secs(60))
            .call()
            .map_err(|e| format!("kunne ikke nå serveren: {e}"))?;
        if resp.status() != 200 {
            return Err(format!("serveren svarte {}", resp.status()));
        }
        resp.into_json::<serde_json::Value>()
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

/* ---------------- bakgrunnsopplasting (LaunchAgent) ---------------- */

/// Prøver å finne hjemmemappen (fallback til /Users/<user> er unødvendig —
/// HOME er alltid satt i LaunchAgents-kontekst via skriptet).
fn hjem() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string()))
}

pub const AGENT_LABEL: &str = "xyz.fujitransfer.push";
pub const AGENT_PLIST: &str = "Library/LaunchAgents/xyz.fujitransfer.push.plist";
pub const AGENT_SKRIPT: &str = ".fuji-transfer/push-all.sh";

fn agent_plist_sti() -> PathBuf {
    hjem().join(AGENT_PLIST)
}

/// Fjern LaunchAgent (unload + slett plist). Idempotent.
pub fn fjern_bakgrunnsjobb() {
    let plist = agent_plist_sti();
    if plist.exists() {
        let _ = std::process::Command::new("launchctl")
            .args(["unload", "-w", &plist.to_string_lossy()])
            .output();
        let _ = std::fs::remove_file(&plist);
    }
}

/// Sett opp LaunchAgent som kjører `--push-all` hvert 5. minutt når appen
/// er lukket (skriptet hopper over når appen kjører, og bruker mkdir-lås
/// så aldrige overlapper).
pub fn sett_bakgrunnsjobb(_dir: &Path, _inject_url: &str) -> Result<(), String> {
    let bin = std::env::current_exe().map_err(|e| e.to_string())?;
    // Gammelt bash-skript (forrige oppsett) ryddes bort
    let skript = hjem().join(AGENT_SKRIPT);
    let _ = std::fs::remove_file(&skript);

    let plist = agent_plist_sti();
    if let Some(parent) = plist.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let logg = hjem().join(".fuji-transfer/push-all.log");
    let plist_innhold = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key><string>{label}</string>\n\
         \t<key>Program</key><string>{bin}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>{navn}</string>\n\
         \t\t<string>--agent-run</string>\n\
         \t</array>\n\
         \t<key>StartInterval</key><integer>300</integer>\n\
         \t<key>RunAtLoad</key><false/>\n\
         \t<key>StandardOutPath</key><string>{logg}</string>\n\
         \t<key>StandardErrorPath</key><string>{logg}</string>\n\
         </dict>\n\
         </plist>\n",
        label = AGENT_LABEL,
        bin = bin.to_string_lossy(),
        // argv[0]: prosessnavnet i Aktivitetskontroll/Innstillinger blir
        // appnavnet, ikke "bash" (Program er den kjrbare filen).
        navn = "Fuji Transfer",
        logg = logg.to_string_lossy(),
    );
    std::fs::write(&plist, plist_innhold).map_err(|e| e.to_string())?;

    // Gjen-installasjon: unload (stille) først, så load
    let _ = std::process::Command::new("launchctl")
        .args(["unload", "-w", &plist.to_string_lossy()])
        .output();
    let ut = std::process::Command::new("launchctl")
        .args(["load", "-w", &plist.to_string_lossy()])
        .output()
        .map_err(|e| e.to_string())?;
    if !ut.status.success() {
        return Err(format!(
            "launchctl load feilet: {}",
            String::from_utf8_lossy(&ut.stderr)
        ));
    }
    Ok(())
}

#[tauri::command]
async fn sett_bakgrunnsjobb_cmd(enabled: bool, dir: String, inject_url: String) -> Result<(), String> {
    // plist-skrivning + launchctl — egen trd
    tauri::async_runtime::spawn_blocking(move || {
    if !enabled {
        fjern_bakgrunnsjobb();
        return Ok(());
    }
    if dir.trim().is_empty() || inject_url.trim().is_empty() {
        return Err("Både biblioteksrot og server-URL må være satt".into());
    }
    sett_bakgrunnsjobb(&expand_dir(&dir), inject_url.trim())
    })
    .await
    .map_err(|e| format!("trdfeil: {e}"))?
}

#[tauri::command]
fn bakgrunnsjobb_aktiv() -> bool {
    agent_plist_sti().exists()
}

/// Håndter `--agent-run` (LaunchAgenten): hopper over hvis appen kjører,
/// tar mkdir-låsen (tilsvarer det gamle bash-skriptet) og pusher.
/// Returner true hvis programmet skal avslutte uten å starte GUI-et.
fn handter_agent_run(args: &[String]) -> bool {
    if args.len() < 2 || args[1] != "--agent-run" {
        return false;
    }
    // Appen og agenten skal ikke presse samtidig
    if std::process::Command::new("pgrep")
        .args(["-x", "fuji-transfer"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return true; // appen kjører — ingenting å gjøre
    }
    // mkdir-lås (macOS har ikke flock(1)); fjernes når prosessen slutter
    let las = hjem().join(".fuji-transfer/push-all.lock");
    std::fs::create_dir_all(las.parent().unwrap()).ok();
    if std::fs::create_dir(&las).is_err() {
        return true; // en annen agent-runde kjører
    }
    struct Las(PathBuf);
    impl Drop for Las {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let _vakt = Las(las);

    // send videre til push-all-flyten med samme argument-liste
    let push_args: Vec<String> = std::iter::once("--push-all".to_string())
        .chain(args.iter().skip(2).cloned())
        .collect();
    let _ = handter_push_all_args(&push_args);
    true
}

/// Håndter `--push-all` (bakgrunnsjobben): push alle uopplastede filer og
/// returner true hvis programmet skal avslutte uten å starte GUI-et.
fn handter_push_all_args(args: &[String]) -> bool {
    if args.len() < 2 || args[1] != "--push-all" {
        return false;
    }
    // Uten argumenter: les biblioteksrot og server-URL fra innstillingsfilen
    // — skriptet er da statisk og verdiene er alltid ferske.
    let (dir, url) = if args.len() >= 4 {
        (expand_dir(&args[2]), args[3].clone())
    } else {
        let i = les_innstillingsfil();
        let dir = i
            .get("dir")
            .and_then(|v| v.as_str())
            .map(expand_dir)
            .unwrap_or_default();
        let url = i
            .get("injectUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if dir.as_os_str().is_empty() || url.is_empty() {
            eprintln!("push-all: mangler biblioteksrot eller server-URL i innstillinger.json");
            std::process::exit(1);
        }
        (dir, url)
    };
    let res = fc::push_all_pending(&dir, &url, &|ev| {
        let tekst = match &ev {
            fc::SyncEvent::Uploaded { file, .. } => Some(format!("pushet {file}")),
            fc::SyncEvent::UploadFailed { file, error } => Some(format!("FEIL {file}: {error}")),
            fc::SyncEvent::UploadSkipped { file, reason } => Some(format!("{file}: {reason}")),
            _ => None,
        };
        if let Some(t) = tekst {
            println!("{t}");
        }
    });
    match res {
        Ok((pushet, feilet)) => {
            println!("push-all ferdig: {pushet} pushet, {feilet} feilet");
        }
        Err(e) => {
            eprintln!("push-all feilet: {e}");
            std::process::exit(1);
        }
    }
    true
}

/// Live-status for serverens bakgrunnsjobber (GET /api/jobbko) —
/// samme data som web-UI-ens Innstillinger → Jobber.
#[tauri::command]
async fn hent_jobbko(inject_url: String) -> Result<serde_json::Value, String> {
    let url = format!("{}/api/jobbko", inject_url.trim_end_matches('/'));
    tauri::async_runtime::spawn_blocking(move || {
        let resp = ureq::get(&url)
            .timeout(std::time::Duration::from_secs(30))
            .call()
            .map_err(|e| format!("kunne ikke nå serveren: {e}"))?;
        if resp.status() != 200 {
            return Err(format!("serveren svarte {}", resp.status()));
        }
        resp.into_json::<serde_json::Value>()
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("trådfeil: {e}"))?
}

#[tauri::command]
fn sync_running() -> bool {
    RUNNING.load(Ordering::SeqCst) > 0
}

#[tauri::command]
fn cancel_sync() {
    fc::cancel_sync();
}

#[tauri::command]
fn default_dir() -> String {
    std::env::var("HOME")
        .map(|h| format!("{h}/Pictures/Fuji"))
        .unwrap_or_else(|_| "~/Pictures/Fuji".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Bakgrunnsjobben kjører samme binær headless: `fuji-transfer --push-all
    // <dir> <url>` pusher alle uopplastede filer og avslutter uten GUI.
    let args: Vec<String> = std::env::args().collect();
    if handter_agent_run(&args) || handter_push_all_args(&args) {
        return;
    }

    // Husk biblioteksroten ved oppstart — preview-protokollen (thumbnails)
    // og bibliotekskall trenger den frste gangen.
    {
        let i = les_innstillingsfil();
        if let Some(d) = i.get("dir").and_then(|v| v.as_str()) {
            if !d.is_empty() {
                husk_biblioteksrot(d);
            }
        }
    }

    // Agent-vedlikehold ved app-oppdatering: hvis LaunchAgenten finnes fra
    // fr (brukeren har den aktiv), skriv plist-en p nytt med aktuell
    // binrsti og last den p nytt — s peker den aldri p en utdatert app,
    // og det finnes aldri flere enn n (fast Label + fast sti).
    if agent_plist_sti().exists() {
        let i = les_innstillingsfil();
        let dir = i.get("dir").and_then(|v| v.as_str()).unwrap_or("");
        let url = i.get("injectUrl").and_then(|v| v.as_str()).unwrap_or("");
        if !dir.is_empty() && !url.is_empty() {
            if let Err(e) = sett_bakgrunnsjobb(&expand_dir(dir), url) {
                eprintln!("agent-refresh: {e}");
            }
        }
    }

    tauri::Builder::default()
        .on_page_load(|webview, payload| {
            // Splash-vakt: nr hovedvinduet har lastet ferdig, vis det og
            // lukk splash-en. Robustere enn frontend-invoke.
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Finished {
                if let Some(main) = webview.get_webview_window("main") {
                    let _ = main.show();
                    let _ = main.set_focus();
                }
                if let Some(splash) = webview.get_webview_window("splash") {
                    let _ = splash.close();
                }
            }
        })
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            start_sync,
            import_folder,
            import_files,
            assign_staging,
            push_all_pending,
            refresh_tree,
            list_projects,
            get_server_tree,
            list_mounts,
            oppdater_lokal_meta,
            list_local_bilder,
            generer_previews,
            hent_opplasting_status,
            push_fil,
            hent_server_bilder,
            hent_duplikater,
            server_meta,
            bilde_hash,
            vis_hovedvindu,
            katalog_status,
            slett_forbered,
            slett_fullfor,
            logg_linje,
            apne_i_finder,
            server_roter,
            cancel_sync,
            sync_running,
            sett_bakgrunnsjobb_cmd,
            bakgrunnsjobb_aktiv,
            hent_jobbko,
            default_dir,
            les_innstillinger,
            skriv_innstillinger
        ])
        .register_asynchronous_uri_scheme_protocol("preview", |_ctx, request, responder| {
            // Asynkron variant: server-henting (ureq) og RAF-lesing
            // skjer på egen tråd — synkron protokoll fryser main-tråden
            // mens previews lastes.
            std::thread::spawn(move || {
                responder.respond(preview_protocol(request));
            });
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // Dev-serveren fjerner bakgrunnsjobben ved stop — ellers hoper
            // det opp overlappende jobber mellom dev-runder. Release-builden
            // beholder jobben (den er jo meningen når appen er lukket).
            if let tauri::RunEvent::Exit = event {
                if cfg!(debug_assertions) {
                    fjern_bakgrunnsjobb();
                }
            }
        });
}

#[cfg(test)]
mod diag {
    /// Ekte nett-kall mot serveren — samme kode som hent_server_bilder.
    #[test]
    fn probe_server_bilder() {
        let start = std::time::Instant::now();
        let url = "http://10.30.0.4:4400/prosjekt/2026/testbilder/bilder";
        let resp = ureq::get(url)
            .timeout(std::time::Duration::from_secs(30))
            .call()
            .expect("ureq kall feilet");
        assert_eq!(resp.status(), 200, "status");
        let reader = resp.into_reader();
        let mut antall = 0usize;
        use std::io::BufRead as _;
        for linje in std::io::BufReader::new(reader).lines() {
            let linje = linje.expect("lesefeil");
            if !linje.trim().is_empty() {
                antall += 1;
            }
        }
        println!("{} bilder p {} ms", antall, start.elapsed().as_millis());
        assert!(antall > 30);
    }

    /// Samme katalog-kjede som list_projects (online-grenen).
    #[test]
    fn probe_list_projects_katalog() {
        let start = std::time::Instant::now();
        let dir = std::env::var("HOME").unwrap() + "/Pictures/Fuji";
        let library_root = std::path::PathBuf::from(&dir);
        let db = crate::fc::katalog::aapne(&crate::fc::katalog::katalog_sti()).expect("db");
        let _ = crate::fc::katalog::migrer_state_json(&db, &library_root);
        let _ = crate::fc::katalog::scan_bibliotek(&db, &library_root);
        let mut stmt = db
            .prepare("SELECT ar, navn, on_server, lokal_sti FROM prosjekt ORDER BY ar, navn")
            .expect("prepare");
        let rader: Vec<(i64, String, i64, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map(|r| r.filter_map(|x| x.ok()).collect())
            .expect("query");
        println!(
            "{} prosjekter p {} ms: {:?}",
            rader.len(),
            start.elapsed().as_millis(),
            rader
        );
    }
}
