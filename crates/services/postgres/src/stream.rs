//! Соединение: TCP, переход на TLS и чтение с отменой.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use native_tls::{HandshakeError, TlsConnector, TlsStream};

use crate::{Failure, Login};

const CONNECT: Duration = Duration::from_secs(15);
/// Как часто ожидание проверяет отмену.
const POLL: Duration = Duration::from_millis(200);
/// Номер запроса на шифрование.
const ENCRYPT: u32 = 80_877_103;

enum Wire {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

pub(crate) struct Stream<'a> {
    wire: Wire,
    buffer: Vec<u8>,
    start: usize,
    deadline: Instant,
    stop: &'a dyn Fn() -> bool,
    /// Пароль нельзя подслушать: канал зашифрован или не покидает компьютер.
    pub is_private: bool,
}

fn network(error: impl ToString) -> Failure {
    Failure::Network(error.to_string())
}

impl<'a> Stream<'a> {
    pub fn open(login: &Login, seconds: u64, stop: &'a dyn Fn() -> bool) -> Result<Self, Failure> {
        let addresses = (login.host.as_str(), login.port)
            .to_socket_addrs()
            .map_err(network)?;
        let mut failure = Failure::Network("no address".to_owned());
        let mut found = None;
        for address in addresses {
            if stop() {
                return Err(Failure::Stopped);
            }
            match TcpStream::connect_timeout(&address, CONNECT) {
                Ok(own) => {
                    found = Some(own);
                    break;
                }
                Err(error) => failure = network(error),
            }
        }
        let mut socket = found.ok_or(failure)?;
        socket.set_read_timeout(Some(CONNECT)).map_err(network)?;
        socket.set_write_timeout(Some(CONNECT)).map_err(network)?;
        let _ = socket.set_nodelay(true);
        let is_local = socket
            .peer_addr()
            .is_ok_and(|address| address.ip().is_loopback());

        let mut request = 8u32.to_be_bytes().to_vec();
        request.extend(ENCRYPT.to_be_bytes());
        socket.write_all(&request).map_err(network)?;
        // Читается ровно один байт: всё, что пришло бы следом без шифрования,
        // мог подставить посторонний.
        let mut answer = [0];
        socket.read_exact(&mut answer).map_err(network)?;
        let wire = match answer[0] {
            b'S' => {
                let connector = TlsConnector::new().map_err(encryption)?;
                let secure = connector.connect(&login.host, socket);
                Wire::Tls(Box::new(secure.map_err(|error| match error {
                    HandshakeError::Failure(error) => encryption(error),
                    HandshakeError::WouldBlock(_) => network("timeout"),
                })?))
            }
            b'N' if is_local || login.allows_plain => Wire::Plain(socket),
            b'N' => return Err(Failure::Plain),
            _ => return Err(Failure::Protocol),
        };
        let is_encrypted = matches!(wire, Wire::Tls(_));
        let own = Self {
            wire,
            buffer: Vec::new(),
            start: 0,
            deadline: Instant::now() + Duration::from_secs(seconds),
            stop,
            is_private: is_encrypted || is_local,
        };
        own.socket().set_read_timeout(Some(POLL)).map_err(network)?;
        Ok(own)
    }

    fn socket(&self) -> &TcpStream {
        match &self.wire {
            Wire::Plain(own) => own,
            Wire::Tls(own) => own.get_ref(),
        }
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        let sent = match &mut self.wire {
            Wire::Plain(own) => own.write_all(bytes).and_then(|()| own.flush()),
            Wire::Tls(own) => own.write_all(bytes).and_then(|()| own.flush()),
        };
        sent.map_err(network)
    }

    /// Ждёт, пока в буфере наберётся `count` байтов.
    fn fill(&mut self, count: usize) -> Result<(), Failure> {
        if self.start > 0 && self.buffer.len() - self.start < count {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
        let mut block = [0; 32 << 10];
        while self.buffer.len() - self.start < count {
            if (self.stop)() {
                return Err(Failure::Stopped);
            }
            let read = match &mut self.wire {
                Wire::Plain(own) => own.read(&mut block),
                Wire::Tls(own) => own.read(&mut block),
            };
            match read {
                Ok(0) => return Err(network("the connection was closed")),
                Ok(read) => self.buffer.extend_from_slice(&block[..read]),
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    if Instant::now() > self.deadline {
                        return Err(network("timeout"));
                    }
                }
                Err(error) => return Err(network(error)),
            }
        }
        Ok(())
    }

    /// Вид и тело следующего сообщения. Длиннее `limit` не читается.
    pub fn message(&mut self, limit: usize) -> Result<(u8, Vec<u8>), Failure> {
        if (self.stop)() {
            return Err(Failure::Stopped);
        }
        self.fill(5)?;
        let head = &self.buffer[self.start..self.start + 5];
        let kind = head[0];
        let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        let length = length.checked_sub(4).ok_or(Failure::Protocol)?;
        if length > limit {
            return Err(Failure::TooLarge);
        }
        self.start += 5;
        self.fill(length)?;
        let body = self.buffer[self.start..self.start + length].to_vec();
        self.start += length;
        Ok((kind, body))
    }
}

fn encryption(error: impl ToString) -> Failure {
    Failure::Encryption(error.to_string())
}
