use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use fuji_core::{self as fc, SyncConfig, SyncEvent};

/// Én synk om gangen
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
        project: None,
        reason: None,
        text: None,
    }
}

fn map_event(ev: SyncEvent, app: &AppHandle) {
    let p = match ev {
        SyncEvent::Waiting => payload("waiting"),
        SyncEvent::Registered => payload("registered"),
        SyncEvent::Connecting => payload("connecting"),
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
        SyncEvent::InjectStarted {
            url: _,
            project,
            files,
        } => {
            let mut p = payload("inject-started");
            p.project = Some(project);
            p.count = Some(files);
            p
        }
        SyncEvent::InjectProgress { file } => {
            let mut p = payload("inject-progress");
            p.file = Some(file);
            p
        }
        SyncEvent::InjectDone { project, pushed } => {
            let mut p = payload("inject-done");
            p.project = Some(project);
            p.count = Some(pushed);
            p
        }
        SyncEvent::InjectSkipped { reason } => {
            let mut p = payload("inject-skipped");
            p.reason = Some(reason);
            p
        }
        SyncEvent::Message(text) => {
            let mut p = payload("message");
            p.text = Some(text.to_string());
            p
        }
        SyncEvent::Done {
            downloaded,
            skipped,
        } => {
            let mut p = payload("done");
            p.count = Some(downloaded);
            p.text = Some(format!("{skipped}"));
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

fn state_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("fant ikke app-datamappe: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("kunne ikke opprette datamappe: {e}"))?;
    Ok(dir.join("state.json"))
}

fn read_state(app: &AppHandle) -> serde_json::Value {
    let path = match state_path(app) {
        Ok(p) => p,
        Err(_) => return serde_json::json!({}),
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn write_state(app: &AppHandle, state: &serde_json::Value) -> Result<(), String> {
    let path = state_path(app)?;
    std::fs::write(
        &path,
        serde_json::to_string_pretty(state).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("kunne ikke lagre state: {e}"))
}

/// Marker et prosjekt som pushet til bilde-inject
fn mark_pushed(app: &AppHandle, project: &str, pushed: usize) -> Result<(), String> {
    let mut state = read_state(app);
    let projects = state
        .as_object_mut()
        .ok_or_else(|| "ugyldig state".to_string())?;
    let entry = projects
        .entry("projects".to_string())
        .or_insert_with(|| serde_json::json!({}));
    if let Some(map) = entry.as_object_mut() {
        map.insert(
            project.to_string(),
            serde_json::json!({
                "pushed": pushed,
                "at": std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            }),
        );
    }
    write_state(app, &state)
}

#[derive(Serialize)]
struct ProjectInfo {
    name: String,
    files: usize,
    bytes: u64,
    /// Unix-tid for siste push til bilde-inject, hvis kjent
    pushed_at: Option<u64>,
    pushed_count: Option<usize>,
}

#[tauri::command]
fn list_projects(app: AppHandle, dir: String) -> Result<Vec<ProjectInfo>, String> {
    let dest = expand_dir(&dir);
    let state = read_state(&app);
    let projects_state = state.get("projects").cloned().unwrap_or_default();

    let mut out = Vec::new();
    for (name, files, bytes) in fc::list_projects(&dest) {
        let entry = projects_state.get(&name);
        out.push(ProjectInfo {
            name,
            files,
            bytes,
            pushed_at: entry.and_then(|e| e["at"].as_u64()),
            pushed_count: entry
                .and_then(|e| e["pushed"].as_u64())
                .map(|n| n as usize),
        });
    }
    Ok(out)
}

#[tauri::command]
fn start_sync(
    app: AppHandle,
    dir: String,
    project: String,
    client_name: Option<String>,
    inject_url: Option<String>,
) -> Result<(), String> {
    let project = project.trim().to_string();
    if project.is_empty() {
        return Err("Prosjektnavn mangler".into());
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("En synkronisering kjører allerede".into());
    }

    let cfg = SyncConfig {
        dest_dir: expand_dir(&dir),
        client_name: client_name.unwrap_or_else(|| "Fredriks Mac".into()),
        project: project.clone(),
        inject_url: inject_url.filter(|u| !u.trim().is_empty()),
    };

    let handle = app.clone();
    std::thread::spawn(move || {
        fc::reset_cancel();
        let res = fc::run_autosave_sync(&cfg, &|ev| map_event(ev, &handle));
        RUNNING.store(false, Ordering::SeqCst);
        match res {
            Ok(r) => {
                if let Some(n) = r.pushed_to_inject {
                    if let Err(e) = mark_pushed(&handle, &cfg.project, n) {
                        log::warn!("kunne ikke lagre push-status: {e}");
                    }
                }
                let _ = handle.emit(
                    "sync-finished",
                    serde_json::json!({
                        "project": cfg.project,
                        "downloaded": r.downloaded,
                        "skipped": r.skipped,
                        "pushedToInject": r.pushed_to_inject,
                    }),
                );
            }
            Err(e) => {
                let cancelled = matches!(e, fc::Error::Cancelled);
                let _ = handle.emit(
                    "sync-failed",
                    serde_json::json!({ "cancelled": cancelled, "error": e.to_string() }),
                );
            }
        }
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
            cancel_sync,
            sync_running,
            default_dir,
            list_projects
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
