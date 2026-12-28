//! XMP-sidecar-håndtering i lokalt bibliotek — samme format som
//! bilde-inject sin sidecarTemplate (xmp.ts), slik at sidecarer er
//! utskiftbare mellom lokal kopi og server.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Error;

const BOM: &str = "\u{feff}";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BildeMeta {
    /// −1 (avvis) eller 0–5
    pub rating: i32,
    #[serde(default)]
    pub flag: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

pub fn clamp_rating(rating: i32) -> Result<i32, Error> {
    if !(-1..=5).contains(&rating) {
        return Err(Error::InvalidResponse("rating må være −1 eller 0–5"));
    }
    Ok(rating)
}

/// xmpDM:pick: −1 = avvist, 1 = plukket (flag), 0 = ellers. Rating −1 vinner.
fn pick_for(rating: i32, flag: bool) -> i32 {
    if rating == -1 {
        return -1;
    }
    if flag {
        1
    } else {
        0
    }
}

pub fn sidecar_path(bilde: &Path) -> PathBuf {
    let mut s = bilde.as_os_str().to_os_string();
    s.push(".xmp");
    PathBuf::from(s)
}

fn escape_xml(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Snudd av escape_xml — for lesing av sidecarer.
pub fn unescape_xml(v: &str) -> String {
    v.replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn bag_xml(tags: &[String]) -> String {
    if tags.is_empty() {
        return "<rdf:Bag/>".to_string();
    }
    let items: String = tags
        .iter()
        .map(|t| format!("  <rdf:li>{}</rdf:li>", escape_xml(t)))
        .collect();
    format!("<rdf:Bag>{items}</rdf:Bag>")
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // ISO-8601 UTC uten chrono
    let days = secs / 86400;
    let rem = secs % 86400;
    let mut y = 1970i64;
    let mut d = days as i64;
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let len = if leap { 366 } else { 365 };
        if d < len {
            break;
        }
        d -= len;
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
    while d >= month_lengths[m] {
        d -= month_lengths[m];
        m += 1;
    }
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    format!(
        "{y:04}-{:02}-{:02}T{hh:02}:{mm:02}:{ss:02}.000Z",
        m + 1,
        d + 1
    )
}

fn full_template(meta: &BildeMeta, date: &str) -> String {
    let pick = pick_for(meta.rating, meta.flag);
    format!(
        "{BOM}<?xpacket begin=\"{BOM}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Bilde Inject\">\n\
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
  <rdf:Description rdf:about=\"\"\n\
    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n\
    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
    xmlns:xmpDM=\"http://ns.adobe.com/xmp/1.0/DynamicMedia/\"\n\
    xmlns:lr=\"http://ns.adobe.com/lightroom/1.0/\"\n\
   xmp:Rating=\"{}\"\n\
   xmp:MetadataDate=\"{date}\"\n\
   xmpDM:pick=\"{pick}\">\n\
   <dc:subject>\n    {}\n   </dc:subject>\n\
   <lr:hierarchicalSubject>\n    {}\n   </lr:hierarchicalSubject>\n\
  </rdf:Description>\n\
 </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>\n",
        meta.rating,
        bag_xml(&meta.tags),
        bag_xml(&meta.tags),
    )
}

/// Kirurgisk oppdatering av eksisterende sidecar: bytt rating, pick og
/// tag-baggene, la resten (redigeringsdata osv.) stå urørt. Returnerer
/// false hvis mønstrene ikke lot seg finne (kalleren skriver da mal).
fn surgical_update(text: &str, meta: &BildeMeta, date: &str) -> Option<String> {
    let pick = pick_for(meta.rating, meta.flag);
    let mut s = String::from(text);

    let repl = |s: &mut String, from: String, to: String| -> Option<()> {
        let idx = s.find(&from)?;
        s.replace_range(idx..idx + from.len(), &to);
        Some(())
    };

    // xmp:Rating="N"
    let (from, to) = rating_pattern(&s, "xmp:Rating", meta.rating);
    repl(&mut s, from, to)?;
    // xmpDM:pick="N"
    let (from, to) = rating_pattern(&s, "xmpDM:pick", pick);
    repl(&mut s, from, to)?;
    // MetadataDate
    if let Some(idx) = s.find("xmp:MetadataDate=\"") {
        let start = idx + "xmp:MetadataDate=\"".len();
        if let Some(end) = s[start..].find('"') {
            s.replace_range(start..start + end, date);
        }
    }
    // dc:subject og lr:hierarchicalSubject-baggene
    let bag = bag_xml(&meta.tags);
    for tag in ["dc:subject", "lr:hierarchicalSubject"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let o = s.find(&open)?;
        let c = s[o..].find(&close)? + o;
        // Bytt hele det indre blokkinnholdet (råt tekst mellom taggene)
        let inner_start = o + open.len();
        s.replace_range(inner_start..c, &format!("\n    {bag}\n   "));
    }
    Some(s)
}

fn rating_pattern(s: &str, attr: &str, value: i32) -> (String, String) {
    // Finn eksisterende verdi for å bygge presist from→to
    let needle = format!("{attr}=\"");
    let from = match s.find(&needle) {
        Some(idx) => {
            let start = idx + needle.len();
            match s[start..].find('"') {
                Some(end) => s[idx..start + end + 1].to_string(),
                None => return (format!("{attr}=\"\""), format!("{attr}=\"{value}\"")),
            }
        }
        None => return (format!("{attr}=\"\""), format!("{attr}=\"{value}\"")),
    };
    (from, format!("{attr}=\"{value}\""))
}

/// Oppdater (eller opprett) sidecaren til et bilde i lokalt bibliotek.
pub fn oppdater_sidecar(bilde: &Path, meta: &BildeMeta) -> Result<(), Error> {
    let rating = clamp_rating(meta.rating)?;
    let meta = BildeMeta {
        rating,
        flag: meta.flag,
        tags: meta
            .tags
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
    };
    if !bilde.is_file() {
        return Err(Error::InvalidResponse("bildet finnes ikke lokalt"));
    }
    let sidecar = sidecar_path(bilde);
    let date = now_iso();
    let new_text = match std::fs::read_to_string(&sidecar) {
        Ok(existing) => {
            surgical_update(&existing, &meta, &date).unwrap_or_else(|| full_template(&meta, &date))
        }
        Err(_) => full_template(&meta, &date),
    };
    std::fs::write(&sidecar, new_text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_template_shape() {
        let m = BildeMeta {
            rating: 3,
            flag: false,
            tags: vec!["ferie".into(), "2026".into()],
        };
        let t = full_template(&m, "2026-12-28T01:02:03.000Z");
        assert!(t.contains("xmp:Rating=\"3\""));
        assert!(t.contains("xmpDM:pick=\"0\""));
        assert!(t.contains("<rdf:li>ferie</rdf:li>"));
        assert!(t.contains("hierarchicalSubject"));
    }

    #[test]
    fn surgical_roundtrip() {
        let m = BildeMeta {
            rating: 0,
            flag: false,
            tags: vec![],
        };
        let t = full_template(&m, "2026-01-01T00:00:00.000Z");
        // Tom bag i malen: <dc:subject>\n    <rdf:Bag/>\n   </dc:subject>
        assert!(t.contains("<rdf:Bag/>"));
        let m2 = BildeMeta {
            rating: 5,
            flag: true,
            tags: vec!["valgt".into()],
        };
        let t2 = surgical_update(&t, &m2, "2026-12-28T01:02:03.000Z")
            .expect("kirurgisk oppdatering skal lykkes");
        assert!(t2.contains("xmp:Rating=\"5\""));
        assert!(t2.contains("xmpDM:pick=\"1\""));
        assert!(t2.contains("<rdf:li>valgt</rdf:li>"));
        assert!(t2.contains("2026-12-28T01:02:03.000Z"));
        // Tilbake igjen til tom bag
        let t3 = surgical_update(&t2, &m, "2026-12-28T02:00:00.000Z").expect("tilbake skal lykkes");
        assert!(t3.contains("<rdf:Bag/>"));
        assert!(!t3.contains("<rdf:li>valgt</rdf:li>"));
    }

    #[test]
    fn pick_semantics() {
        assert_eq!(pick_for(-1, true), -1);
        assert_eq!(pick_for(3, true), 1);
        assert_eq!(pick_for(3, false), 0);
        assert_eq!(pick_for(0, false), 0);
    }
}
