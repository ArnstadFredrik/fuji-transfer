//! Synk-orkestrering: vent på kamera (PC AutoSave), list, last ned,
//! og push valgfritt videre til bilde-inject.
//!
//! Hele flyten ligger her (ikke i Tauri-laget) slik at den kan bygges
//! og testes uten GUI — CLI-en (`fujicli sync`) bruker samme kode som
//! appen.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::{Camera, Error};

#[derive(Debug, Clone)]
pub enum SyncEvent {
    /// Lytter etter kamera (PC AutoSave)
    Waiting,
    /// Parkobling fullført — brukeren må starte overføring på kameraet
    Registered,
    /// PTP-kobling pågår
    Connecting,
    /// Koblet til
    Connected {
        camera: String,
    },
    /// Listing av kortet
    Listing {
        count: usize,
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
    },
    Skipped {
        file: String,
    },
    /// Push til bilde-inject starter
    InjectStarted {
        url: String,
        project: String,
        files: usize,
    },
    InjectProgress {
        file: String,
    },
    InjectDone {
        project: String,
        pushed: usize,
    },
    InjectSkipped {
        reason: String,
    },
    Message(&'static str),
    Done {
        downloaded: usize,
        skipped: usize,
    },
}

pub struct SyncConfig {
    /// Destinasjonsrot — filene havner i `<dest_dir>/<prosjekt>/`
    pub dest_dir: PathBuf,
    /// Klientnavn — kameraet parkobles og søker senere etter dette navnet
    pub client_name: String,
    /// Prosjektnavn (kreves; filer i `<dest_dir>/<prosjekt>/`, pushes som dette)
    pub project: String,
    /// bilde-inject base-URL (f.eks. «http://10.0.0.5:3000»); None = ikke push
    pub inject_url: Option<String>,
}

pub struct SyncResult {
    pub downloaded: usize,
    pub skipped: usize,
    pub pushed_to_inject: Option<usize>,
}

/// Nullstill avbruddsflagget og kjør hele flyten. Blokkerer til
/// overføringen er ferdig eller [`crate::cancel_sync`] kalles.
pub fn run_autosave_sync(
    cfg: &SyncConfig,
    on_event: &dyn Fn(SyncEvent),
) -> Result<SyncResult, Error> {
    crate::reset_cancel();
    std::fs::create_dir_all(&cfg.dest_dir)?;

    on_event(SyncEvent::Message("Venter på kamera (PC AutoSave) …"));
    let mut cam = Camera::wait_autosave(&cfg.client_name, &on_event)?;

    let camera = cam.camera_name();
    on_event(SyncEvent::Connected { camera });

    // Prosjektmappe: <dest_dir>/<prosjekt>/ — aldri slettet automatisk
    let project_dir = cfg.dest_dir.join(sanitize_project(&cfg.project));
    std::fs::create_dir_all(&project_dir)?;

    let result = download_all(&mut cam, &project_dir, on_event)?;

    // Push prosjektet til bilde-inject hvis konfigurert
    let pushed = match &cfg.inject_url {
        Some(url) => {
            match push_to_inject(url, &project_dir, &Some(cfg.project.clone()), on_event) {
                Ok(n) => Some(n),
                Err(e) => {
                    on_event(SyncEvent::Message("bilde-inject-push feilet"));
                    let _ = e;
                    None
                }
            }
        }
        None => None,
    };

    on_event(SyncEvent::Done {
        downloaded: result.0,
        skipped: result.1,
    });
    Ok(SyncResult {
        downloaded: result.0,
        skipped: result.1,
        pushed_to_inject: pushed,
    })
}

/// Saniter prosjektnavn: kun trygge filnavntegn
fn sanitize_project(name: &str) -> String {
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

/// List prosjekter i destinasjonsroten: én mappe = ett prosjekt.
/// Returnerer (navn, antall filer, total størrelse i bytes).
pub fn list_projects(dest_dir: &Path) -> Vec<(String, usize, u64)> {
    let mut out = Vec::new();
    let rd = match std::fs::read_dir(dest_dir) {
        Ok(rd) => rd,
        Err(_) => return out,
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let name = match p.file_name().and_then(|n| n.to_str()) {
            Some(n) if !n.starts_with('.') => n.to_string(),
            _ => continue,
        };
        let mut files = 0usize;
        let mut bytes = 0u64;
        if let Ok(rd) = std::fs::read_dir(&p) {
            for f in rd.flatten() {
                if let Ok(md) = f.metadata() {
                    if md.is_file() && !f.file_name().to_string_lossy().starts_with('.') {
                        files += 1;
                        bytes += md.len();
                    }
                }
            }
        }
        out.push((name, files, bytes));
    }
    out.sort();
    out
}

/// List og last ned alle objekter (mapper filtrert, eksisterende hoppes over).
/// Returnerer (lastet ned, hoppet over).
fn download_all(
    cam: &mut Camera,
    dir: &Path,
    on_event: &dyn Fn(SyncEvent),
) -> Result<(usize, usize), Error> {
    on_event(SyncEvent::Message("Lister kortet …"));
    let files = cam.list_files()?;
    on_event(SyncEvent::Listing { count: files.len() });

    let mut ok = 0usize;
    let mut skip = 0usize;
    for f in &files {
        if f.is_directory() {
            continue;
        }
        let out = dir.join(&f.filename);
        if out.exists() && std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) == f.size {
            skip += 1;
            on_event(SyncEvent::Skipped {
                file: f.filename.clone(),
            });
            continue;
        }

        on_event(SyncEvent::DownloadStarted {
            file: f.filename.clone(),
            total: f.size,
        });
        let name = f.filename.clone();
        let res = cam.download(f.handle, &out, |done, total| {
            on_event(SyncEvent::DownloadProgress {
                file: name.clone(),
                done,
                total,
            });
        });
        match res {
            Ok(()) => {
                ok += 1;
                on_event(SyncEvent::DownloadDone {
                    file: f.filename.clone(),
                });
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                on_event(SyncEvent::Message("Nedlasting feilet"));
                let _ = e;
                return Err(Error::InvalidResponse("nedlasting feilet"));
            }
        }
    }
    Ok((ok, skip))
}

/// Push alle filer i mappen som nettopp er lastet ned, til bilde-inject.
/// Fil-utvalg: hele mappen (kallet skjer rett etter en sync; eksisterende
/// filer ble ikke rørt). Returnerer antall pushede filer.
/// Push filene i en prosjektmappe til bilde-inject (stage → fullfor).
/// Returnerer antall filer serveren godtok.
pub fn push_to_inject(
    base_url: &str,
    dir: &Path,
    project: &Option<String>,
    on_event: &dyn Fn(SyncEvent),
) -> Result<usize, Error> {
    let url = base_url.trim_end_matches('/');
    let job = format!(
        "fujitransfer-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );

    let project_name = project
        .as_deref()
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("X-T1 {}", today_date()));

    // Samle filene (ikke skjulte, ikke mapper)
    let mut files: Vec<PathBuf> = Vec::new();
    let rd = std::fs::read_dir(dir)?;
    for entry in rd {
        let e = entry?;
        let p = e.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if !name.starts_with('.') {
                    files.push(p.clone());
                }
            }
        }
    }
    files.sort();

    on_event(SyncEvent::InjectStarted {
        url: url.to_string(),
        project: project_name.clone(),
        files: files.len(),
    });
    if files.is_empty() {
        on_event(SyncEvent::InjectSkipped {
            reason: "ingen filer å pushe".into(),
        });
        return Ok(0);
    }

    // Fase 1: stage — én fil per request (håndrullet multipart)
    for path in &files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("fil")
            .to_string();
        on_event(SyncEvent::InjectProgress { file: name.clone() });

        let body = multipart_body(&job, &name, path)?;
        let resp = ureq::post(&format!("{url}/import/stage"))
            .timeout(std::time::Duration::from_secs(120))
            .set(
                "Content-Type",
                &format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .send_bytes(&body)
            .map_err(|e| Error::Http(e.to_string()))?;
        if resp.status() != 200 {
            return Err(Error::InvalidResponse("bilde-inject stage feilet"));
        }
    }

    // Fase 2: fullfør — NDJSON-strøm; tell faktisk lagrede filer
    let body = serde_json::json!({
        "jobb": job,
        "prosjektNavn": project_name,
        "modus": "exif"
    });
    let resp = ureq::post(&format!("{url}/import/fullfor"))
        .timeout(std::time::Duration::from_secs(600))
        .send_string(&body.to_string())
        .map_err(|e| Error::Http(e.to_string()))?;
    if resp.status() != 200 {
        return Err(Error::InvalidResponse("bilde-inject fullfor feilet"));
    }

    let reader = std::io::BufReader::new(resp.into_reader());
    use std::io::BufRead;
    let mut lagret = 0usize;
    let mut hoppet_over: Vec<String> = Vec::new();
    let mut feil: Vec<String> = Vec::new();
    for line in reader.lines() {
        let line = line.map_err(|e| Error::Http(e.to_string()))?;
        let v: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        match v["type"].as_str() {
            Some("lagret") => {
                lagret += 1;
                on_event(SyncEvent::InjectProgress {
                    file: v["fil"].as_str().unwrap_or("?").to_string(),
                });
            }
            Some("hoppet-over") => hoppet_over.push(format!(
                "{} ({})",
                v["fil"].as_str().unwrap_or("?"),
                v["aarsak"].as_str().unwrap_or("?")
            )),
            Some("feil") => feil.push(format!(
                "{}: {}",
                v["fil"].as_str().unwrap_or("?"),
                v["aarsak"].as_str().unwrap_or("?")
            )),
            Some("fullfort") => {
                if let Some(n) = v["lagretAntall"].as_u64() {
                    lagret = n as usize;
                }
            }
            _ => {}
        }
    }
    for h in &hoppet_over {
        on_event(SyncEvent::Message("bilde-inject hoppet over fil"));
        let _ = h;
    }
    for f in &feil {
        on_event(SyncEvent::Message("bilde-inject feil under import"));
        let _ = f;
    }

    on_event(SyncEvent::InjectDone {
        project: project_name,
        pushed: lagret,
    });
    Ok(lagret)
}

