//! Версию и имя пакета строим сами. Из ответа GitHub не берём пути и команды.
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde::Deserialize;

use super::Failure::{self, Invalid, Unsupported};

pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(super) const REPO: &str = "https://github.com/dubr1k/rustoffice/releases";
const KEY: &[u8] = include_bytes!("public.sec1");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
    body: Option<String>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct Package {
    pub version: String,
    pub name: String,
    pub body: String,
    pub size: u64,
    pub hash: String,
}

pub(super) fn number(version: &str) -> Result<[u32; 3], Failure> {
    let mut fields = version.split('.');
    let mut result = [0; 3];
    for part in &mut result {
        let field = fields.next().ok_or(Invalid)?;
        *part = field.parse().map_err(|_| Invalid)?;
        if field != part.to_string() {
            return Err(Invalid);
        }
    }
    fields.next().is_none().then_some(result).ok_or(Invalid)
}

pub(super) fn archive(version: &str, os: &str, arch: &str) -> Result<String, Failure> {
    Ok(match (os, arch) {
        ("macos", "aarch64") => format!("RustOffice-{version}-macos-arm64.zip"),
        ("macos", "x86_64") => format!("RustOffice-{version}-macos-x86_64.zip"),
        ("windows", "x86_64") => format!("RustOffice-{version}-windows-x64.zip"),
        ("linux", "x86_64") => format!("rustoffice-{version}-linux-x86_64.tar.gz"),
        _ => return Err(Unsupported),
    })
}

pub(super) fn latest(json: &[u8], current: &str) -> Result<Option<Package>, Failure> {
    use std::env::consts::{ARCH, OS};
    let release: Release = serde_json::from_slice(json).map_err(|_| Invalid)?;
    let version = release.tag_name.strip_prefix('v').ok_or(Invalid)?;
    if release.draft || release.prerelease || number(version)? <= number(current)? {
        return Ok(None);
    }
    let name = archive(version, OS, ARCH)?;
    let mut matching = release.assets.iter().filter(|a| a.name == name);
    let asset = matching.next().ok_or(Unsupported)?;
    if matching.next().is_some() || !(1..=512 * 1024 * 1024).contains(&asset.size) {
        return Err(Invalid);
    }
    let hash = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or(Invalid)?;
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Invalid);
    }
    Ok(Some(Package {
        version: version.into(),
        name,
        body: release
            .body
            .filter(|s| s.len() <= 65536)
            .unwrap_or_default(),
        size: asset.size,
        hash: hash.to_ascii_lowercase(),
    }))
}

impl Package {
    pub fn url(&self, file: &str) -> String {
        format!("{REPO}/download/v{}/{file}", self.version)
    }

    pub fn authenticate(&self, sums: &[u8], signature: &[u8]) -> Result<(), Failure> {
        let key = VerifyingKey::from_sec1_bytes(KEY).map_err(|_| Invalid)?;
        let signature = Signature::from_der(signature).map_err(|_| Invalid)?;
        key.verify(sums, &signature).map_err(|_| Invalid)?;
        let text = std::str::from_utf8(sums).map_err(|_| Invalid)?;
        let mut lines = text
            .lines()
            .filter_map(|s| s.split_once("  "))
            .filter(|(_, file)| *file == self.name);
        match (lines.next(), lines.next()) {
            (Some((hash, _)), None) if hash == self.hash => Ok(()),
            _ => Err(Invalid),
        }
    }
}
