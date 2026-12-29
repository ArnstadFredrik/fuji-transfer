//! RapidRAW .rrdata-sidecar (JSON ved siden av bildet,
//! f.eks. `DSCF0001.RAF.rrdata`) — samme format som bilde-injects
//! `rrdata.ts`. Inneholder rating, flag (`pick`/`reject`), tags og
//! RapidRAWs egne data (`adjustments`/`exif`). Skrives ved siden av
//! XMP-sidecaren slik at rating/flagg registreres i redigeringsverktøyet;
//! leses som reservemeta når XMP-sidecaren mangler.
//!
//! Regler (jf. skillen `references/sidecar-formater.md`):
//! - Ny fil skrives med fail-if-exists (`create_new`); finnes den fra
//!   før OPPDATERES den — aldri overskriv blindt.
//! - App-stemplett fil (`kilde == STEMPEL`): rating/flag/tags/keywords
//!   oppdateres, RapidRAWs adjustments/exif bevares ordrett.
//! - RapidRAWs egen fil (uten stempel): KUN rating og flagg røres —
//!   tags/keywords/adjustments/exif står urørt.
//! - Ugyldig JSON → filen røres ikke i det hele tatt.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::sidecar::BildeMeta;
use crate::Error;

/// RapidRAW ignorerer ukjente felt; stempelverdi delt med bilde-inject
/// fordi begge appene eier samme bibliotek.
const STEMPEL: &str = "bilde-inject";

pub fn rrdata_path(bilde: &Path) -> PathBuf {
    let mut s = bilde.as_os_str().to_os_string();
    s.push(".rrdata");
    PathBuf::from(s)
}

/// RapidRAWs tag-konvensjon: flate strenger med «user:»-prefiks.
fn rrdata_tags(tags: &[String]) -> Vec<String> {
    tags.iter().map(|t| format!("user:{t}")).collect()
}

/// RapidRAWs keywords-konvensjon: hierarkipaths som array — ett nivå
/// per element, «|» i taggen deler nivåene («sommer|ferie» →
/// ["sommer", "ferie"]).
fn rrdata_keywords(tags: &[String]) -> Vec<Vec<String>> {
    tags.iter()
        .map(|t| t.split('|').map(|n| n.to_string()).collect())
        .collect()
}

/// flag-feltet: appens avvis (rating −1) = RapidRAWs `reject`
/// (rating-feltet er alltid 0–5 der — ingen negativ rating).
fn rrdata_flag(rating: i32, flag: bool) -> Value {
    if rating == -1 {
        json!("reject")
    } else if flag {
        json!("pick")
    } else {
        Value::Null
    }
}

fn har_info(data: &Value) -> bool {
    let rating = data.get("rating").map(|v| v.is_number()).unwrap_or(false);
    let flag = data.get("flag").map(|v| v.is_string()).unwrap_or(false);
    let tags = data.get("tags").map(|v| v.is_array()).unwrap_or(false);
    let keywords = data.get("keywords").map(|v| v.is_array()).unwrap_or(false);
    rating || flag || tags || keywords
}

/// Skriv (eller oppdater) .rrdata-sidecaren. Returnerer `Ok(true)` når
/// noe ble skrevet, `Ok(false)` når det bevisst ikke røres (app-stempledt
/// fil med uendret innhold, eller RapidRAW-fil med uendret rating/flagg).
pub fn skriv_rrdata(bilde: &Path, meta: &BildeMeta) -> Result<bool, Error> {
    let rating = crate::sidecar::clamp_rating(meta.rating)?;
    // Appens rating −1 (avvis) lagres som flag "reject" + rating 0.
    let lagret_rating = if rating == -1 { 0 } else { rating };
    let flag = rrdata_flag(rating, meta.flag);
    let tags = rrdata_tags(&meta.tags);
    let keywords = rrdata_keywords(&meta.tags);

    let target = rrdata_path(bilde);
    let eksisterende = std::fs::read_to_string(&target).ok();

    match eksisterende {
        Some(raw) => {
            let mut gammel: Value = match serde_json::from_str(&raw) {
                Ok(v) => v,
                // Ugyldig JSON — ikke rør en fremmed fil.
                Err(_) => return Ok(false),
            };
            let stemplet = gammel.get("kilde").and_then(|k| k.as_str()) == Some(STEMPEL);
            if stemplet {
                let obj = gammel.as_object_mut().ok_or(Error::InvalidResponse(
                    "rrdata er ikke et JSON-objekt",
                ))?;
                obj.insert("rating".into(), json!(lagret_rating));
                obj.insert("flag".into(), flag);
                obj.insert("tags".into(), json!(tags));
                obj.insert("keywords".into(), json!(keywords));
                obj.insert("kilde".into(), json!(STEMPEL));
            } else {
                // RapidRAWs egen fil: kirurgisk rating/flagg, ingenting annet.
                let obj = gammel.as_object_mut().ok_or(Error::InvalidResponse(
                    "rrdata er ikke et JSON-objekt",
                ))?;
                obj.insert("rating".into(), json!(lagret_rating));
                obj.insert("flag".into(), flag);
            }
            let nytt = serde_json::to_string_pretty(&gammel)
                .map_err(|e| Error::Json(format!("rrdata-serdering feilet: {e}")))?;
            if nytt == raw {
                return Ok(false); // ingen endring — unngå unødvendig mtime-bump
            }
            std::fs::write(&target, nytt)?;
            Ok(true)
        }
        None => {
            let nytt = json!({
                "version": 1,
                "rating": lagret_rating,
                "flag": flag,
                "tags": tags,
                "keywords": keywords,
                "adjustments": {},
                "exif": {},
                "kilde": STEMPEL
            });
            let tekst = serde_json::to_string_pretty(&nytt)
                .map_err(|e| Error::Json(format!("rrdata-serdering feilet: {e}")))?;
            // Fail-if-exists: sidecar rives aldri, aldri overskrev blindt.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
            {
                Ok(mut fh) => {
                    use std::io::Write;
                    fh.write_all(tekst.as_bytes())?;
                    Ok(true)
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Raset mellom les og skriv — prøv én gang til som oppdatering.
                    skriv_rrdata(bilde, meta)
                }
                Err(e) => Err(e.into()),
            }
        }
    }
}

