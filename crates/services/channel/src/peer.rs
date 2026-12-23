//! Соединение со второй стороной, которая доказала знание секрета.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::Record;
use crate::proof::{is_nonce, mac, nonce, same};

/// Проверенный собеседник. Чтение и запись ограничены общим сроком.
pub struct Peer {
    reader: BufReader<Timed>,
}

/// Чтение с общим сроком: перед каждым чтением ставится оставшееся время.
struct Timed {
    stream: TcpStream,
    deadline: Instant,
}

/// Соединяется с тем, кто оставил запись. `None` — на порту другая программа:
/// секрета она не знает и ничего не получит.
pub fn call(record: &Record, greeting: &str, limit: Duration) -> io::Result<Option<Peer>> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, record.port));
    let mut peer = Peer::new(TcpStream::connect_timeout(&address, limit)?, limit)?;
    let ours = nonce()?;
    peer.write_all(format!("{greeting} {ours}\n").as_bytes())?;
    let line = peer.line(128)?;
    let Some((theirs, proof)) = line.split_once(' ') else {
        return Ok(None);
    };
    if !is_nonce(theirs) || !same(proof, &mac(&record.secret, b"window", &ours, theirs)) {
        return Ok(None);
    }
    let proof = mac(&record.secret, b"caller", &ours, theirs);
    peer.write_all(format!("{proof}\n").as_bytes())?;
    Ok(Some(peer))
}

impl Peer {
    fn new(stream: TcpStream, limit: Duration) -> io::Result<Self> {
        let deadline = Instant::now() + limit;
        stream.set_write_timeout(Some(limit))?;
        Ok(Self {
            reader: BufReader::new(Timed { stream, deadline }),
        })
    }

    /// Проверяет того, кто подключился.
    pub(crate) fn welcome(
        stream: TcpStream,
        secret: &[u8; 32],
        greeting: &str,
        limit: Duration,
    ) -> io::Result<Self> {
        let mut peer = Self::new(stream, limit)?;
        let hello = peer.line(128)?;
        let theirs = hello.strip_prefix(greeting);
        let theirs = theirs.and_then(|rest| rest.strip_prefix(' '));
        let Some(theirs) = theirs.filter(|text| is_nonce(text)) else {
            return Err(io::Error::other("чужое приветствие"));
        };
        let ours = nonce()?;
        let proof = mac(secret, b"window", theirs, &ours);
        peer.write_all(format!("{ours} {proof}\n").as_bytes())?;
        let answer = peer.line(80)?;
        match same(&answer, &mac(secret, b"caller", theirs, &ours)) {
            true => Ok(peer),
            false => Err(io::Error::other("неверный код")),
        }
    }

    /// Новый срок на оставшийся разговор.
    pub fn allow(&mut self, limit: Duration) -> io::Result<()> {
        let timed = self.reader.get_mut();
        timed.deadline = Instant::now() + limit;
        timed.stream.set_write_timeout(Some(limit))
    }

    /// Строка не длиннее `limit` байт вместе с переводом.
    pub fn line(&mut self, limit: u64) -> io::Result<String> {
        let mut line = String::new();
        (&mut self.reader).take(limit).read_line(&mut line)?;
        match line.strip_suffix('\n') {
            Some(line) => Ok(line.to_owned()),
            None => Err(io::Error::other("строка не закончена")),
        }
    }

    pub fn number(&mut self) -> io::Result<u32> {
        let mut bytes = [0; 4];
        self.reader.read_exact(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    /// Сообщение с длиной впереди. Память растёт вместе с пришедшим, а не с
    /// обещанной длиной.
    pub fn receive(&mut self, limit: u32) -> io::Result<Vec<u8>> {
        let length = self.number()?;
        if length > limit {
            return Err(io::Error::other("слишком длинное сообщение"));
        }
        let mut bytes = Vec::new();
        let read = (&mut self.reader)
            .take(length.into())
            .read_to_end(&mut bytes)?;
        match read == length as usize {
            true => Ok(bytes),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }

    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let length = u32::try_from(bytes.len()).map_err(io::Error::other)?;
        self.write_all(&length.to_le_bytes())?;
        self.write_all(bytes)
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.reader.get_mut().stream.write_all(bytes)
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}
