//! «Slett lokal kopi»-kjernen: sammenligning av lokale fil-hasher mot
//! serverens hashes. Ren logikk — ingen fs/nettverk — slik at alle
//! match/mismatch-reglene er enhetstestbare (lib.rs orkestrerer fs/nett).

/// Én lokal bildefil med beregnet innholds-hash.
#[derive(Debug, Clone, PartialEq)]
pub struct LokalFil {
    pub subfolder: String,
    pub fil: String,
    /// SHA-256 av filen; None = filen kunne ikke leses
    pub hash: Option<String>,
}

/// Én server-rade fra /bilder-strmmen: (subfolder, file, hash).
pub type ServerFil = (String, String, Option<String>);

#[derive(Debug, PartialEq)]
pub enum SlettKonklusjon {
    /// Alle lokale filer er verifisert mot identiske server-hasher.
    FullMatch,
    /// Sletting avbrutt — rapportlinjer + antall avvik.
    Avbrutt(Vec<String>, usize),
}

/// Vurder om lokal kopi kan slettes trygt.
///
/// Regler (fase 3 i db-modus-planen):
/// - hver lokal fil M ha en server-rade med IDENTISK hash
/// - lokal fil som ikke kan leses (hash None) er et avvik
/// - server-filer som ikke finnes lokalt er IKKE et avvik (ikke-relevant
///   for lokal sletting, men noteres i rapporten)
/// - ingen lokale filer = avbrutt (ingenting  slette)
pub fn vurder_sletting(lokale: &[LokalFil], server: &[ServerFil]) -> SlettKonklusjon {
    if lokale.is_empty() {
        return SlettKonklusjon::Avbrutt(
            vec!["Ingen lokale filer  slette.".into()],
            1,
        );
    }
    let mut server_kart = std::collections::HashMap::new();
    for (sub, file, hash) in server {
        server_kart.insert((sub.clone(), file.clone()), hash.clone());
    }

    let mut rapport = Vec::new();
    let mut mismatch = 0usize;
    for f in lokale {
        let nokkel = (f.subfolder.clone(), f.fil.clone());
        match server_kart.get(&nokkel) {
            None => {
                rapport.push(format!(
                    "MISMATCH {}/{}: finnes ikke p serveren",
                    f.subfolder, f.fil
                ));
                mismatch += 1;
            }
            Some(None) => {
                rapport.push(format!(
                    "MISMATCH {}/{}: serveren har ingen hash for filen (uopplastet?)",
                    f.subfolder, f.fil
                ));
                mismatch += 1;
            }
            Some(Some(server_hash)) => match &f.hash {
                Some(l) if *l == *server_hash => {}
                Some(l) => {
                    rapport.push(format!(
                        "MISMATCH {}/{}: lokal og server-hash er ulike ({} vs {})",
                        f.subfolder,
                        f.fil,
                        &l[..12.min(l.len())],
                        &server_hash[..12.min(server_hash.len())]
                    ));
                    mismatch += 1;
                }
                None => {
                    rapport.push(format!(
                        "FEIL {}/{}: kunne ikke lese filen",
                        f.subfolder, f.fil
                    ));
                    mismatch += 1;
                }
            },
        }
    }

    // Server-filer uten lokal motpart noteres (uavhengig av konklusjon)
    for (sub, file, _) in server {
        if !lokale
            .iter()
            .any(|f| f.subfolder == *sub && f.fil == *file)
        {
            rapport.push(format!("NOTE {}/{}: bare p serveren", sub, file));
        }
    }

    if mismatch > 0 {
        SlettKonklusjon::Avbrutt(rapport, mismatch)
    } else {
        SlettKonklusjon::FullMatch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lf(sub: &str, fil: &str, hash: &str) -> LokalFil {
        LokalFil {
            subfolder: sub.into(),
            fil: fil.into(),
            hash: Some(hash.into()),
        }
    }

    #[test]
    fn full_match_sletter() {
        let lokale = vec![
            lf("raw", "DSCF0001.RAF", "aa11"),
            lf("raw", "DSCF0002.RAF", "bb22"),
        ];
        let server = vec![
            ("raw".into(), "DSCF0001.RAF".into(), Some("aa11".into())),
            ("raw".into(), "DSCF0002.RAF".into(), Some("bb22".into())),
            ("bilde".into(), "extra.jpg".into(), Some("cc33".into())),
        ];
        let k = vurder_sletting(&lokale, &server);
        assert_eq!(k, SlettKonklusjon::FullMatch);
    }

    #[test]
    fn ulik_hash_avbryter() {
        let lokale = vec![lf("raw", "DSCF0001.RAF", "aa11")];
        let server = vec![("raw".into(), "DSCF0001.RAF".into(), Some("ZZZZ".into()))];
        let k = vurder_sletting(&lokale, &server);
        match k {
            SlettKonklusjon::Avbrutt(r, m) => {
                assert_eq!(m, 1);
                assert!(r[0].starts_with("MISMATCH raw/DSCF0001.RAF: lokal og server-hash er ulike"));
            }
            _ => panic!("skal vre avbrutt"),
        }
    }

    #[test]
    fn fil_bare_lokalt_avbryter() {
        // Filen finnes lokalt men ikke p serveren (uopplastet?) — aldri slett
        let lokale = vec![lf("raw", "DSCF0001.RAF", "aa11")];
        let server: Vec<ServerFil> = vec![];
        let k = vurder_sletting(&lokale, &server);
        match k {
            SlettKonklusjon::Avbrutt(r, m) => {
                assert_eq!(m, 1);
                assert!(r[0].contains("finnes ikke p serveren"));
            }
            _ => panic!("skal vre avbrutt"),
        }
    }

    #[test]
    #[test]
    fn uopplastet_fil_uten_server_hash_avbryter() {
        // Lokal fil finnes på serveren, men server-hash mangler
        // (uopplastet) — sletting skal ALDRI kunne gjennomføres.
        let lokale = vec![lf("raw", "DSCF0001.RAF", "aa11")];
        let server = vec![("raw".to_string(), "DSCF0001.RAF".to_string(), None)];
        assert!(matches!(
            vurder_sletting(&lokale, &server),
            SlettKonklusjon::Avbrutt(_, 1)
        ));
    }

    #[test]
    fn uleselig_lokal_fil_avbryter() {
        let lokale = vec![LokalFil {
            subfolder: "raw".into(),
            fil: "DSCF0001.RAF".into(),
            hash: None, // lesefeil
        }];
        let server = vec![("raw".into(), "DSCF0001.RAF".into(), Some("aa11".into()))];
        let k = vurder_sletting(&lokale, &server);
        match k {
            SlettKonklusjon::Avbrutt(r, m) => {
                assert_eq!(m, 1);
                assert!(r[0].starts_with("FEIL raw/DSCF0001.RAF"));
            }
            _ => panic!("skal vre avbrutt"),
        }
    }

    #[test]
    fn tom_lokal_liste_avbryter() {
        let k = vurder_sletting(&[], &[]);
        match k {
            SlettKonklusjon::Avbrutt(_, m) => assert_eq!(m, 1),
            _ => panic!("skal vre avbrutt"),
        }
    }

    #[test]
    fn flere_avvik_telles_og_rapporteres() {
        let lokale = vec![
            lf("raw", "a.RAF", "aa"),
            lf("raw", "b.RAF", "bb"),
            lf("raw", "c.RAF", "cc"),
        ];
        let server = vec![
            ("raw".into(), "a.RAF".into(), Some("aa".into())), // match
            ("raw".into(), "b.RAF".into(), None),              // ingen hash p server
            // c.RAF: mangler helt
        ];
        let k = vurder_sletting(&lokale, &server);
        match k {
            SlettKonklusjon::Avbrutt(r, m) => {
                assert_eq!(m, 2);
                assert!(r.iter().any(|x| x.contains("b.RAF: serveren har ingen hash for filen")));
                assert!(r.iter().any(|x| x.contains("c.RAF: finnes ikke p serveren")));
                assert!(r.iter().any(|x| x.contains("NOTE raw/a.RAF: bare p serveren")) == false);
            }
            _ => panic!("skal vre avbrutt"),
        }
    }
}
