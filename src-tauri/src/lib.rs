use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use fuji_core::{self as fc, SyncConfig, SyncEvent};

/// Én jobb om gangen (kamera-synk eller mappe-import)
static RUNNING: AtomicBool = AtomicBool::new(false);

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
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

fn payload(kind: &str) -> SyncEventPayload {
    SyncEventPayload {
        kind: kind.into(),
        camera: None,
        file: None,
        done: None,
        total: None,
        count: None,
        year: None,
        mappe: None,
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
        SyncEvent::LocalFilePlaced { file, year, mappe } => {
            let mut p = payload("local-file-placed");
            p.file = Some(file);
            p.year = Some(year);
            p.mappe = Some(mappe.to_string());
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
        SyncEvent::DownloadDone { file } => {
            let mut p = payload("download-done");
            p.file = Some(file);
            p
        }
        SyncEvent::Skipped { file } => {
            let mut p = payload("skipped");
            p.file = Some(file);
            p
        }
        SyncEvent::Uploaded { file, project } => {
            let mut p = payload("uploaded");
            p.file = Some(file);
            p.project = Some(project);
            p
        }
        SyncEvent::UploadFailed { file, error } => {
            let mut p = payload("upload-failed");
            p.file = Some(file);
            p.reason = Some(error);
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
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("En jobb kjører allerede".into());
    }
    Ok(())
}

fn finish_job(
    app: &AppHandle,
    project: &str,
    res: Result<(usize, usize, usize, usize), fc::Error>,
) {
    RUNNING.store(false, Ordering::SeqCst);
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
) -> Result<(), String> {
    begin_job()?;

    let cfg = SyncConfig {
        library_root: expand_dir(&dir),
        client_name: client_name.unwrap_or_else(|| "Fredriks Mac".into()),
        project: project
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty()),
        year,
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
    };

    let handle = app.clone();
    std::thread::spawn(move || {
        let res = fc::run_camera_sync(&cfg, &|ev| map_event(ev, &handle));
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
) -> Result<(), String> {
    let project = project.trim().to_string();
    if project.is_empty() {
        return Err("Prosjektnavn mangler".into());
    }
    begin_job()?;

    let cfg = SyncConfig {
        library_root: expand_dir(&dir),
        client_name: client_name.unwrap_or_else(|| "Fredriks Mac".into()),
        project: Some(project),
        year,
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
    };

    let handle = app.clone();
    let navn = cfg.project.clone().unwrap_or_default();
    std::thread::spawn(move || {
        let res =
            fc::run_folder_import(&cfg, &expand_dir(&source_dir), &|ev| map_event(ev, &handle));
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
        client_name: client_name.unwrap_or_else(|| "Fredriks Mac".into()),
        project: Some(project),
        year,
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
    };
    let paths: Vec<PathBuf> = files.iter().map(|f| expand_dir(f)).collect();

    let handle = app.clone();
    let navn = cfg.project.clone().unwrap_or_default();
    std::thread::spawn(move || {
        let res = fc::run_files_import(&cfg, &paths, &|ev| map_event(ev, &handle));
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
        RUNNING.store(false, Ordering::SeqCst);
        match res {
            Ok((pushed, failed)) => {
                let _ = handle.emit(
                    "sync-finished",
                    serde_json::json!({ "placed": 0, "skipped": 0, "uploaded": pushed, "failed": failed }),
                );
            }
            Err(e) => {
                let _ = handle.emit(
                    "sync-failed",
                    serde_json::json!({ "cancelled": false, "error": e.to_string() }),
                );
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn refresh_tree(app: AppHandle, dir: String, inject_url: String) -> Result<usize, String> {
    let _ = app;
    let library_root = expand_dir(&dir);
    fc::refresh_server_tree(&library_root, &inject_url, &|_| {}).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_projects(_app: AppHandle, dir: String) -> Result<Vec<fc::ProjectInfo>, String> {
    Ok(fc::list_local_projects(&expand_dir(&dir)))
}

#[tauri::command]
fn get_server_tree(dir: String) -> Result<Option<fc::ServerTree>, String> {
    let state = fc::load_state(&expand_dir(&dir));
    Ok(state.server_tree)
}

/// Monterte volumer som kan være minnekort / kamera (/Volumes på macOS,
/// /media og /mnt som fallback). Kandidater til import-forslag.
#[tauri::command]
fn list_mounts() -> Result<Vec<String>, String> {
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
            out.push(path.to_string_lossy().to_string());
        }
    }
    Ok(out)
}

/// Skriv vurdering/tagg til sidecaren i det lokale prosjektet
/// (samme XMP-format som bilde-inject).
#[tauri::command]
fn oppdater_lokal_meta(
    dir: String,
    year: u32,
    project: String,
    subfolder: String,
    file: String,
    rating: i32,
    tags: Vec<String>,
    flag: bool,
) -> Result<(), String> {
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
    fc::oppdater_sidecar(&canonical, &fc::BildeMeta { rating, flag, tags })
        .map_err(|e| e.to_string())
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

#[tauri::command]
fn sync_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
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
    tauri::Builder::default()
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
            cancel_sync,
            sync_running,
            default_dir
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
