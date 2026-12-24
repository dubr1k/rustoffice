//! Сторона ведущего: порт, соединения и отправка.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use crate::frame::{pack, unpack};
use crate::line::{Reader, Writer};
use crate::secure::{self, Keys, Pass, random};
use crate::{FromGuest, FromHost, Invite, Right};

/// Столько даётся на знакомство.
pub(crate) const MEETING: Duration = Duration::from_secs(10);
/// Столько можно молчать. Дольше — связь потеряна.
pub(crate) const SILENCE: Duration = Duration::from_secs(20);
/// Как часто напоминать о себе.
pub(crate) const PULSE: Duration = Duration::from_secs(5);
/// Разбор правки требует больше места, чем даёт система.
pub(crate) const STACK: usize = 32 * 1024 * 1024;

/// Сколько соединений открыто одновременно. Лишние закрываются сразу.
const MAX_PEERS: usize = 80;
/// Пока участника не пустили, длинных сообщений от него не ждут.
const MAX_BEFORE: usize = 16 * 1024;
/// Самая большая правка участника, например вставка видео.
const MAX_MESSAGE: usize = 256 * 1024 * 1024;
/// Сколько неотправленного копится для медленного участника.
const MAX_QUEUE: usize = 512 * 1024 * 1024;

/// Одно соединение. Вернувшийся участник приходит с новым номером.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId(u64);

/// Что пришло от участников.
#[derive(Debug)]
pub enum Arrived {
    /// Первым всегда приходит приветствие. Право определяет приглашение.
    Message(PeerId, Right, FromGuest),
    /// Соединение закрыто или оборвалось.
    Gone(PeerId),
}

struct Peer {
    queue: Sender<Vec<u8>>,
    /// Сколько байт ещё не отправлено.
    waiting: Arc<AtomicUsize>,
    is_admitted: Arc<AtomicBool>,
    stream: TcpStream,
}

type Peers = Mutex<HashMap<PeerId, Peer>>;

/// Замок отравляет только сбой в чужом потоке, а сами данные целы.
pub(crate) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Hall<F> {
    keys: Keys,
    passes: [Pass; 2],
    peers: Arc<Peers>,
    count: AtomicUsize,
    next: AtomicU64,
    is_closed: Arc<AtomicBool>,
    notify: F,
}

/// Открытый порт ведущего. Закрывается вместе со значением, и все участники
/// отключаются.
pub struct Host {
    address: SocketAddr,
    key: [u8; 32],
    passes: [Pass; 2],
    peers: Arc<Peers>,
    is_closed: Arc<AtomicBool>,
}

const RIGHTS: [Right; 2] = [Right::Read, Right::Edit];

impl Host {
    /// Начинает приём только на этом компьютере. Порт 0 — любой свободный. `notify` вызывается в потоке
    /// соединения.
    pub fn open(port: u16, notify: impl Fn(Arrived) + Send + Sync + 'static) -> io::Result<Self> {
        Self::open_on(Ipv4Addr::LOCALHOST, port, notify)
    }

