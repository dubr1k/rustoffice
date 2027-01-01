//! Исходящие подключения. Вызывать только в рабочих потоках.
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::{Endpoint, RelayProfile, wire};

fn connect(endpoint: &Endpoint) -> io::Result<TcpStream> {
    let addresses = endpoint.as_str().to_socket_addrs()?;
    let mut last = io::ErrorKind::NotFound.into();
    let deadline = Instant::now() + wire::TIMEOUT;
    for address in addresses {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match TcpStream::connect_timeout(&address, left.min(Duration::from_secs(4))) {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                stream.set_read_timeout(Some(wire::TIMEOUT))?;
                stream.set_write_timeout(Some(wire::TIMEOUT))?;
                return Ok(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Ведущий держит одно свободное соединение на комнату. После передачи
/// сокета участнику сразу открывает следующее.
pub struct Registration(TcpStream);

impl Registration {
    pub fn open(
        profile: &RelayProfile,
        room: &[u8; 32],
        track: impl FnOnce(TcpStream) -> io::Result<()>,
    ) -> io::Result<Self> {
        let mut stream = connect(&profile.endpoint)?;
        track(stream.try_clone()?)?;
        wire::register(&mut stream, profile.key(), room)?;
        if wire::status(&mut stream)? != wire::READY {
            return Err(io::ErrorKind::InvalidData.into());
        }
        stream.set_read_timeout(Some(Duration::from_secs(18)))?;
        Ok(Self(stream))
    }

    pub fn wait(mut self) -> io::Result<TcpStream> {
        loop {
            match wire::status(&mut self.0)? {
                wire::PULSE => (),
                wire::PAIRED => return Ok(self.0),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }
}

/// Гостю достаточно адреса и идентификатора комнаты. Право на документ
/// проверяется отдельно ведущим уже внутри сквозного канала.
pub fn join(
    endpoint: &Endpoint,
    room: &[u8; 32],
    track: impl FnOnce(TcpStream) -> io::Result<()>,
) -> io::Result<TcpStream> {
    let mut stream = connect(endpoint)?;
    track(stream.try_clone()?)?;
    wire::visit(&mut stream, room)?;
    if wire::status(&mut stream)? != wire::PAIRED {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(stream)
}
