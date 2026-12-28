//! Lokale previews og bildeoppsett: RAF-ens innbygde JPEG-viewport (samme
//! offset-utpakning som årsparseren), sidecar-lesing og bildeliste for
//! prosjektvisning av prosjekter som ikke er på serveren ennå.

use std::path::Path;

use serde::Serialize;

use crate::sync::{classify, load_state};
use crate::{BildeMeta, Error};

/// Finn den innebygde JPEG-en i en RAF: offset/lengde i headeren
/// (big-endian u32 på 84/88), med SOI-sanity.
pub fn raf_jpeg_slice(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 92 || !bytes.starts_with(b"FUJIFILMCCD-RAW ") {
        return None;
    }
    let be = |o: usize| -> u32 {
        u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
    };
    let jpg_offset = be(84) as usize;
    let jpg_len = be(88) as usize;
    if jpg_offset == 0 || jpg_len == 0 || jpg_offset + jpg_len > bytes.len() {
        return None;
    }
    let jpg = &bytes[jpg_offset..jpg_offset + jpg_len];
    if jpg.len() < 4 || jpg[0] != 0xff || jpg[1] != 0xd8 {
        return None;
    }
    Some(jpg)
}

/// Preview-bytes for en fil: RAF → innbygd JPEG; ellers filen selv
/// (JPEG/PNG vises direkte i webviewen).
pub fn preview_bytes(bilde: &Path) -> Result<(Vec<u8>, &'static str), Error> {
    let data = std::fs::read(bilde)?;
    let name = bilde
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.ends_with(".raf") {
        if let Some(jpg) = raf_jpeg_slice(&data) {
            return Ok((jpg.to_vec(), "image/jpeg"));
        }
        return Err(Error::InvalidResponse("fant ikke innbygd JPEG i RAF-en"));
    }
    let mime = if name.ends_with(".png") {
        "image/png"
    } else if name.ends_with(".webp") {
        "image/webp"
    } else if name.ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    };
    Ok((data, mime))
}

/// Les rating/flag/tags fra en XMP-sidecar (vårt format fra sidecar.rs /
/// bilde-inject). None hvis sidecaren mangler eller ikke lar seg lese.
pub fn les_sidecar_meta(bilde: &Path) -> Option<BildeMeta> {
    let sidecar = crate::sidecar::sidecar_path(bilde);
    let text = std::fs::read_to_string(sidecar).ok()?;

    let rating = attr_verdi(&text, "xmp:Rating")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let pick = attr_verdi(&text, "xmpDM:pick")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let flag = pick == 1 && rating != -1;
    let rating = if pick == -1 { -1 } else { rating };

    // Tags: <rdf:li>…</rdf:li> inne i <dc:subject>-blokken
    let mut tags = Vec::new();
    if let Some(start) = text.find("<dc:subject>") {
        if let Some(slutt) = text[start..].find("</dc:subject>") {
            let blokk = &text[start..start + slutt];
            let mut rest = blokk;
            while let Some(i) = rest.find("<rdf:li>") {
                let etter = &rest[i + "<rdf:li>".len()..];
                match etter.find("</rdf:li>") {
                    Some(j) => {
                        let tag = crate::unescape_xml(&etter[..j]);
                        if !tag.is_empty() {
                            tags.push(tag);
                        }
                        rest = &etter[j..];
                    }
                    None => break,
                }
            }
        }
    }

    Some(BildeMeta { rating, flag, tags })
}

fn attr_verdi(text: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let idx = text.find(&needle)?;
    let etter = &text[idx + needle.len()..];
    let slutt = etter.find('"')?;
    Some(etter[..slutt].to_string())
}

#[derive(Serialize, Clone)]
pub struct LokalBilde {
    pub file: String,
    pub subfolder: String,
    pub raw: bool,
    pub rating: i32,
    pub flag: bool,
    pub tags: Vec<String>,
    /// File størrelse i bytes
    pub size: u64,
    /// File er bekreftet lastet opp til bilde-inject
    pub uploaded: bool,
}