    /// Привязывает сеанс к выбранному локальному адресу. При ошибке другой
    /// адрес не подставляется.
    pub fn open_on(
        ip: Ipv4Addr,
        port: u16,
        notify: impl Fn(Arrived) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let socket = TcpListener::bind((ip, port))?;
        let address = socket.local_addr()?;
        let pass = || -> io::Result<Pass> {
            Ok(Pass {
                id: random()?,
                secret: random()?,
            })
        };
        let passes = [pass()?, pass()?];
        let keys = Keys::new()?;
        let key = keys.public;
        let peers = Arc::new(Peers::default());
        let is_closed = Arc::new(AtomicBool::new(false));
        let hall = Arc::new(Hall {
            keys,
            passes: passes.clone(),
            peers: Arc::clone(&peers),
            count: AtomicUsize::new(0),
            next: AtomicU64::new(1),
            is_closed: Arc::clone(&is_closed),
            notify,
        });
        thread::Builder::new()
            .name("rustoffice-host".into())
            .spawn(move || hall.accept(&socket))?;
        Ok(Self {
            address,
            key,
            passes,
            peers,
            is_closed,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.address
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Приглашение с этим правом.
    pub fn invite(&self, host: &str, right: Right) -> Invite {
        let index = usize::from(right == Right::Edit);
        let pass = &self.passes[index];
        Invite {
            host: if self.address.ip().is_loopback() {
                self.address.ip().to_string()
            } else {
                host.trim().to_owned()
            },
            port: self.port(),
            id: pass.id,
            secret: pass.secret,
            key: self.key,
        }
    }

    /// Ставит сообщение в очередь. `false` — соединения уже нет или участник
    /// не успевает принимать.
    pub fn send(&self, peer: PeerId, message: &FromHost) -> bool {
        let mut peers = lock(&self.peers);
        let Some(own) = peers.get(&peer) else {
            return false;
        };
        if matches!(message, FromHost::Welcome(_)) {
            own.is_admitted.store(true, Ordering::SeqCst);
        }
        let Some(bytes) = pack(message) else {
            return false;
        };
        let length = bytes.len();
        let before = own.waiting.fetch_add(length, Ordering::SeqCst);
        // Документ на вход больше предела не запрещается: очередь пуста.
        let is_full = before > 0 && before + length > MAX_QUEUE;
        if is_full || own.queue.send(bytes).is_err() {
            let _ = own.stream.shutdown(Shutdown::Both);
            peers.remove(&peer);
            return false;
        }
        true
    }

    /// Закрывает соединение, когда отправлено всё, что в очереди.
    pub fn dismiss(&self, peer: PeerId) {
        lock(&self.peers).remove(&peer);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.is_closed.store(true, Ordering::SeqCst);
        lock(&self.peers).clear();
        // Поток ждёт соединения. Пустое его разбудит.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(200));
    }
}

impl<F: Fn(Arrived) + Send + Sync + 'static> Hall<F> {
    fn accept(self: &Arc<Self>, socket: &TcpListener) {
        for stream in socket.incoming() {
            if self.is_closed.load(Ordering::SeqCst) {
                return;
            }
            let Ok(stream) = stream else {
                // Например, кончились дескрипторы: ошибка вернулась бы сразу.
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            if self.count.fetch_add(1, Ordering::SeqCst) >= MAX_PEERS {
                self.count.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let place = Place(Arc::clone(self));
            let _ = thread::Builder::new()
                .name("rustoffice-peer".into())
                .stack_size(STACK)
                .spawn(move || {
                    let _ = place.0.serve(stream);
                });
        }
    }

    /// Знакомится и читает сообщения до конца соединения.
    fn serve(&self, mut stream: TcpStream) -> io::Result<()> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(MEETING))?;
        stream.set_write_timeout(Some(SILENCE))?;
        let (index, state) = secure::answer(&self.keys, &self.passes, &mut stream)?;
        let right = RIGHTS[index];
        let mut reader = Reader::new(stream.try_clone()?, Arc::clone(&state));
        let hello = reader.receive(MAX_BEFORE)?;
        let hello = unpack(&hello).filter(|own| matches!(own, FromGuest::Hello(_)));
        let hello = hello.ok_or_else(|| io::Error::other("нет приветствия"))?;
        stream.set_read_timeout(Some(SILENCE))?;

        let id = PeerId(self.next.fetch_add(1, Ordering::SeqCst));
        let (queue, messages) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let is_admitted = Arc::new(AtomicBool::new(false));
        let writer = Writer::new(stream.try_clone()?, state);
        let (sent, closing) = (Arc::clone(&waiting), stream.try_clone()?);
        thread::Builder::new()
            .name("rustoffice-peer-out".into())
            .spawn(move || {
                let _ = deliver(writer, &messages, &sent);
                let _ = closing.shutdown(Shutdown::Both);
            })?;
        {
            let mut peers = lock(&self.peers);
            // Ведущий мог закончить, пока шло знакомство.
            if self.is_closed.load(Ordering::SeqCst) {
                return Ok(());
            }
            let peer = Peer {
                queue,
                waiting,
                is_admitted: Arc::clone(&is_admitted),
                stream,
            };
            peers.insert(id, peer);
        }
        (self.notify)(Arrived::Message(id, right, hello));
        let outcome = self.listen(id, right, &mut reader, &is_admitted);
        lock(&self.peers).remove(&id);
        (self.notify)(Arrived::Gone(id));
        outcome
    }

    fn listen(
        &self,
        id: PeerId,
        right: Right,
        reader: &mut Reader<TcpStream>,
        is_admitted: &AtomicBool,
    ) -> io::Result<()> {
        loop {
            let limit = match is_admitted.load(Ordering::SeqCst) {
                true => MAX_MESSAGE,
                false => MAX_BEFORE,
            };
            let bytes = reader.receive(limit)?;
            if bytes.is_empty() {
                continue;
            }
            let message: Option<FromGuest> = unpack(&bytes);
            let message = message.ok_or_else(|| io::Error::other("сообщение не разобрано"))?;
            if !is_admitted.load(Ordering::SeqCst) && !matches!(message, FromGuest::Bye) {
                return Err(io::Error::other("участника ещё не пустили"));
            }
            let is_last = matches!(message, FromGuest::Bye);
            (self.notify)(Arrived::Message(id, right, message));
            if is_last {
                return Ok(());
            }
        }
    }
}

/// Отправляет очередь, а в тишине напоминает о себе. Заканчивает, когда
/// отправителя больше нет.
pub(crate) fn deliver(
    mut writer: Writer<TcpStream>,
    messages: &Receiver<Vec<u8>>,
    waiting: &AtomicUsize,
) -> io::Result<()> {
    loop {
        match messages.recv_timeout(PULSE) {
            Ok(bytes) => {
                writer.send(&bytes)?;
                waiting.fetch_sub(bytes.len(), Ordering::SeqCst);
            }
            Err(RecvTimeoutError::Timeout) => writer.send(&[])?,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

/// Занятое место. Освобождается и после сбоя в обработчике.
struct Place<F>(Arc<Hall<F>>);

impl<F> Drop for Place<F> {
    fn drop(&mut self) {
        self.0.count.fetch_sub(1, Ordering::SeqCst);
    }
}
