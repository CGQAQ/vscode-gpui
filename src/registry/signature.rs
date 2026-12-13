//! Open VSX signs the exact VSIX bytes with Ed25519. The .sigzip also
//! contains a manifest and an empty PKCS#7 placeholder, neither needed here.
use anyhow::{Context, Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use rustls_pki_types::{SubjectPublicKeyInfoDer, pem::PemObject};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};
use zip::ZipArchive;

// RFC 8410 SubjectPublicKeyInfo: id-Ed25519 (1.3.101.112), absent parameters,
// and a 32-byte BIT STRING with zero unused bits.
const SPKI_PREFIX: &[u8] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";
pub(super) const MAX_SIGZIP: u64 = 16 * 1024 * 1024;

fn public_key(pem: &[u8]) -> Result<[u8; 32]> {
    ensure!(pem.len() <= 4096, "Open VSX public key is too large");
    let mut keys = SubjectPublicKeyInfoDer::pem_slice_iter(pem);
    let der = keys
        .next()
        .context("Missing Open VSX public key")?
        .map_err(|error| anyhow::anyhow!("Invalid Open VSX public key PEM ({error})"))?;
    ensure!(keys.next().is_none(), "Multiple Open VSX public keys");
    der.as_ref()
        .strip_prefix(SPKI_PREFIX)
        .and_then(|key| key.try_into().ok())
        .context("Expected an Ed25519 Open VSX signing key")
}

fn signature(bytes: &[u8]) -> Result<[u8; 64]> {
    ensure!(
        bytes.len() as u64 <= MAX_SIGZIP,
        "Open VSX signature archive is too large"
    );
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).context("Invalid Open VSX signature archive")?;
    ensure!(
        archive.len() <= 8,
        "Too many entries in Open VSX signature archive"
    );
    let mut entry = archive
        .by_name(".signature.sig")
        .context("Missing Open VSX signature")?;
    ensure!(
        entry.is_file() && entry.name_raw() == b".signature.sig" && entry.size() == 64,
        "Invalid Open VSX signature entry"
    );
    let mut signature = [0; 64];
    entry.read_exact(&mut signature)?;
    // Require EOF for the CRC check, without trusting the declared size.
    ensure!(entry.read(&mut [0])? == 0, "Oversized Open VSX signature");
    Ok(signature)
}

// Retain only the public key and detached Ed25519 signature. The original
// sigzip, URL, authorization headers and download metadata are never cached.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Proof {
    key: [u8; 32],
    signature: Vec<u8>,
}

pub(super) fn verify(public_key_pem: &[u8], sigzip: &[u8], vsix: &Path) -> Result<Proof> {
    let proof = Proof {
        key: public_key(public_key_pem)?,
        signature: signature(sigzip)?.to_vec(),
    };
    proof.verify(vsix)?;
    Ok(proof)
}

impl Proof {
    pub(crate) fn verify(&self, vsix: &Path) -> Result<()> {
        ensure!(self.signature.len() == 64, "Invalid Ed25519 signature");
        let mut file = File::open(vsix)?;
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= crate::vsix::MAX_ARCHIVE,
            "Invalid VSIX size or file type"
        );
        // ring needs the whole message for Ed25519. Allocate one bounded buffer,
        // and reject a file that changed length while we were reading it.
        let mut bytes = vec![0; metadata.len() as usize];
        file.read_exact(&mut bytes)?;
        ensure!(
            file.read(&mut [0])? == 0,
            "VSIX changed during verification"
        );
        UnparsedPublicKey::new(&ED25519, self.key)
            .verify(&bytes, &self.signature)
            .map_err(|_| anyhow::anyhow!("Open VSX signature verification failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::Ed25519KeyPair;
    use std::{fs, io::Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    // SPKI of the deterministic test seed [7; 32].
    const PEM: &str = "-----BEGIN PUBLIC KEY-----\n\
        MCowBQYDK2VwAyEA6kpsY+KcUgq+9VB7Ey7F+ZVHdq6+vnuSQh7qaRRG0iw=\n\
        -----END PUBLIC KEY-----\n";

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for &(name, data) in entries {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn verifies_original_bytes_and_rejects_tampering() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let bytes = archive(&[("extension/package.json", br#"{"name":"sample"}"#)]);
        fs::write(file.path(), &bytes).unwrap();
        let signer = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let signed = signer.sign(&bytes);
        let sigzip = archive(&[
            (".signature.sig", signed.as_ref()),
            (".signature.manifest", b"unused"),
            (".signature.p7s", b""),
        ]);
        verify(PEM.as_bytes(), &sigzip, file.path()).unwrap();
        let bad = archive(&[(".signature.sig", &[0; 64])]);
        assert!(verify(PEM.as_bytes(), &bad, file.path()).is_err());
        fs::write(file.path(), [bytes.as_slice(), b"x"].concat()).unwrap();
        assert!(verify(PEM.as_bytes(), &sigzip, file.path()).is_err());
    }

    #[test]
    fn requires_exact_ed25519_key_and_signature_format() {
        assert!(public_key(PEM.replace("K2Vw", "K2Vx").as_bytes()).is_err());
        assert!(public_key(PEM.replace("0iw=", "0iwA").as_bytes()).is_err());
        assert!(public_key(PEM.repeat(2).as_bytes()).is_err());
        assert!(signature(b"not a zip").is_err());
        assert!(signature(&archive(&[("other/.signature.sig", &[0; 64])])).is_err());
        assert!(signature(&archive(&[(".signature.sig", &[0; 65])])).is_err());
    }
}
