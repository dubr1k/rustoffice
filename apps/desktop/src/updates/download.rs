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

#[derive(Clone, Copy)]
enum Transfer {
    Metadata,
    Archive,
}

fn client(transfer: Transfer) -> Agent {
    // В ureq recv_body ограничивает весь ответ, даже когда данные поступают.
    // Архиву оставляем весь бюджет запроса. Для описания и списка он короче.
    let total = Duration::from_secs(600);
    let body = match transfer {
        Transfer::Metadata => Duration::from_secs(45),
        Transfer::Archive => total,
    };
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .user_agent("RustOffice-Updater")
        .max_redirects(0)
        .timeout_resolve(Some(Duration::from_secs(20)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_global(Some(total))
        .timeout_recv_response(Some(Duration::from_secs(45)))
        .timeout_recv_body(Some(body))
        .build()
        .into()
}

fn get(url: &str, transfer: Transfer) -> Result<Body, Failure> {
    let agent = client(transfer);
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
    get(url, Transfer::Metadata)?
        .into_with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(network)
}

pub(super) fn check(current: &str, progress: &Progress) -> Result<Option<Package>, Failure> {
    let json = small(LATEST, 1024 * 1024)?;
    release::latest(&json, current, |url, limit| {
        progress.check()?;
        let data = small(url, limit)?;
        progress.check()?;
        Ok(data)
    })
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
    if count != pkg.size || release::hex_digest(&digest.finalize()) != pkg.hash {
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
    let mut body = get(&pkg.url(&pkg.name), Transfer::Archive)?;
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

#[test]
fn large_archive_can_take_longer_than_metadata() {
    let meta = client(Transfer::Metadata).config().timeouts();
    let zip = client(Transfer::Archive).config().timeouts();
    assert_eq!(meta.recv_body, Some(Duration::from_secs(45)));
    assert_eq!(zip.recv_response, meta.recv_response);
    assert_eq!(zip.global, Some(Duration::from_secs(600)));
    assert_eq!(zip.recv_body, zip.global);
}
