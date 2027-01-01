//! Одно ожидающее соединение на комнату. Когда гость забрал его,
//! ведущий может сразу открыть ещё одно для следующего участника.

use std::collections::HashMap;
use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::wire::{ABSENT, BUSY, PAIRED, PULSE, READY};

pub(super) const MAX_ROOMS: usize = 64;
const HEARTBEAT: Duration = Duration::from_secs(5);
const PROBE: Duration = Duration::from_millis(200);
/// Когда несколько гостей зашли сразу, даём ведущему время на следующий запрос.
const GRACE: Duration = Duration::from_millis(200);

type Room = [u8; 32];
type Socket = Arc<TcpStream>;

struct Host {
    socket: Socket,
    arrivals: Sender<Guest>,
}

struct Guest {
    socket: Socket,
    paired: Sender<()>,
}

#[derive(Default)]
pub(super) struct Rooms {
    waiting: Mutex<HashMap<Room, Host>>,
    ready: Condvar,
}

impl Rooms {
    fn lock(&self) -> MutexGuard<'_, HashMap<Room, Host>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn host(&self, room: Room, socket: &Socket) -> io::Result<Option<Socket>> {
        let (arrivals, guests) = mpsc::channel();
        {
            let mut waiting = self.lock();
            if waiting.len() >= MAX_ROOMS || waiting.contains_key(&room) {
                drop(waiting);
                socket.as_ref().write_all(&[BUSY])?;
                return Ok(None);
            }
            waiting.insert(
                room,
                Host {
                    socket: Arc::clone(socket),
                    arrivals,
                },
            );
        }
        self.ready.notify_all();
        let result = wait(socket, guests);
        // Старую заявку уже мог забрать гость, а новую удалять нельзя.
        let mut waiting = self.lock();
        if waiting
            .get(&room)
            .is_some_and(|host| Arc::ptr_eq(&host.socket, socket))
        {
            waiting.remove(&room);
        }
        result.map(Some)
    }

    fn take(&self, room: Room) -> Option<Host> {
        let (mut waiting, _) = self
            .ready
            .wait_timeout_while(self.lock(), GRACE, |map| !map.contains_key(&room))
            .unwrap_or_else(PoisonError::into_inner);
        waiting.remove(&room)
    }

    pub(super) fn guest(&self, room: Room, socket: &Socket) -> io::Result<Option<Socket>> {
        let Some(host) = self.take(room) else {
            socket.as_ref().write_all(&[ABSENT])?;
            return Ok(None);
        };
        let (paired, confirmation) = mpsc::channel();
        host.arrivals
            .send(Guest {
                socket: Arc::clone(socket),
                paired,
            })
            .map_err(|_| io::ErrorKind::ConnectionAborted)?;
        // До подтверждения ведущим обеих сторон передавать данные нельзя.
        confirmation
            .recv()
            .map_err(|_| io::ErrorKind::ConnectionAborted)?;
        Ok(Some(host.socket))
    }
}

fn wait(host: &TcpStream, guests: Receiver<Guest>) -> io::Result<Socket> {
    let mut host = host;
    host.write_all(&[READY])?;
    host.set_nonblocking(true)?;
    let mut last = Instant::now();
    loop {
        let arrival = guests.recv_timeout(PROBE);
        // До PAIRED ведущий только читает. И EOF, и лишние байты закрывают заявку.
        match host.peek(&mut [0]) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(io::ErrorKind::ConnectionAborted.into()),
        }
        match arrival {
            Ok(guest) => {
                host.set_nonblocking(false)?;
                host.write_all(&[PAIRED])?;
                guest.socket.as_ref().write_all(&[PAIRED])?;
                guest
                    .paired
                    .send(())
                    .map_err(|_| io::ErrorKind::ConnectionAborted)?;
                return Ok(guest.socket);
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            Err(RecvTimeoutError::Timeout) => {
                if last.elapsed() >= HEARTBEAT {
                    host.write_all(&[PULSE])?;
                    last = Instant::now();
                }
            }
        }
    }
}
