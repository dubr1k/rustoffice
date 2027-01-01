//! Один поток на принятое соединение. После встречи каждый из двух
//! потоков пары передаёт данные в свою сторону без очередей в памяти.

mod rooms;
#[cfg(test)]
mod tests;

use std::io;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::wire::{Request, request};
use rooms::Rooms;

/// Два соединения на каждую работающую пару и одно на ожидающего ведущего.
const MAX_CONNECTIONS: usize = 256;
/// Медленные запросы ограничены отдельно от работающих пар.
const MAX_REQUESTS: usize = 32;
/// Оба редактора посылают служебные сообщения даже в отсутствие правок.
const SILENCE: Duration = Duration::from_secs(40);

/// Слушатель и все подключённые клиенты живут до завершения сервера.
pub struct Server {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl Server {
    /// Возвращается после привязки порта. Ключ нужен для открытия комнат.
    pub fn start(address: SocketAddr, key: [u8; 32]) -> io::Result<Self> {
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let worker = thread::Builder::new()
            .name("relay".into())
            .spawn(move || listen(listener, key, &flag))?;
        Ok(Self {
            address,
            stopped,
            worker: Some(worker),
        })
    }

    /// Фактический адрес, в том числе порт, назначенный системой.
    pub fn local_addr(&self) -> SocketAddr {
        self.address
    }

    /// Для отдельного процесса. Ожидает завершения цикла приёма соединений.
    pub fn run(mut self) -> io::Result<()> {
        self.join()
    }

    fn join(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.take() {
            return worker
                .join()
                .map_err(|_| io::Error::other("relay worker stopped"))?;
        }
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
        let _ = self.join();
    }
}

struct Connection {
    socket: Weak<TcpStream>,
    worker: JoinHandle<()>,
}

fn listen(listener: TcpListener, key: [u8; 32], stopped: &AtomicBool) -> io::Result<()> {
    let rooms = Arc::new(Rooms::default());
    let key = Arc::new(key);
    let mut connections: Vec<Connection> = Vec::new();
    let result = loop {
        if stopped.load(Ordering::Acquire) {
            break Ok(());
        }
        connections.retain(|entry| !entry.worker.is_finished());
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::park_timeout(Duration::from_millis(15));
                continue;
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::Interrupted
                        | io::ErrorKind::ConnectionReset
                ) =>
            {
                continue;
            }
            Err(error) => break Err(error),
        };
        // Одна ссылка у слушателя, остальные только у незавершённых запросов.
        if connections.len() >= MAX_CONNECTIONS || Arc::strong_count(&key) > MAX_REQUESTS {
            continue;
        }
        let socket = Arc::new(stream);
        let entry = Arc::downgrade(&socket);
        let rooms = Arc::clone(&rooms);
        let key = Arc::clone(&key);
        let worker = thread::Builder::new()
            .name("relay-client".into())
            .spawn(move || {
                let _ = serve(socket, key, &rooms);
            });
        match worker {
            Ok(worker) => connections.push(Connection {
                socket: entry,
                worker,
            }),
            Err(_) => thread::park_timeout(Duration::from_millis(100)),
        }
    };
    drop(listener);
    // Сначала прерываем чтение и запись у всех, потом ждём завершения пар.
    for entry in &connections {
        if let Some(stream) = entry.socket.upgrade() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
    for entry in connections {
        let _ = entry.worker.join();
    }
    result
}

fn serve(stream: Arc<TcpStream>, key: Arc<[u8; 32]>, rooms: &Rooms) -> io::Result<()> {
    // На macOS принятый сокет наследует неблокирующий режим слушателя.
    stream.set_nonblocking(false)?;
    let request = request(&mut stream.try_clone()?, &key)?;
    drop(key);
    stream.set_read_timeout(Some(SILENCE))?;
    stream.set_write_timeout(Some(SILENCE))?;
    let partner = match request {
        Request::Host(room) => rooms.host(room, &stream)?,
        Request::Guest(room) => rooms.guest(room, &stream)?,
    };
    if let Some(partner) = partner {
        let result = io::copy(&mut stream.as_ref(), &mut partner.as_ref());
        let _ = stream.shutdown(Shutdown::Both);
        let _ = partner.shutdown(Shutdown::Both);
        result?;
    }
    Ok(())
}
