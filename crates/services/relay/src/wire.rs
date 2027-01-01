//! Ведущий и Relay подтверждают общий ключ через Noise. Комната
//! регистрируется только после ответа сервера. Ключ профиля сетью не передаётся.
//! После PAIRED по этим сокетам идёт отдельное сквозное соединение редакторов.
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use snow::Builder;

const HOST: &[u8; 8] = b"ro-host1";
const GUEST: &[u8; 8] = b"ro-join1";
const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
const FRAME: usize = 48;
pub const TIMEOUT: Duration = Duration::from_secs(8);

const CHALLENGE: u8 = 1;
const DENIED: u8 = 2;
pub const READY: u8 = 3;
pub const PAIRED: u8 = 4;
pub const BUSY: u8 = 5;
pub const ABSENT: u8 = 6;
pub const PULSE: u8 = 7;

fn handshake(key: &[u8; 32]) -> io::Result<Builder<'_>> {
    Builder::new(PATTERN.parse().map_err(io::Error::other)?)
        .prologue(HOST)
        .and_then(|b| b.psk(0, key))
        .map_err(io::Error::other)
}

pub fn status(stream: &mut TcpStream) -> io::Result<u8> {
    let mut byte = [0];
    stream.read_exact(&mut byte)?;
    match byte[0] {
        BUSY => Err(io::ErrorKind::ResourceBusy.into()),
        DENIED => Err(io::ErrorKind::PermissionDenied.into()),
        ABSENT => Err(io::ErrorKind::NotFound.into()),
        value => Ok(value),
    }
}

pub fn register(stream: &mut TcpStream, key: &[u8; 32], room: &[u8; 32]) -> io::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    let mut state = handshake(key)?
        .build_initiator()
        .map_err(io::Error::other)?;
    let mut frame = [0; FRAME];
    let len = state
        .write_message(&[], &mut frame)
        .map_err(io::Error::other)?;
    stream.write_all(HOST)?;
    stream.write_all(&frame[..len])?;
    if status(stream)? != CHALLENGE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    frame = receive(stream, deadline)?;
    state
        .read_message(&frame, &mut [])
        .map_err(|_| io::ErrorKind::PermissionDenied)?;
    let mut transport = state.into_transport_mode().map_err(io::Error::other)?;
    let len = transport
        .write_message(room, &mut frame)
        .map_err(io::Error::other)?;
    stream.write_all(&frame[..len])
}

pub fn visit(stream: &mut TcpStream, room: &[u8; 32]) -> io::Result<()> {
    stream.write_all(GUEST)?;
    stream.write_all(room)
}

#[cfg(feature = "server")]
pub enum Request {
    Host([u8; 32]),
    Guest([u8; 32]),
}

/// Общий срок на весь запрос, включая тех, кто присылает по одному байту.
fn receive<const N: usize>(stream: &mut TcpStream, deadline: Instant) -> io::Result<[u8; N]> {
    let mut data = [0; N];
    let mut rest = &mut data[..];
    while !rest.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(rest)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            count => rest = &mut rest[count..],
        }
    }
    Ok(data)
}

#[cfg(feature = "server")]
pub fn request(stream: &mut TcpStream, key: &[u8; 32]) -> io::Result<Request> {
    let deadline = Instant::now() + TIMEOUT;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_nodelay(true)?;
    match &receive(stream, deadline)? {
        GUEST => return Ok(Request::Guest(receive(stream, deadline)?)),
        HOST => (),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    let first = receive::<FRAME>(stream, deadline)?;
    let mut state = handshake(key)?
        .build_responder()
        .map_err(io::Error::other)?;
    if state.read_message(&first, &mut []).is_err() {
        stream.write_all(&[DENIED])?;
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut frame = [0; FRAME];
    let len = state
        .write_message(&[], &mut frame)
        .map_err(io::Error::other)?;
    stream.write_all(&[CHALLENGE])?;
    stream.write_all(&frame[..len])?;
    let mut transport = state.into_transport_mode().map_err(io::Error::other)?;
    let message = receive::<FRAME>(stream, deadline)?;
    let mut room = [0; 32];
    let len = transport
        .read_message(&message, &mut room)
        .map_err(io::Error::other)?;
    if len != room.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Request::Host(room))
}
