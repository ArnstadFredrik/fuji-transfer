//! Årsbestemmelse for filer: EXIF (JPEG + RAF-innebygd JPEG), PTP-dato og
//! mtime-fallback.

use std::io::Read as _;
use std::path::Path;

/// År fra JPEG/EXIF-bytes via kamadak-exif
fn year_from_exif_bytes(bytes: &[u8]) -> Option<u32> {
    let mut cursor = std::io::Cursor::new(bytes);
    let reader = exif::Reader::new().read_from_container(&mut cursor).ok()?;
    let field = reader.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    // Format «YYYY:MM:DD HH:MM:SS»
    let s = field.display_value().to_string();
    s.get(0..4)?.parse::<u32>().ok()
}

/// År fra RAF: innbygd JPEG (offset/lengde i headeren, big-endian u32 på
/// 84/88) leses og EXIF-parses. Faller tilbake til None ved avvik.
fn year_from_raf_bytes(bytes: &[u8]) -> Option<u32> {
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
    // Enkel JPEG-sanity: SOI-marker
    let jpg = &bytes[jpg_offset..jpg_offset + jpg_len];
    if jpg.len() < 4 || jpg[0] != 0xff || jpg[1] != 0xd8 {
        return None;
    }
    year_from_exif_bytes(jpg)
}

/// År for en fil på disk:
/// 1. JPEG → EXIF direkte
/// 2. RAF → innbygd JPEG → EXIF
/// 3. mtime (fallback)
pub fn year_from_file(path: &Path) -> u32 {
    if let Ok(mut f) = std::fs::File::open(path) {
        // Les hele filen for RAF (inkludert innbygd JPEG); JPEG-EXIF ligger
        // tidlig, men RAF-offsets krever hele filen uansett.
        let mut bytes = Vec::new();
        if f.read_to_end(&mut bytes).is_ok() {
            if bytes.starts_with(b"FUJIFILMCCD-RAW ") {
                if let Some(y) = year_from_raf_bytes(&bytes) {
                    return y;
                }
            } else if let Some(y) = year_from_exif_bytes(&bytes) {
                return y;
            }
        }
    }
    year_from_mtime(path)
}

/// År fra mtime (fallback når EXIF ikke er tilgjengelig)
pub fn year_from_mtime(path: &Path) -> u32 {
    let secs = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    year_from_unix(secs)
}

/// År fra PTP-dato («YYYYMMDDTHHMMSS»-streng fra ObjectInfo). None ved
/// avvik — kalleren faller tilbake til mtime/now.
pub fn year_from_ptp_date(date: &str) -> Option<u32> {
    let digits: String = date.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 4 {
        return None;
    }
    let y: u32 = digits.get(0..4)?.parse().ok()?;
    if (1900..2100).contains(&y) {
        Some(y)
    } else {
        None
    }
}

pub fn year_from_unix(secs: u64) -> u32 {
    // Grov sivile-dato (1970–2100 nok her)
    let days = (secs / 86400) as i64;
    let mut y = 1970i64;
    let mut rem = days;
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let len = if leap { 366 } else { 365 };
        if rem < len {
            break;
        }
        rem -= len;
        y += 1;
    }
    y as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Syntetisk RAF med innbygd JPEG + EXIF DateTimeOriginal
    fn synthetic_raf(jpg: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"FUJIFILMCCD-RAW ");
        b.extend_from_slice(b"0202FF39");
        b.extend_from_slice(&[0u8; 60]); // fyll til offset 84
        assert_eq!(b.len(), 84);
        b.extend_from_slice(&[0, 0, 0, 0]); // plassholdere, fylles under
        b.extend_from_slice(&(jpg.len() as u32).to_be_bytes());
        assert_eq!(b.len(), 92);
        while b.len() < 120 {
            b.push(0);
        }
        let off = 120u32;
        b[84..88].copy_from_slice(&off.to_be_bytes());
        b[88..92].copy_from_slice(&(jpg.len() as u32).to_be_bytes());
        b.extend_from_slice(jpg);
        b
    }

    fn tiny_exif_jpeg(year: u16) -> Vec<u8> {
        // Bygg EXIF med kamadak sin egen writer — garantert gyldig blob
        let field = exif::Field {
            tag: exif::Tag::DateTimeOriginal,
            ifd_num: exif::In::PRIMARY,
            value: exif::Value::Ascii(vec![format!("{year}:01:02 03:04:05\0").into_bytes()]),
        };
        let mut writer = exif::experimental::Writer::new();
        writer.push_field(&field);
        let mut tiff = std::io::Cursor::new(Vec::new());
        writer.write(&mut tiff, false).expect("skriv exif");
        let tiff = tiff.into_inner();
        // minimal JPEG-ramme: SOI + APP1(Exif, med lengde) + tiff + EOI
        let mut jpg = vec![0xff, 0xd8];
        jpg.extend_from_slice(&[0xff, 0xe1]);
        jpg.extend_from_slice(&((tiff.len() as u16) + 8).to_be_bytes());
        jpg.extend_from_slice(b"Exif\x00\x00");
        jpg.extend_from_slice(&tiff);
        jpg.extend_from_slice(&[0xff, 0xd9]);
        jpg
    }

    #[test]
    fn raf_year_from_embedded_jpeg() {
        let jpg = tiny_exif_jpeg(2023);
        let raf = synthetic_raf(&jpg);
        let y = year_from_raf_bytes(&raf).expect("skal finne år");
        assert_eq!(y, 2023);
    }

    #[test]
    fn ptp_date_parsing() {
        assert_eq!(year_from_ptp_date("20261227T101112"), Some(2026));
        assert_eq!(year_from_ptp_date("2026:12:27 10:11:12"), Some(2026));
        assert_eq!(year_from_ptp_date("0000:00:00"), None);
        assert_eq!(year_from_ptp_date(""), None);
    }

    #[test]
    fn year_from_unix_sanity() {
        assert_eq!(year_from_unix(0), 1970);
        // 2026-12-27 ≈ 1798406400
        assert_eq!(year_from_unix(1_798_406_400), 2026);
    }
}
