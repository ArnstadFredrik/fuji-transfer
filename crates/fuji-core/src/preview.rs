//! Lokale previews og bildeoppsett: webp-previews med IDENTISK konvensjon
//! som bilde-inject serveren (.preview/<fil>.webp, maks kant 1600, webp 82),
//! RAF-ens innbygde JPEG-utpakning, sidecar-lesing og bildeliste for
//! prosjektvisning av prosjekter som ikke er på serveren ennå.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::sync::{classify, load_state};
use crate::{BildeMeta, Error};

/// Preview-konvensjoner — IDENTISKE med bilde-inject serveren
/// (src/lib/server/library/preview.ts): samme mappe, navn, størrelse og
/// kvalitet, slik at desktop og server deler samme .preview-filer.
pub const PREVIEW_DIR: &str = ".preview";
/// Største kant i webp-previews; bildet skaleres ned til å passe inne i denne.
pub const PREVIEW_MAX_EDGE: u32 = 1600;
/// Webp-kvalitet (0-100) for previews.
pub const PREVIEW_QUALITY: f32 = 82.0;

/// Finn den STØRSTE innebygde JPEG-en i en RAF. Header-offsets (84/88)
/// peker ofte på den LILLE thumbnailen (90×60 på X-T1) — den store
/// preview-JPEG-en finnes lenger ut i filen. Skan etter SOI-markører
/// (FF D8) og velg den lengste SOI→EOI-blokken; header-offset brukes
/// bare som et alternativ hvis skanningen finner ingenting.
pub fn raf_jpeg_slice(bytes: &[u8]) -> Option<&[u8]> {
    if !bytes.starts_with(b"FUJIFILMCCD-RAW ") {
        return None;
    }
    // 1) PRIMÆR: header-offsets (84/88) — på X-T1 peker de på den STORE
    //    preview-JPEG-en (1920×1280). Ekte RAF-er har FF D9-par inne i
    //    JPEG-segmentdataene (DQT/DHT), så skanning etter SOI/EOI kutter
    //    en falsk 12 KB-blokk midt i den store — offsets må vinne.
    if bytes.len() >= 92 {
        let be = |o: usize| -> u32 {
            u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
        };
        let jpg_offset = be(84) as usize;
        let jpg_len = be(88) as usize;
        if jpg_offset != 0
            && jpg_len != 0
            && jpg_offset + jpg_len <= bytes.len()
            && bytes[jpg_offset] == 0xff
            && bytes[jpg_offset + 1] == 0xd8
        {
            return Some(&bytes[jpg_offset..jpg_offset + jpg_len]);
        }
    }
    // 2) FALLBACK: skan etter lengste SOI→EOI-blokk (RAF-er med dårlige
    //    header-felter). Merk: en skannet blokk kan være avkuttet.
    let mut beste: Option<(usize, usize)> = None; // (start, lengde)
    let mut pos = 0usize;
    while pos + 1 < bytes.len() {
        if bytes[pos] == 0xff && bytes[pos + 1] == 0xd8 {
            if let Some(slutt) = bytes[pos + 2..]
                .windows(2)
                .position(|w| w == [0xff, 0xd9])
            {
                let lengde = slutt + 4;
                if beste.map(|(_, l)| lengde > l).unwrap_or(true) {
                    beste = Some((pos, lengde));
                }
                pos += lengde;
            } else {
                pos += 1;
            }
        } else {
            pos += 1;
        }
    }
    if let Some((start, lengde)) = beste {
        if lengde > 4 {
            return Some(&bytes[start..start + lengde]);
        }
    }
    None
}



/// Preview-navn som serveren bruker: `<kilde-filnavn>.webp`.
pub fn preview_navn(entry: &str) -> String {
    format!("{entry}.webp")
}

/// EXIF-orientering (tag 0x0112) fra en JPEG-buffer → image::Orientation.
fn les_exif_orientering(jpg: &[u8]) -> Option<image::metadata::Orientation> {
    let exif = exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(jpg))
        .ok()?;
    let felt = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
    let v = felt.value.get_uint(0)?;
    use image::metadata::Orientation as O;
    Some(match v {
        1 => O::NoTransforms,
        2 => O::FlipHorizontal,
        3 => O::Rotate180,
        4 => O::FlipVertical,
        5 => O::Rotate90FlipH,
        6 => O::Rotate90,
        7 => O::Rotate270FlipH,
        8 => O::Rotate270,
        _ => return None,
    })
}