/// Bygger en multipart/form-data-body: tekstfelt «jobb», «navn» og filfelt «fil».
const BOUNDARY: &str = "----fujitransfer-7f3a9c2b1d";

fn multipart_body(job: &str, name: &str, file: &Path) -> Result<Vec<u8>, Error> {
    let data = std::fs::read(file)?;
    let mut b = Vec::with_capacity(data.len() + 512);
    let write_part = |b: &mut Vec<u8>, field: &str, value: &str| {
        b.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        b.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{field}\"\r\n\r\n").as_bytes(),
        );
        b.extend_from_slice(value.as_bytes());
        b.extend_from_slice(b"\r\n");
    };
    write_part(&mut b, "jobb", job);
    write_part(&mut b, "navn", name);
    b.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
    b.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"fil\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    b.extend_from_slice(&data);
    b.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    Ok(b)
}

/// Hverdato (UTC) «YYYY-MM-DD» uten chrono-avhengighet
pub fn today_date() -> String {
    // Hverdato uten chrono-avhengighet: UTC-dato via systemtid
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    // Sivile dato fra unix-dager (proleptisk gregoriansk, riktig for 1970–2100)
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

// Hold Write-importen i bruk (fjern hvis unødvendig)
#[allow(dead_code)]
fn _unused_write() {
    let _ = std::io::stdout().flush();
}