/// Les .rrdata som reservemeta (XMP har alltid forrang hos kalleren).
/// Returnerer (meta, stemplet) — meta None når filen mangler eller ikke
/// har noen lesbar informasjon.
pub fn les_rrdata(bilde: &Path) -> Option<(Option<BildeMeta>, bool)> {
    let raw = std::fs::read_to_string(rrdata_path(bilde)).ok()?;
    let data: Value = serde_json::from_str(&raw).ok()?;
    if !har_info(&data) {
        return Some((None, false));
    }
    let stemplet = data.get("kilde").and_then(|k| k.as_str()) == Some(STEMPEL);

    // RapidRAWs «reject» tilsvarer appens avvis-flagg (rating −1 + pick −1).
    let avvis = data.get("flag").and_then(|f| f.as_str()) == Some("reject");
    let rating = data.get("rating").and_then(|r| r.as_i64()).unwrap_or(0) as i32;

    // tags-feltet (flat, med prefikser) har forrang; keywords er fallback.
    let tags = normaliser_tags(data.get("tags"));
    let keywords = normaliser_tags(data.get("keywords"));
    let valgte = if tags.is_empty() { keywords } else { tags };

    let meta = BildeMeta {
        rating: if avvis {
            -1
        } else {
            rating.clamp(0, 5)
        },
        flag: data.get("flag").and_then(|f| f.as_str()) == Some("pick"),
        tags: valgte,
    };
    Some((Some(meta), stemplet))
}