/// List prosjektets filer fra det lokale biblioteket, med meta fra
/// XMP-sidecarer og opplastingsstatus fra state.
pub fn list_prosjekt_bilder(
    library_root: &Path,
    year: u32,
    project: &str,
) -> Result<Vec<LokalBilde>, Error> {
    let project_dir = library_root
        .join(year.to_string())
        .join(crate::sync::sanitize_project(project));
    if !project_dir.is_dir() {
        return Ok(Vec::new());
    }
    let state = load_state(library_root);
    let uploaded_map = state
        .projects
        .get(&crate::sync::sanitize_project(project))
        .map(|ps| ps.uploaded.clone());

    let mut out = Vec::new();
    for sub in ["raw", "bilde"] {
        let rd = match std::fs::read_dir(project_dir.join(sub)) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if classify(&name) == "other" {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let meta = les_sidecar_meta(&path).unwrap_or(BildeMeta {
                rating: 0,
                flag: false,
                tags: Vec::new(),
            });
            let uploaded = uploaded_map
                .as_ref()
                .and_then(|m| m.get(&name))
                .map(|u| u.size == size)
                .unwrap_or(false);
            out.push(LokalBilde {
                file: name,
                subfolder: sub.to_string(),
                raw: sub == "raw",
                rating: meta.rating,
                flag: meta.flag,
                tags: meta.tags,
                size,
                uploaded,
            });
        }
    }
    out.sort_by(|a, b| b.file.cmp(&a.file));
    Ok(out)
}

/// Marker én fil som lastet opp i state (etter push_single_file).
pub fn mark_uploaded_file(
    library_root: &Path,
    year: u32,
    project: &str,
    file: &str,
    size: u64,
) -> Result<(), Error> {
    let mut state = load_state(library_root);
    let ps = state
        .projects
        .entry(crate::sync::sanitize_project(project))
        .or_default();
    ps.year = Some(year);
    ps.uploaded.insert(
        file.to_string(),
        crate::sync::UploadedFile {
            size,
            uploaded_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        },
    );
    crate::sync::save_state(library_root, &state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidecar::oppdater_sidecar;

    /// Minimal syntetisk RAF med innbygd JPEG (samme layout som i ar.rs).
    fn syntetisk_raf(jpg: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"FUJIFILMCCD-RAW ");
        b.extend_from_slice(b"0202FF39");
        b.extend_from_slice(&[0u8; 60]);
        assert_eq!(b.len(), 84);
        b.extend_from_slice(&120u32.to_be_bytes());
        b.extend_from_slice(&(jpg.len() as u32).to_be_bytes());
        assert_eq!(b.len(), 92);
        b.extend_from_slice(&[0u8; 28]);
        b.extend_from_slice(jpg);
        b
    }

    #[test]
    fn raf_slice_gir_innebygd_jpeg() {
        let jpg = vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];
        let raf = syntetisk_raf(&jpg);
        let slice = raf_jpeg_slice(&raf).expect("skal finne JPEG");
        assert_eq!(slice, &jpg[..]);
    }

    #[test]
    fn sidecar_meta_rundtur() {
        let dir = std::env::temp_dir().join(format!("ft-preview-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bilde = dir.join("DSCF0001.JPG");
        std::fs::write(&bilde, b"\xff\xd8\xff\xd9").unwrap();

        // Først ingen sidecar
        assert!(les_sidecar_meta(&bilde).is_none());

        oppdater_sidecar(
            &bilde,
            &BildeMeta {
                rating: 4,
                flag: true,
                tags: vec!["ferie & sol".into()],
            },
        )
        .unwrap();
        let meta = les_sidecar_meta(&bilde).expect("sidecar skal leses");
        assert_eq!(meta.rating, 4);
        assert!(meta.flag);
        assert_eq!(meta.tags, vec!["ferie & sol".to_string()]);

        // Avvis vinner over flagget
        oppdater_sidecar(
            &bilde,
            &BildeMeta {
                rating: -1,
                flag: true,
                tags: vec![],
            },
        )
        .unwrap();
        let meta = les_sidecar_meta(&bilde).unwrap();
        assert_eq!(meta.rating, -1);
        assert!(!meta.flag);

        std::fs::remove_dir_all(&dir).ok();
    }
}
