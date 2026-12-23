//! Приём соединений.

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::proof::random;
use crate::{Peer, Record};

/// Сколько соединений обслуживается одновременно. Лишние закрываются сразу.
const MAX_CLIENTS: usize = 8;

/// Открытый порт. Закрывается вместе со значением.
pub struct Door {
    record: Record,
    is_closed: Arc<AtomicBool>,
}

impl Door {
    /// Начинает приём. `limit` — срок знакомства, `serve` работает в своём
    /// потоке на каждое соединение, поэтому молчащий собеседник не задерживает
    /// остальных. Запись о порте публикует вызывающий.
    pub fn open(
        greeting: &'static str,
        limit: Duration,
        serve: impl Fn(Peer) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let record = Record {
            port: socket.local_addr()?.port(),
            secret: random()?,
        };
        let is_closed = Arc::new(AtomicBool::new(false));
        let (secret, closed) = (record.secret, Arc::clone(&is_closed));
        let serve = Arc::new(move |stream: TcpStream| {
            if let Ok(peer) = Peer::welcome(stream, &secret, greeting, limit) {
                serve(peer);
            }
        });
        thread::Builder::new()
            .name("rustoffice-door".into())
            .spawn(move || accept(&socket, &closed, &serve))?;
        Ok(Self { record, is_closed })
    }

    pub fn record(&self) -> &Record {
        &self.record
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.is_closed.store(true, Ordering::SeqCst);
        // Поток ждёт соединения. Пустое его разбудит.
        let address = (Ipv4Addr::LOCALHOST, self.record.port).into();
        let _ = TcpStream::connect_timeout(&address, Duration::from_millis(200));
    }
}

fn accept<F>(socket: &TcpListener, is_closed: &AtomicBool, serve: &Arc<F>)
where
    F: Fn(TcpStream) + Send + Sync + 'static,
{
    let clients = Arc::new(AtomicUsize::new(0));
    for stream in socket.incoming() {
        if is_closed.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else { continue };
        if clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
            clients.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let place = Place(Arc::clone(&clients));
        let serve = Arc::clone(serve);
        // Не запустившийся поток вернёт место вместе с замыканием.
        let _ = thread::Builder::new()
            .name("rustoffice-door-client".into())
            .spawn(move || {
                let _place = place;
                serve(stream);
            });
    }
}

/// Занятое место. Освобождается и после сбоя в обработчике.
struct Place(Arc<AtomicUsize>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::call;

    const GREETING: &str = "rustoffice-test 1";
    const LIMIT: Duration = Duration::from_secs(2);

    #[test]
    fn messages_pass_only_with_the_secret() {
        let (sender, received) = mpsc::channel();
        let door = Door::open(GREETING, LIMIT, move |mut peer| {
            let message = peer.receive(64).unwrap();
            peer.send(b"ok").unwrap();
            let _ = sender.send(message);
        })
        .unwrap();
        let mut peer = call(door.record(), GREETING, LIMIT).unwrap().unwrap();
        peer.send("привет".as_bytes()).unwrap();
        assert_eq!(peer.receive(2).unwrap(), b"ok");
        assert_eq!(received.recv().unwrap(), "привет".as_bytes());
        let forged = Record {
            secret: [9; 32],
            ..door.record().clone()
        };
        assert!(call(&forged, GREETING, LIMIT).unwrap().is_none());
    }

    #[test]
    fn closed_door_accepts_nobody() {
        let door = Door::open(GREETING, LIMIT, |_| {}).unwrap();
        let record = door.record().clone();
        drop(door);
        thread::sleep(Duration::from_millis(50));
        let answer = call(&record, GREETING, LIMIT);
        assert!(!matches!(answer, Ok(Some(_))));
    }
}
