//! fujicli — protokolltest-klient (M1: vcam, M2: ekte X-T1).
//!
//! Bruk:
//!   fujicli connect <ip>            — koble til, skriv kamera-identitet
//!   fujicli list <ip>               — list alle filer (handle, navn, størrelse)
//!   fujicli thumb <ip> <handle> <ut>— lagre en thumbnail
//!   fujicli download <ip> <handle> <ut> — last ned én fil med progress
//!   fujicli fetch-all <ip> <mappe>  — last ned alle filer (JPEG + RAF)
//!
//! Sett FUJI_DEBUG=1 for libfuji sitt verbose-loggingsspor.

use std::path::PathBuf;
use std::process::exit;

use fuji_core::{Camera, CameraState};

const DEFAULT_IP: &str = "192.168.0.1";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    let cmd = args[1].as_str();
    let rest = &args[2..];

    let result = match cmd {
        "connect" => connect(arg_or_default(rest, 0, DEFAULT_IP)),
        "list" => list(arg_or_default(rest, 0, DEFAULT_IP)),
        "probe" => probe(arg_or_default(rest, 0, DEFAULT_IP)),
        "autosave" => match rest.get(0) {
            Some(dir) => autosave(dir),
            _ => usage(),
        },
        "push-test" => match (rest.get(0), rest.get(1), rest.get(2)) {
            (Some(dir), Some(url), Some(project)) => push_test(dir, url, project),
            _ => usage(),
        },
        "thumb" => match (rest.get(0), rest.get(1), rest.get(2)) {
            (Some(ip), Some(h), Some(out)) => thumb(ip, h, out),
            _ => usage(),
        },
        "download" => match (rest.get(0), rest.get(1), rest.get(2)) {
            (Some(ip), Some(h), Some(out)) => download(ip, h, out),
            _ => usage(),
        },
        "fetch-all" => match (rest.get(0), rest.get(1)) {
            (Some(ip), Some(dir)) => fetch_all(ip, dir),
            _ => usage(),
        },
        "--help" | "-h" | "help" => usage(),
        _ => usage(),
    };

    if let Err(e) = result {
        eprintln!("FEIL: {e}");
        exit(1);
    }
}

fn usage() -> ! {
    eprintln!(
        "bruk: fujicli <connect|list|probe|thumb|download|fetch-all|autosave> [ip] [...]\n\
         \x20 connect <ip>              koble til og skriv kamera-identitet\n\
         \x20 list <ip>                 list alle filer\n\
         \x20 probe <ip>                diagnostikk for listing (storage/handles/events)\n\
         \x20 thumb <ip> <handle> <ut>  lagre thumbnail\n\
         \x20 download <ip> <handle> <ut>  last ned én fil\n\
         \x20 fetch-all <ip> <mappe>    last ned alle filer (JPEG + RAF) via kamera-AP\n\
         \x20 autosave <mappe>         vent på kameraet via PC AutoSave (hjemmenett)\n\
         FUJI_DEBUG=1 gir verbose libfuji-spor. Standard-ip: {DEFAULT_IP}"
    );
    exit(2);
}

fn arg_or_default<'a>(args: &'a [String], i: usize, default: &'a str) -> &'a str {
    args.get(i).map(|s| s.as_str()).unwrap_or(default)
}

fn connect(ip: &str) -> Result<(), fuji_core::Error> {
    let cam = Camera::connect(ip, "fujicli")?;
    println!("Koblet til: {}", cam.camera_name());
    println!("Kamera-tilstand: {:?}", cam.camera_state());
    println!("Antall objekter: {}", cam.num_objects());
    println!("DeviceInfo: {}", cam.device_info_json());
    Ok(())
}

fn list(ip: &str) -> Result<(), fuji_core::Error> {
    let cam = Camera::connect(ip, "fujicli")?;
    println!(
        "Koblet til: {} ({:?})",
        cam.camera_name(),
        cam.camera_state()
    );
    let files = cam.list_files()?;
    println!("{} filer:", files.len());
    for f in &files {
        println!(
            "  {:>8}  {:28} {:>10} B  {}",
            f.handle,
            f.filename,
            f.size,
            if f.is_raw() {
                "RAW"
            } else if f.is_jpeg() {
                "JPEG"
            } else {
                ""
            }
        );
    }
    Ok(())
}

fn probe(ip: &str) -> Result<(), fuji_core::Error> {
    let cam = Camera::connect(ip, "fujicli")?;
    println!("Koblet til: {} — probe:", cam.camera_name());
    for line in cam.probe() {
        println!("{line}");
    }
    Ok(())
}

fn push_test(dir: &str, url: &str, _project: &str) -> Result<(), fuji_core::Error> {
    // Testkommando: push alle uopplastede filer i biblioteksroten
    let (pushed, failed) =
        fuji_core::push_all_pending(std::path::Path::new(dir), url, &|ev| match ev {
            fuji_core::SyncEvent::Uploaded { file, .. } => println!("  pushet {file}"),
            fuji_core::SyncEvent::UploadFailed { file, error } => {
                println!("  FEIL {file}: {error}")
            }
            _ => {}
        })?;
    println!("pushet {pushed} filer, {failed} feilet");
    Ok(())
}