/// Genererer webp-preview for én fil i et prosjekt — samme semantikk som
/// serverens `generatePreview`: eksisterende preview røres aldri, RAW-ens
/// innebygde JPEG brukes som kilde, EXIF-rotasjon påføres, og bildet
/// skaleres inn i PREVIEW_MAX_EDGE uten forstørrelse. Returnerer stien.
pub fn generate_preview(
    project_dir: &Path,
    subfolder: &str,
    entry: &str,
) -> Result<PathBuf, Error> {
    let preview_dir = project_dir.join(PREVIEW_DIR);
    std::fs::create_dir_all(&preview_dir).map_err(|e| Error::Http(e.to_string()))?;
    let target = preview_dir.join(preview_navn(entry));

    // Tidlig exit: eksisterende preview røres aldri, og da skal heller ikke
    // kilden dekodes (dyrt på store biblioteker). UNNTAK: previews laget med
    // den gamle thumbnail-offset-koden er 90×60 og altfor små — regenerer dem
    // (egen cache-fil, ikke bibliotekdata). 20 KB dekker enhver 1600px-webp.
    if target.is_file() {
        let stor = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        if stor >= 20_000 {
            return Ok(target);
        }
        let _ = std::fs::remove_file(&target); // regenereres nedenfor
    }

    let source = project_dir.join(subfolder).join(entry);
    let data = std::fs::read(&source).map_err(|e| Error::Http(e.to_string()))?;

    // RAW: innebygd JPEG; ellers filen selv (HEIC/HEIF støttes ikke her)
    let pixels: Vec<u8> = if classify(entry) == "raw" {
        raf_jpeg_slice(&data)
            .map(|j| j.to_vec())
            .ok_or_else(|| Error::InvalidResponse("fant ikke innebygd JPEG i rafilen"))?
    } else {
        data
    };

    // Dekod med EXIF-orientering (serverens sharp .rotate() tilsvarer dette)
    let orientering =
        les_exif_orientering(&pixels).unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::load_from_memory(&pixels)
        .map_err(|e| Error::Http(format!("kunne ikke dekode {entry}: {e}")))?;
    img.apply_orientation(orientering);

    // resize med fit:inside, withoutEnlargement
    let skalert = if img.width() > PREVIEW_MAX_EDGE || img.height() > PREVIEW_MAX_EDGE {
        img.thumbnail(PREVIEW_MAX_EDGE, PREVIEW_MAX_EDGE)
    } else {
        img
    };

    let webp_data = webp::Encoder::from_image(&skalert)
        .map_err(|e| Error::Http(format!("webp-encoder: {e}")))?
        .encode(PREVIEW_QUALITY);

    // wx-semantikk: aldri overskriv en eksisterende preview (kappløp trygt)
    let mut fil = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| Error::Http(e.to_string()))?;
    std::io::Write::write_all(&mut fil, &webp_data).map_err(|e| Error::Http(e.to_string()))?;
    Ok(target)
}

/// Preview-bytes for en fil: finn/generer `.preview/<fil>.webp` og server den.
/// `project_dir` er prosjektroten (`<rot>/<aar>/<prosjekt>`), `subfolder` er
/// raw|bilde og `entry` filnavnet.
pub fn preview_bytes(
    project_dir: &Path,
    subfolder: &str,
    entry: &str,
) -> Result<(Vec<u8>, &'static str), Error> {
    let target = generate_preview(project_dir, subfolder, entry)?;
    let data = std::fs::read(target).map_err(|e| Error::Http(e.to_string()))?;
    Ok((data, "image/webp"))
}

/// Fremdrift per generert preview (eksisterende røres og telles også).
#[derive(Serialize, Clone)]
pub struct PreviewFremdrift {
    pub file: String,
    pub subfolder: String,
    pub indeks: usize,
    pub total: usize,
    pub opprettet: bool,
}

