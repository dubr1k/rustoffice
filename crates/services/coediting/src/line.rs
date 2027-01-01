//! Защищённое соединение: сообщения любой длины кусками, которые допускает
//! Noise.

use std::io::{self, Read, Write};
use std::sync::Arc;

use snow::StatelessTransportState;

/// Самый большой кусок вместе с меткой подлинности.
const CHUNK: usize = 65_535;
const TAG: usize = 16;
const LENGTH: usize = 4;

/// Номер куска входит в его шифр: переставить, повторить или пропустить кусок
/// незаметно нельзя.
pub(crate) struct Reader<R> {
    stream: R,
    state: Arc<StatelessTransportState>,
    number: u64,
}

pub(crate) struct Writer<W> {
    stream: W,
    state: Arc<StatelessTransportState>,
    number: u64,
}

impl<R: Read> Reader<R> {
    pub fn new(stream: R, state: Arc<StatelessTransportState>) -> Self {
        Self {
            stream,
            state,
            number: 0,
        }
    }

    fn chunk(&mut self) -> io::Result<Vec<u8>> {
        let mut length = [0; 2];
        self.stream.read_exact(&mut length)?;
        let mut sealed = vec![0; usize::from(u16::from_be_bytes(length))];
        self.stream.read_exact(&mut sealed)?;
        let mut open = vec![0; sealed.len()];
        let read = self.state.read_message(self.number, &sealed, &mut open);
        open.truncate(read.map_err(io::Error::other)?);
        self.number += 1;
        Ok(open)
    }

    /// Следующее сообщение не длиннее `limit`. Пустое означает только, что
    /// собеседник на связи.
    pub fn receive(&mut self, limit: usize) -> io::Result<Vec<u8>> {
        self.receive_with_limit(|| limit)
    }

    /// Проверяем право после чтения первого куска. За время ожидания
    /// ведущий мог разрешить участнику присылать правки.
    pub fn receive_with_limit(&mut self, limit: impl FnOnce() -> usize) -> io::Result<Vec<u8>> {
        let mut bytes = self.chunk()?;
        let Some(length) = bytes.first_chunk::<LENGTH>() else {
            return Err(io::Error::other("сообщение без длины"));
        };
        let length = u32::from_be_bytes(*length) as usize;
        if length > limit() {
            return Err(io::Error::other("слишком длинное сообщение"));
        }
        bytes.drain(..LENGTH);
        // Память растёт вместе с пришедшим, а не с обещанной длиной.
        while bytes.len() < length {
            let chunk = self.chunk()?;
            if chunk.is_empty() {
                return Err(io::Error::other("пустой кусок"));
            }
            bytes.extend(chunk);
        }
        match bytes.len() == length {
            true => Ok(bytes),
            false => Err(io::Error::other("сообщение длиннее обещанного")),
        }
    }
}

impl<W: Write> Writer<W> {
    pub fn new(stream: W, state: Arc<StatelessTransportState>) -> Self {
        Self {
            stream,
            state,
            number: 0,
        }
    }

    pub fn send(&mut self, message: &[u8]) -> io::Result<()> {
        let length = u32::try_from(message.len()).map_err(io::Error::other)?;
        let first = message.len().min(CHUNK - TAG - LENGTH);
        let (first, rest) = message.split_at(first);
        self.chunk(&[&length.to_be_bytes(), first].concat())?;
        for part in rest.chunks(CHUNK - TAG) {
            self.chunk(part)?;
        }
        self.stream.flush()
    }

    fn chunk(&mut self, open: &[u8]) -> io::Result<()> {
        let mut sealed = vec![0; 2 + open.len() + TAG];
        let body = &mut sealed[2..];
        let length = self.state.write_message(self.number, open, body);
        let length = u16::try_from(length.map_err(io::Error::other)?);
        let length = length.map_err(io::Error::other)?;
        sealed[..2].copy_from_slice(&length.to_be_bytes());
        self.number += 1;
        self.stream.write_all(&sealed)
    }
}
