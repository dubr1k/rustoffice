//! Проверяем по адресу прослушивания и ключу из текущего файла. Успех
//! подтверждает пересылку в обе стороны, но не доступ снаружи через DNS и NAT.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use ro_relay::{Endpoint, Registration, RelayProfile, join};

use crate::config::Config;

pub fn check(config: &Config) -> io::Result<()> {
    check_with_timeout(config, Duration::from_secs(5))
}

fn destination(address: SocketAddr) -> SocketAddr {
    match address {
        SocketAddr::V4(v4) if v4.ip().is_unspecified() => (Ipv4Addr::LOCALHOST, v4.port()).into(),
        SocketAddr::V6(v6) if v6.ip().is_unspecified() => (Ipv6Addr::LOCALHOST, v6.port()).into(),
        other => other,
    }
}

enum Event {
    Track(TcpStream),
    Done(io::Result<()>),
}

fn check_with_timeout(config: &Config, timeout: Duration) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    let address = destination(config.listen).to_string();
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid local relay address");
    let profile = RelayProfile::new(&address, *config.profile.key()).ok_or_else(invalid)?;
    let endpoint = Endpoint::new(&address).ok_or_else(invalid)?;
    // Сокет передаётся до первого байта в сеть. После истечения срока
    // позднее подключение не останется без наблюдения в очереди.
    let (sender, events) = mpsc::sync_channel(0);
    thread::Builder::new()
        .name("relay-probe".to_owned())
        .spawn(move || {
            let track = |socket| {
                sender
                    .send(Event::Track(socket))
                    .map_err(|_| io::ErrorKind::Interrupted.into())
            };
            let result = exchange(&profile, &endpoint, track);
            let _ = sender.send(Event::Done(result));
        })?;

    // Один срок и на знакомство, и на ожидание пары, и на передачу.
    // Если connect завершится позже срока, track увидит закрытый канал.
    let mut sockets = Vec::with_capacity(2);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(Event::Track(stream)) => sockets.push(stream),
            Ok(Event::Done(result)) => return result,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::other("relay probe interrupted"));
            }
            Err(RecvTimeoutError::Timeout) => {
                for socket in sockets {
                    let _ = socket.shutdown(Shutdown::Both);
                }
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "local relay probe timed out",
                ));
            }
        }
    }
}

fn exchange(
    profile: &RelayProfile,
    endpoint: &Endpoint,
    track: impl Fn(TcpStream) -> io::Result<()>,
) -> io::Result<()> {
    let mut room = [0; 32];
    getrandom::fill(&mut room).map_err(io::Error::other)?;
    let registration = Registration::open(profile, &room, &track)?;
    let mut guest = join(endpoint, &room, track)?;
    let mut host = registration.wait()?;
    transfer(&mut host, &mut guest)?;
    transfer(&mut guest, &mut host)
}

fn transfer(from: &mut TcpStream, to: &mut TcpStream) -> io::Result<()> {
    let mut sent = [0; 16];
    let mut received = [0; 16];
    getrandom::fill(&mut sent).map_err(io::Error::other)?;
    from.write_all(&sent)?;
    to.read_exact(&mut received)?;
    if received != sent {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "relay returned unexpected data",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_relay::Server;
    use std::net::TcpListener;

    const KEY: [u8; 32] = [9; 32];

    fn config(listen: SocketAddr) -> Config {
        Config {
            listen,
            profile: RelayProfile::new("not-used.invalid:7443", KEY).unwrap(),
        }
    }

    #[test]
    fn wildcard_listeners_use_local_loopback_and_ignore_public_dns() {
        let v4 = "0.0.0.0:7443".parse().unwrap();
        let v6 = "[::]:7443".parse().unwrap();
        assert_eq!(destination(v4).to_string(), "127.0.0.1:7443");
        assert_eq!(destination(v6).to_string(), "[::1]:7443");

        let server = Server::start(([127, 0, 0, 1], 0).into(), KEY).unwrap();
        check(&config(server.local_addr())).unwrap();
        check(&config(([0, 0, 0, 0], server.local_addr().port()).into())).unwrap();
    }

    #[test]
    fn wrong_key_is_reported_without_revealing_it() {
        let server = Server::start(([127, 0, 0, 1], 0).into(), [1; 32]).unwrap();
        let error = check(&config(server.local_addr())).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(!error.to_string().contains(&"09".repeat(32)));
    }

    #[test]
    fn deadline_aborts_an_unresponsive_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let err = check_with_timeout(
            &config(listener.local_addr().unwrap()),
            Duration::from_millis(150),
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        listener.set_nonblocking(true).unwrap();
        let (stream, _) = listener.accept().unwrap();
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut data = Vec::new();
        (&stream).read_to_end(&mut data).unwrap();
        assert!(!data.is_empty());
    }
}
