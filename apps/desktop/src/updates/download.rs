//! Скачиваем в новый файл. Кэш тоже проходит полную проверку.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

use super::Failure::{self, Cancelled, Disk, Invalid, Network};
use super::release::{self, Package};

const LATEST: &str = "https://api.github.com/repos/dubr1k/rustoffice/releases/latest";

#[derive(Default)]
pub(super) struct Progress {
    pub cancel: AtomicBool,
    pub bytes: AtomicU64,
}

impl Progress {
    fn check(&self) -> Result<(), Failure> {
        if self.cancel.load(Relaxed) {
            Err(Cancelled)
        } else {
            Ok(())
        }
    }
}

fn network(_error: ureq::Error) -> Failure {
    #[cfg(test)]
    eprintln!("GitHub request failed: {_error:?}");
    Network
}

fn get(url: &str) -> Result<Body, Failure> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: Agent = Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .user_agent("RustOffice-Updater")
        .max_redirects(0)
        .timeout_resolve(Some(Duration::from_secs(20)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(600)))
        .timeout_recv_response(Some(Duration::from_secs(45)))
        .timeout_recv_body(Some(Duration::from_secs(45)))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(network)?;
    if response.status().is_redirection() {
        let target = response
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .ok_or(Invalid)?;
        if !target.starts_with("https://release-assets.githubusercontent.com/") {
            return Err(Invalid);
        }
        response = agent.get(target).call().map_err(network)?;
    }
    if response.status() != 200 {
        return Err(Network);
    }
    Ok(response.into_body())
}

fn small(url: &str, limit: u64) -> Result<Vec<u8>, Failure> {
    get(url)?
        .into_with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(network)
}

pub(super) fn check(current: &str, progress: &Progress) -> Result<Option<Package>, Failure> {
    let json = small(LATEST, 1024 * 1024)?;
    let package = release::latest(&json, current)?;
    if let Some(pkg) = &package {
        progress.check()?;
        let sums = small(&pkg.url("SHA256SUMS"), 65536)?;
        progress.check()?;
        let signature = small(&pkg.url("SHA256SUMS.sig"), 128)?;
        pkg.authenticate(&sums, &signature)?;
    }
    Ok(package)
}

pub(super) fn verified_copy(
    pkg: &Package,
    mut input: impl Read,
    mut output: impl Write,
    progress: &Progress,
) -> Result<(), Failure> {
    let mut buf = [0u8; 65536];
    let mut digest = Sha256::new();
    let mut count = 0;
    loop {
        progress.check()?;
        let n = input.read(&mut buf).map_err(|_| Network)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > pkg.size {
            return Err(Invalid);
        }
        digest.update(&buf[..n]);
        output.write_all(&buf[..n]).map_err(|_| Disk)?;
        progress.bytes.store(count, Relaxed);
    }
    if count != pkg.size
        || digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
            != pkg.hash
    {
        return Err(Invalid);
    }
    Ok(())
}

pub(super) fn fetch(pkg: &Package, dir: &Path, progress: &Progress) -> Result<PathBuf, Failure> {
    fs::create_dir_all(dir).map_err(|_| Disk)?;
    let path = dir.join(&pkg.name);
    if path.try_exists().map_err(|_| Disk)? {
        if path.is_symlink() || !path.is_file() {
            return Err(Disk);
        }
        verified_copy(
            pkg,
            File::open(&path).map_err(|_| Disk)?,
            io::sink(),
            progress,
        )?;
        return Ok(path);
    }
    progress.check()?;
    let mut body = get(&pkg.url(&pkg.name))?;
    let mut nonce = [0; 8];
    getrandom::fill(&mut nonce).map_err(|_| Disk)?;
    let partial = dir.join(format!(
        ".{}.{:x}.part",
        pkg.name,
        u64::from_ne_bytes(nonce)
    ));
    let mut file = File::create_new(&partial).map_err(|_| Disk)?;
    let result = verified_copy(pkg, body.as_reader(), &mut file, progress)
        .and_then(|_| file.sync_all().map_err(|_| Disk));
    drop(file);
    let result = result
        .and_then(|_| progress.check())
        .and_then(|_| fs::hard_link(&partial, &path).map_err(|_| Disk));
    let _ = fs::remove_file(partial);
    result.map(|_| path)
}