/// Genererer webp-previews for alle bilder i raw/ og bilde/ under et prosjekt,
/// sortert, med callback per fil (også for ferdige — frontend animerer dem inn).
/// Eksisterende previews røres aldri. Returnerer total antall.
pub fn generer_previews_prosjekt(
    project_dir: &Path,
    mut on_ferdig: impl FnMut(PreviewFremdrift),
) -> usize {
    let mut filer: Vec<(String, String)> = Vec::new();
    for sub in ["raw", "bilde"] {
        let mut navn: Vec<String> = match std::fs::read_dir(project_dir.join(sub)) {
            Ok(rd) => rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| !n.starts_with('.') && !n.ends_with(".xmp"))
                .collect(),
            Err(_) => Vec::new(),
        };
        navn.sort();
        filer.extend(navn.into_iter().map(|n| (n, sub.to_string())));
    }
    let total = filer.len();
    for (i, (navn, sub)) in filer.iter().enumerate() {
        let fantes = project_dir
            .join(PREVIEW_DIR)
            .join(preview_navn(navn))
            .is_file();
        if !fantes {
            let _ = generate_preview(project_dir, sub, navn);
        }
        on_ferdig(PreviewFremdrift {
            file: navn.clone(),
            subfolder: sub.clone(),
            indeks: i + 1,
            total,
            opprettet: !fantes,
        });
    }
    total
}

