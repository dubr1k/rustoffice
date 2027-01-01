//! Версию и имя пакета строим сами. Из ответа GitHub не берём пути и команды.
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde::Deserialize;
use sha2::{Digest, Sha256};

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
    state: String,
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

impl Release {
    fn asset(&self, name: &str, max_size: u64) -> Result<(&Asset, String), Failure> {
        let mut matches = self.assets.iter().filter(|a| a.name == name);
        let asset = matches.next().ok_or(Unsupported)?;
        if matches.next().is_some()
            || asset.state != "uploaded"
            || !(1..=max_size).contains(&asset.size)
        {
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
        Ok((asset, hash.to_ascii_lowercase()))
    }

    // В выпусках начиная с 0.1.3 источник контрольных сумм — метаданные
    // GitHub через HTTPS. Список сверяем с тем же ответом, что и архив.
    fn verify_list(&self, sums: &[u8], pkg: &Package) -> Result<(), Failure> {
        let (asset, expected) = self.asset("SHA256SUMS", MAX_SUMS).map_err(|_| Invalid)?;
        if sums.len() as u64 != asset.size || hex_digest(&Sha256::digest(sums)) != expected {
            return Err(Invalid);
        }
        let text = std::str::from_utf8(sums).map_err(|_| Invalid)?;
        let mut names = std::collections::BTreeSet::new();
        for line in text.lines() {
            let (hash, name) = line.split_once("  ").ok_or(Invalid)?;
            if !names.insert(name) || name.contains(['/', '\\']) || name.starts_with('.') {
                return Err(Invalid);
            }
            let (_, expected) = self.asset(name, u64::MAX).map_err(|_| Invalid)?;
            if hash != expected {
                return Err(Invalid);
            }
        }
        names
            .contains(pkg.name.as_str())
            .then_some(())
            .ok_or(Invalid)
    }
}

const MAX_SUMS: u64 = 65536;

pub(super) fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn latest(
    json: &[u8],
    current: &str,
    mut load: impl FnMut(&str, u64) -> Result<Vec<u8>, Failure>,
) -> Result<Option<Package>, Failure> {
    use std::env::consts::{ARCH, OS};
    let mut release: Release = serde_json::from_slice(json).map_err(|_| Invalid)?;
    let version = release.tag_name.strip_prefix('v').ok_or(Invalid)?;
    let target = number(version)?;
    if release.draft || release.prerelease || target <= number(current)? {
        return Ok(None);
    }
    let name = archive(version, OS, ARCH)?;
    let (asset, hash) = release.asset(&name, 512 * 1024 * 1024)?;
    let package = Package {
        version: version.into(),
        name,
        size: asset.size,
        hash,
        body: release
            .body
            .take()
            .filter(|s| s.len() <= 65536)
            .unwrap_or_default(),
    };
    let sums = load(&package.url("SHA256SUMS"), MAX_SUMS)?;
    // Формат задаёт версия выпуска. Ошибка проверки никогда не меняет формат.
    if target < [0, 1, 3] {
        let signature = load(&package.url("SHA256SUMS.sig"), 128)?;
        package.authenticate(&sums, &signature)?;
    } else {
        release.verify_list(&sums, &package)?;
    }
    Ok(Some(package))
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
