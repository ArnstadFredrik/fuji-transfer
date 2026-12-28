//! SHA-256 av filer — innholdsbasert duplikatdeteksjon (samme semantikk som
//! bilde-inject: samme innhold = samme hash uansett filnavn; redigert kopi
//! = ny hash = nytt bilde). Strømmes i 1 MB-biter.

use std::io::Read as _;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::Error;

pub fn sha256_fil(sti: &Path) -> Result<String, Error> {
    let mut fil =
        std::fs::File::open(sti).map_err(|e| Error::Http(format!("kunne ikke åpne filen: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = fil
            .read(&mut buf)
            .map_err(|e| Error::Http(format!("kunne ikke lese filen: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_kjent_verdi() {
        let dir = std::env::temp_dir().join(format!("ft-hash-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fil = dir.join("tom.bin");
        std::fs::write(&fil, b"").unwrap();
        // SHA-256 av tom input (kjent konstant)
        assert_eq!(
            sha256_fil(&fil).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
