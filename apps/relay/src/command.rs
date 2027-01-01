//! Администратор передаёт программе только адреса и путь. Секрет создаётся
//! внутри init и выводится исключительно отдельной командой profile.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;

use ro_relay::Server;

use crate::config::Config;

const HELP: &str = "\
RustOffice Relay — a self-hosted TCP relay for RustOffice

  rustoffice-relay init --public HOST:PORT [--listen IP:PORT] --config FILE
  rustoffice-relay check --config FILE
  rustoffice-relay profile --config FILE
  rustoffice-relay serve --config FILE
  rustoffice-relay --version

init creates a new private file. The default listener is 0.0.0.0 on the public port.
check validates the file locally without opening a socket.
profile prints the secret host profile. Run privately and share only with hosts.
serve starts the relay. Allow inbound TCP to the public port on the server.";

fn usage() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid options, see --help")
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let action = args.next().ok_or_else(usage)?;
    let action = action.to_str().ok_or_else(usage)?;
    match action {
        "--help" | "-h" if args.next().is_none() => return writeln!(io::stdout(), "{HELP}"),
        "--version" if args.next().is_none() => {
            return writeln!(
                io::stdout(),
                "rustoffice-relay {}",
                env!("CARGO_PKG_VERSION")
            );
        }
        "init" | "serve" | "check" | "profile" => {}
        _ => return Err(usage()),
    }
    let mut path = None;
    let mut public = None;
    let mut listen = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(usage)?;
        if value.is_empty() || value.as_encoded_bytes().starts_with(b"--") {
            return Err(usage());
        }
        let slot = match flag.to_str() {
            Some("--config") => &mut path,
            Some("--public") if action == "init" => &mut public,
            Some("--listen") if action == "init" => &mut listen,
            _ => return Err(usage()),
        };
        if slot.replace(value).is_some() {
            return Err(usage());
        }
    }
    let path = Path::new(path.as_deref().ok_or_else(usage)?);
    if action == "init" {
        let public = public
            .as_deref()
            .and_then(|v| v.to_str())
            .ok_or_else(usage)?;
        let listen = listen
            .map(|v| v.into_string().map_err(|_| usage()))
            .transpose()?;
        Config::init(path, public, listen.as_deref())?;
        return writeln!(
            io::stdout(),
            "Private configuration created. Use the profile command in a private terminal."
        );
    }

    let config = Config::load(path)?;
    match action {
        "check" => writeln!(
            io::stdout(),
            "OK  public={}  listen={}",
            config.profile.endpoint(),
            config.listen
        ),
        "profile" => writeln!(io::stdout(), "{}", config.profile.code()),
        "serve" => {
            let server = Server::start(config.listen, *config.profile.key())
                .map_err(|err| io::Error::other(format!("cannot start listener ({err})")))?;
            writeln!(io::stderr(), "Listening on {}", server.local_addr())?;
            server.run()
        }
        _ => Err(usage()),
    }
}
