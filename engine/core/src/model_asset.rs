//! One pinned identity for build-time staging and on-device verification.
use anyhow::{ensure, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

const LIMIT: u64 = 32_000_000;
pub const MANIFEST: &str = include_str!("../../../models/rallyball-onnx.json");
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Bundling {
    Pending,
    Denied,
    Approved,
}
#[derive(Deserialize)]
pub struct Asset {
    source: String,
    version: String,
    bytes: u64,
    sha256: String,
    bundling: Bundling,
    license_reference: Option<String>,
}
impl Asset {
    pub fn pinned() -> Result<Self> {
        let a: Self = serde_json::from_str(MANIFEST)?;
        ensure!(
            !a.source.trim().is_empty()
                && !a.version.trim().is_empty()
                && a.bytes > 0
                && a.sha256.len() == 64
                && a.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid model metadata"
        );
        Ok(a)
    }
    pub fn eligible(&self) -> bool {
        matches!(self.bundling, Bundling::Approved)
            && self
                .license_reference
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
            && self.bytes <= LIMIT
    }
    pub fn verify(&self, path: &Path) -> Result<()> {
        let file = File::open(path)?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() == self.bytes,
            "invalid model length"
        );
        let mut hash = Sha256::new();
        let n = std::io::copy(
            &mut file.take(
                self.bytes
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("invalid length"))?,
            ),
            &mut hash,
        )?;
        ensure!(
            n == self.bytes && format!("{:x}", hash.finalize()) == self.sha256,
            "model digest mismatch"
        );
        Ok(())
    }
}
#[test]
fn size_and_permission_are_independent() {
    let mut a = Asset::pinned().unwrap();
    a.bundling = Bundling::Pending;
    a.bytes = LIMIT;
    assert!(!a.eligible());
    a.bundling = Bundling::Approved;
    a.license_reference = None;
    assert!(!a.eligible());
    a.license_reference = Some("test fixture".into());
    assert!(a.eligible());
    a.bytes += 1;
    assert!(!a.eligible());
    a.bytes = 1;
    a.bundling = Bundling::Denied;
    assert!(!a.eligible());
}