fn thumb(ip: &str, handle: &str, out: &str) -> Result<(), fuji_core::Error> {
    let cam = Camera::connect(ip, "fujicli")?;
    let data = cam.thumbnail(parse_handle(handle)?)?;
    std::fs::write(out, &data)?;
    println!("Thumbnail lagret: {out} ({} B)", data.len());
    Ok(())
}

fn download(ip: &str, handle: &str, out: &str) -> Result<(), fuji_core::Error> {
    let mut cam = Camera::connect(ip, "fujicli")?;
    let h = parse_handle(handle)?;
    let mut last_pct = 100u64;
    cam.download(h, PathBuf::from(out).as_path(), |done, total| {
        let pct = if total > 0 { done * 100 / total } else { 100 };
        if pct != last_pct {
            last_pct = pct;
            print!("\r{pct}%");
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
    })?;
    println!("\rLastet ned: {out}");
    Ok(())
}

fn fetch_all(ip: &str, dir: &str) -> Result<(), fuji_core::Error> {
    std::fs::create_dir_all(dir)?;
    let mut cam = Camera::connect(ip, "fujicli")?;
    download_all(&mut cam, dir)
}

fn autosave(dir: &str) -> Result<(), fuji_core::Error> {
    let project = format!("X-T1 {}", fuji_core::today_date());
    let cfg = fuji_core::SyncConfig {
        samtidighet: 3,
        library_root: dir.into(),
        client_name: "fujicli".into(),
        project: Some(project.clone()),
        year: None,
        inject_url: None,
    };
    let events = |ev: fuji_core::SyncEvent| match ev {
        fuji_core::SyncEvent::Registered => {
            println!("Kameraet er registrert — velg overføring på kameraet …")
        }
        fuji_core::SyncEvent::Connected { camera } => {
            println!("Koblet til: {camera}")
        }
        fuji_core::SyncEvent::LocalFilePlaced {
            file, year, mappe, ..
        } => {
            println!("{file} → {year}/{project}/{mappe}/")
        }
        fuji_core::SyncEvent::DownloadProgress { file, done, total } => {
            if total > 0 {
                print!("\r{file} … {}%", done * 100 / total);
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
        }
        fuji_core::SyncEvent::DownloadDone { file, .. } => println!("\r{file} … ferdig"),
        fuji_core::SyncEvent::Skipped { file } => println!("{file} — finnes fra før, hoppet over"),
        fuji_core::SyncEvent::Uploaded { file, .. } => println!("  pushet {file}"),
        fuji_core::SyncEvent::UploadFailed { file, error } => {
            println!("  push feilet for {file}: {error}")
        }
        fuji_core::SyncEvent::Done {
            placed,
            skipped,
            uploaded,
            failed,
        } => println!(
            "Ferdig: {placed} plassert, {skipped} hoppet over, {uploaded} pushet, {failed} feilet."
        ),
        _ => {}
    };
    fuji_core::run_camera_sync(&cfg, &events)?;
    Ok(())
}

fn download_all(cam: &mut Camera, dir: &str) -> Result<(), fuji_core::Error> {
    let state = cam.camera_state();
    println!("Koblet til: {} ({:?})", cam.camera_name(), state);

    if state == CameraState::MultipleTransfer {
        // Kameraet holder en kø: objekt-handle 1 byttes ut etter hver
        // nedlasting, til kameraet avslutter forbindelsen.
        let mut n = 0u32;
        loop {
            let files = match cam.list_files() {
                Ok(f) if !f.is_empty() => f,
                Ok(_) => break,
                Err(e) => {
                    eprintln!("Køen er tom eller tilkoblingen lukket: {e}");
                    break;
                }
            };
            let f = &files[0];
            let out = PathBuf::from(dir).join(&f.filename);
            println!("[{}] {} ({} B)…", n + 1, f.filename, f.size);
            let res = cam.download(f.handle, &out, |_, _| {});
            match res {
                Ok(()) => n += 1,
                Err(e) => {
                    eprintln!("Slutt på køen: {e}");
                    break;
                }
            }
        }
        println!("Lastet ned {n} filer fra køen.");
        return Ok(());
    }

    let files = cam.list_files()?;
    println!("{} filer på kortet.", files.len());
    let mut ok = 0u32;
    let mut skip = 0u32;
    for f in &files {
        if f.is_directory() {
            continue;
        }
        let out = PathBuf::from(dir).join(&f.filename);
        if out.exists() && std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) == f.size {
            skip += 1;
            continue;
        }
        print!("{} ({} B)… ", f.filename, f.size);
        match cam.download(f.handle, &out, |done, total| {
            if total > 0 {
                print!("\r{} ({} B)… {}%", f.filename, f.size, done * 100 / total);
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
        }) {
            Ok(()) => {
                println!("\r{} ({} B)… ferdig", f.filename, f.size);
                ok += 1;
            }
            Err(e) => {
                println!("\r{} … FEIL: {e}", f.filename);
                let _ = std::fs::remove_file(&out);
            }
        }
    }
    println!("Ferdig: {ok} lastet ned, {skip} hoppet over (finnes fra før).");
    Ok(())
}

fn parse_handle(s: &str) -> Result<u32, fuji_core::Error> {
    s.trim_start_matches("0x")
        .parse::<u32>()
        .map_err(|_| fuji_core::Error::InvalidResponse("ugyldig handle"))
}
