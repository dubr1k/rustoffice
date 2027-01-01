//! Единственный закрытый файл службы содержит два поля в фиксированном
//! порядке. Адрес приглашения может отличаться от адреса прослушивания.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;

use ro_relay::RelayProfile;

const MAX_SIZE: u64 = 4096;

pub struct Config {
    pub listen: SocketAddr,
    pub profile: RelayProfile,
}

fn invalid_config() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid relay configuration")
}

fn parse_listen(value: &str) -> io::Result<SocketAddr> {
    value
        .parse::<SocketAddr>()
        .ok()
        .filter(|addr| addr.port() != 0 && !addr.ip().is_multicast())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a listening IP:PORT"))
}

impl Config {
    pub fn init(path: &Path, public: &str, listen: Option<&str>) -> io::Result<()> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "expected a public HOST:PORT");
        let port = public
            .rsplit_once(':')
            .and_then(|(_, port)| port.parse::<u16>().ok())
            .filter(|&port| port != 0)
            .ok_or_else(invalid)?;
        let listen = match listen {
            Some(value) => parse_listen(value)?,
            None => SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        };
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(io::Error::other)?;
        let profile = RelayProfile::new(public, key).ok_or_else(invalid)?;

        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(
                    error.kind(),
                    "configuration already exists, refusing to overwrite",
                )
            } else {
                error
            }
        })?;
        writeln!(file, "listen={listen}\nprofile={}", profile.code())?;
        file.sync_all()
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(invalid_config());
        }
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_SIZE {
            return Err(invalid_config());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "configuration is not private, run chmod 600 on the file",
                ));
            }
        }
        let mut text = String::new();
        let size = file.take(MAX_SIZE + 1).read_to_string(&mut text)?;
        if size as u64 > MAX_SIZE {
            return Err(invalid_config());
        }
        let mut lines = text.lines();
        let listen = lines.next().and_then(|line| line.strip_prefix("listen="));
        let listen = parse_listen(listen.ok_or_else(invalid_config)?)?;
        let profile = lines
            .next()
            .and_then(|line| line.strip_prefix("profile="))
            .and_then(RelayProfile::read)
            .ok_or_else(invalid_config)?;
        if lines.next().is_some() {
            return Err(invalid_config());
        }
        Ok(Self { listen, profile })
    }
}