/// Normaliser RapidRAWs tag-formater til appens flate tags:
/// - `tags`: flate strenger, «user:»-prefiks strippes, «color:»-fargemerker
///   hoppes over.
/// - `keywords`: hierarkipaths (array av nivåer) joines med «|».
/// Case-insensitiv deduplsering, første skrivemåte beholdes.
fn normaliser_tags(raw: Option<&Value>) -> Vec<String> {
    let mut ut: Vec<String> = Vec::new();
    let mut sett = std::collections::HashSet::new();
    let Some(Value::Array(elementer)) = raw else {
        return ut;
    };
    for element in elementer {
        let sti: Option<String> = match element {
            Value::String(s) => Some(s.clone()),
            Value::Array(nivaer) => Some(
                nivaer
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
                    .join("|"),
            ),
            _ => None,
        };
        let Some(sti) = sti else { continue };
        let ren = sti.trim().to_string();
        if ren.is_empty() || ren.starts_with("color:") {
            continue;
        }
        let uten = ren
            .strip_prefix("user:")
            .map(|s| s.to_string())
            .unwrap_or(ren);
        if uten.is_empty() {
            continue;
        }
        let nokkel = uten.to_lowercase();
        if sett.insert(nokkel) {
            ut.push(uten);
        }
    }
    ut
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Testmappe etter repo-konvensjonen: temp_dir + prosess-id (ingen
    /// tempfile-avhengighet).
    fn testdir(navn: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ft-rrdata-{navn}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn meta(rating: i32, flag: bool, tags: &[&str]) -> BildeMeta {
        BildeMeta {
            rating,
            flag,
            tags: tags.iter().map(|t| t.to_string()).collect(),
        }
    }

    fn les_fil(sti: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(sti).unwrap()).unwrap()
    }

    #[test]
    fn ny_fil_fullstendig_med_stempel() {
        let dir = testdir("ny");
        let bilde = dir.join("DSCF0001.RAF");
        std::fs::write(&bilde, b"innhold").unwrap();
        assert!(skriv_rrdata(&bilde, &meta(3, true, &["sommer|ferie"])).unwrap());
        let data = les_fil(&rrdata_path(&bilde));
        assert_eq!(data["rating"], 3);
        assert_eq!(data["flag"], "pick");
        assert_eq!(data["tags"][0], "user:sommer|ferie");
        assert_eq!(data["keywords"][0], json!(["sommer", "ferie"]));
        assert_eq!(data["kilde"], "bilde-inject");
        assert_eq!(data["adjustments"], json!({}));
        // Fail-if-exists: second write via create_new faller ikke gjennom som ny
        assert!(skriv_rrdata(&bilde, &meta(4, false, &[])).unwrap());
    }

    #[test]
    fn avvis_blir_reject_med_rating_0() {
        let dir = testdir("avvis_blir_reject_med_rating_0");
        let bilde = dir.join("DSCF0002.RAF");
        std::fs::write(&bilde, b"innhold").unwrap();
        skriv_rrdata(&bilde, &meta(-1, true, &[])).unwrap();
        let data = les_fil(&rrdata_path(&bilde));
        assert_eq!(data["rating"], 0);
        assert_eq!(data["flag"], "reject");
        // Les tilbake: avvis → app-rating −1
        let (m, stemplet) = les_rrdata(&bilde).unwrap();
        assert!(stemplet);
        assert_eq!(m.unwrap().rating, -1);
    }

    #[test]
    fn rapidraw_fil_kirurgisk_rating_flagg() {
        let dir = testdir("rapidraw_fil_kirurgisk_rating_flagg");
        let bilde = dir.join("DSCF0003.RAF");
        std::fs::write(&bilde, b"innhold").unwrap();
        let original = json!({
            "version": 1,
            "rating": 5,
            "flag": null,
            "tags": ["user:rapidraw-tag"],
            "keywords": [["rapidraw"]],
            "adjustments": {"toneCurve": {"x": 1}},
            "exif": {"lens": "XF35"}
        });
        std::fs::write(
            rrdata_path(&bilde),
            serde_json::to_string_pretty(&original).unwrap(),
        )
        .unwrap();

        skriv_rrdata(&bilde, &meta(2, true, &["min-tag"])).unwrap();
        let data = les_fil(&rrdata_path(&bilde));
        // Kun rating/flagg endret:
        assert_eq!(data["rating"], 2);
        assert_eq!(data["flag"], "pick");
        // Alt annet bevart ordrett:
        assert_eq!(data["tags"], json!(["user:rapidraw-tag"]));
        assert_eq!(data["keywords"], json!([["rapidraw"]]));
        assert_eq!(data["adjustments"], json!({"toneCurve": {"x": 1}}));
        assert_eq!(data["exif"], json!({"lens": "XF35"}));
        assert!(data.get("kilde").is_none());
    }

    #[test]
    fn ugyldig_json_roeres_ikke() {
        let dir = testdir("ugyldig_json_roeres_ikke");
        let bilde = dir.join("DSCF0004.RAF");
        std::fs::write(&bilde, b"innhold").unwrap();
        std::fs::write(rrdata_path(&bilde), "{ikke json").unwrap();
        assert!(!skriv_rrdata(&bilde, &meta(3, false, &[])).unwrap());
        assert_eq!(
            std::fs::read_to_string(rrdata_path(&bilde)).unwrap(),
            "{ikke json"
        );
    }

    #[test]
    fn lesing_tags_forrang_og_normalisering() {
        let dir = testdir("lesing_tags_forrang_og_normalisering");
        let bilde = dir.join("DSCF0005.RAF");
        std::fs::write(&bilde, b"innhold").unwrap();
        std::fs::write(
            rrdata_path(&bilde),
            json!({
                "rating": 2,
                "flag": "pick",
                "tags": ["user:A Tag", "user:a tag", "color:Green"],
                "keywords": [["fallback"]],
                "kilde": "bilde-inject"
            })
            .to_string(),
        )
        .unwrap();
        let (m, stemplet) = les_rrdata(&bilde).unwrap();
        assert!(stemplet);
        let m = m.unwrap();
        assert_eq!(m.rating, 2);
        assert!(m.flag);
        // Case-insensitiv deduplsering, color: hoppes over, user: strippes
        assert_eq!(m.tags, vec!["A Tag".to_string()]);
    }
}
