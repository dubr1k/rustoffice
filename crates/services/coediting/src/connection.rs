//! Свободное исходящее соединение ведущего и его восстановление.
//! Обрыв регистрации не заканчивает уже начатые разговоры с участниками.

use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use ro_relay::{Registration, RelayProfile};

use crate::host::lock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayStatus {
    Connecting,
    Ready,
    Offline,
    Denied,
    Busy,
}

struct State {
    status: RelayStatus,
    stopped: bool,
    waiting: Option<TcpStream>,
}

pub(crate) struct Connection(Mutex<State>);

impl Connection {
    pub fn new() -> Self {
        Self(Mutex::new(State {
            status: RelayStatus::Connecting,
            stopped: false,
            waiting: None,
        }))
    }

    pub fn status(&self) -> RelayStatus {
        lock(&self.0).status
    }

    pub fn stop(&self) {
        let mut state = lock(&self.0);
        state.stopped = true;
        if let Some(waiting) = state.waiting.take() {
            let _ = waiting.shutdown(Shutdown::Both);
        }
    }

    fn set(&self, status: RelayStatus, notify: &impl Fn(RelayStatus)) {
        let mut state = lock(&self.0);
        if !state.stopped && state.status != status {
            state.status = status;
            drop(state);
            notify(status);
        }
    }

    fn wait(
        &self,
        profile: &RelayProfile,
        room: &[u8; 32],
        notify: &impl Fn(RelayStatus),
    ) -> io::Result<TcpStream> {
        let registration = Registration::open(profile, room, |socket| {
            let mut state = lock(&self.0);
            if state.stopped {
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.waiting = Some(socket);
            Ok(())
        })?;
        self.set(RelayStatus::Ready, notify);
        registration.wait()
    }

    pub fn run(
        &self,
        profile: RelayProfile,
        room: [u8; 32],
        notify: impl Fn(RelayStatus),
        accept: impl Fn(TcpStream),
    ) {
        let mut delay = 1;
        while !lock(&self.0).stopped {
            let outcome = self.wait(&profile, &room, &notify);
            lock(&self.0).waiting = None;
            match outcome {
                Ok(stream) => {
                    delay = 1;
                    accept(stream);
                }
                Err(error) => {
                    let status = match error.kind() {
                        io::ErrorKind::PermissionDenied => RelayStatus::Denied,
                        io::ErrorKind::ResourceBusy => RelayStatus::Busy,
                        _ => RelayStatus::Offline,
                    };
                    self.set(status, &notify);
                    if status == RelayStatus::Denied || lock(&self.0).stopped {
                        return;
                    }
                    thread::park_timeout(Duration::from_secs(delay));
                    delay = (delay * 2).min(15);
                }
            }
        }
    }
}