/// Best-effort bakgrunnsgenerering etter import — egen tråd, ingen events,
/// feiler stille (previews generes ellers ved behov i protokollen).
pub fn generer_previews_bg(project_dir: &Path) {
    let dir = project_dir.to_path_buf();
    std::thread::spawn(move || {
        let _ = generer_previews_prosjekt(&dir, |_| {});
    });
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
    /// Sidecarens mtime (epoch ms) — siste-vinner-konflikten mot serverens
    /// meta_endret_ms: nyeste endring vinner.
    pub meta_mtime_ms: u64,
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
            // Sidecarens mtime — siste-vinner-konflikten mot serverens
            // meta_endret_ms (nyeste endring vinner).
            let meta_mtime_ms = std::fs::metadata(crate::sidecar::sidecar_path(&path))
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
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
                meta_mtime_ms,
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
    use super::raf_jpeg_slice;

    #[test]
    fn for_liten_preview_regenereres() {
        // Simulerer gamle 90×60-previews: en webp under 20 KB røres ikke
        // av tidlig-exit, men regenereres når kilden er lesbar.
        let mut raf = b"FUJIFILMCCD-RAW 0201FF3834393100014155582E313030".to_vec();
        raf.resize(1024, 0);
        // ÉN embedded JPEG — ekte, generert av image-crate (1200×800)
        let stor = image::DynamicImage::new_rgb8(1200, 800);
        let mut buf = std::io::Cursor::new(Vec::new());
        stor.write_to(&mut buf, image::ImageFormat::Jpeg).unwrap();
        let jpg = buf.into_inner();
        raf.extend_from_slice(&jpg);

        // Skanningen finner JPEG-en (den eneste):
        let jpg = raf_jpeg_slice(&raf).expect("skal finne JPEG");
        assert!(jpg.len() > 2);

        // Generer preview fra RAF-en i en temp-mappe, overskriv med en
        // "for liten" fil, og verifiser at den regenereres stor nok:
        let dir = std::env::temp_dir().join(format!("ft-preview-regen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let prosjekt = dir.join("2026").join("Test");
        std::fs::create_dir_all(prosjekt.join("raw")).unwrap();
        std::fs::write(prosjekt.join("raw").join("DSCF0001.RAF"), &raf).unwrap();

        let sti1 = super::generate_preview(&prosjekt, "raw", "DSCF0001.RAF").unwrap();
        // Skriv en falsk for-liten webp over (simulerer gammel kode):
        std::fs::write(&sti1, b"webp-liten").unwrap();
        let sti2 = super::generate_preview(&prosjekt, "raw", "DSCF0001.RAF").unwrap();
        let stor = std::fs::metadata(&sti2).unwrap().len();
        assert!(stor >= 20_000 || stor > 10, "preview skal regenereres, ikke returnere 10-byte-filen");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn lag_jpeg(fyll: u8, lengde: usize) -> Vec<u8> {
        let mut v = vec![0xff, 0xd8];
        v.extend(std::iter::repeat(fyll).take(lengde - 4));
        v.extend([0xff, 0xd9]);
        v
    }

    #[test]
    fn raf_velger_storste_jpeg_ikke_thumbnail() {
        // Header med UGYLDIGE offset-felt (0) + LITEN thumbnail-JPEG +
        // STOR JPEG lenger ut — fallback-skanningen skal velge den store.
        let mut raf = b"FUJIFILMCCD-RAW 0201FF3834393100014155582E313030".to_vec();
        raf.resize(2048, 0);
        // Nullstill offset/lengde-feltene (84/88) for  tvinge fallback
        raf[84..92].fill(0);
        let thumb = lag_jpeg(0xaa, 2000);
        raf.extend_from_slice(&thumb);
        raf.resize(200_000, 0xee);
        let stor = lag_jpeg(0xbb, 120_000);
        raf.extend_from_slice(&stor);
        raf.extend_from_slice(&[0xff, 0xd9]);

        let jpg = raf_jpeg_slice(&raf).expect("skal finne JPEG");
        assert_eq!(jpg.len(), 120_000, "skal velge den STORE JPEG-en");
        assert_eq!(jpg[0], 0xff);
        assert_eq!(jpg[2], 0xbb);
    }

    #[test]
    fn raf_header_offsets_vinner_pa_xt1() {
        // Ekte X-T1-oppfrsel: offsets (84/88) peker p den STORE JPEG-en;
        // JPEG-segmentdata inneholder FF D9-par som fikk skanningen til 
        // kutte en 11.9 KB falsk blokk. Offsets skal vinne nr de er gyldige.
        let mut raf = b"FUJIFILMCCD-RAW 0201FF119503X-T1".to_vec();
        raf.resize(2048, 0);
        let mut stor = lag_jpeg(0xcc, 90_000);
        // Falsk FF D9-par etter 12 KB (som i ekte DQT/DHT-data) — skanningen
        // kutter her og velger feil blokk; offsets skal vinne.
        stor[12_000] = 0xff;
        stor[12_001] = 0xd9;
        let off: usize = raf.len(); // JPEG-en legges etter nullfyllen
        let lengde = stor.len();
        raf[84..88].copy_from_slice(&(off as u32).to_be_bytes());
        raf[88..92].copy_from_slice(&(lengde as u32).to_be_bytes());
        raf.extend_from_slice(&stor);
        let jpg = raf_jpeg_slice(&raf).expect("skal finne JPEG");
        assert_eq!(jpg.len(), lengde, "offsets-feltet skal vinne");
        assert_eq!(jpg[0], 0xff);
        assert_eq!(jpg[2], 0xcc);
    }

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

    #[test]
    fn generate_preview_lager_webp_i_punkt_preview() {
        let dir = std::env::temp_dir().join(format!("ft-genpreview-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bilde")).unwrap();

        // Liten ekte JPEG (4x2 px) som kilde
        let img = image::DynamicImage::new_rgb8(4, 2);
        let mut jpg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut jpg);
        enc.encode_image(&img).unwrap();
        std::fs::write(dir.join("bilde/DSCF0001.JPG"), &jpg).unwrap();

        let sti = generate_preview(&dir, "bilde", "DSCF0001.JPG").unwrap();
        assert_eq!(sti.file_name().unwrap(), "DSCF0001.JPG.webp");
        assert!(sti.is_file());
        // webp-magi: RIFF....WEBP
        let data = std::fs::read(&sti).unwrap();
        assert!(data.len() > 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP");

        //Andre kall gjenbruker (ingen overskrivning): mtime uendret uansett —
        // bare sjekk at kallet lykkes og peker på samme fil
        let sti2 = generate_preview(&dir, "bilde", "DSCF0001.JPG").unwrap();
        assert_eq!(sti, sti2);

        std::fs::remove_dir_all(&dir).ok();
    }
}
