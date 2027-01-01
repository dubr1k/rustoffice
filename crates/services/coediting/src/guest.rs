//! Сторона участника: соединение, которое восстанавливается само.

use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use crate::frame::{pack, unpack};
use crate::host::{MEETING, SILENCE, STACK, deliver, lock};
use crate::line::{Reader, Writer};
use crate::{FromGuest, FromHost, Hello, Invite, Refusal, Resume, secure};

/// Документ целиком и самая большая правка.
const MAX_MESSAGE: usize = 512 * 1024 * 1024;
/// Паузы между попытками, секунд. Последняя повторяется.
const PAUSES: [u64; 6] = [1, 2, 4, 8, 15, 30];

/// Что слышно от ведущего.
#[derive(Debug)]
pub enum Heard {
    Message(FromHost),
    /// Связи нет, следующая попытка через столько секунд.
    Lost(u64),
    /// Ведущий отказал, попыток больше не будет.
    Refused(Refusal),
}

#[derive(Default)]
struct State {
    is_stopped: bool,
    /// Следующая попытка начинается без паузы.
    is_hurried: bool,
    resume: Option<Resume>,
    /// Очередь живого соединения.
    queue: Option<Sender<Vec<u8>>>,
    stream: Option<TcpStream>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    woken: Condvar,
}

/// Связь с ведущим. Рвётся вместе со значением.
pub struct Guest {
    shared: Arc<Shared>,
}

impl Guest {
    /// Соединяется в своём потоке, в нём же вызывается `notify`.
    pub fn open(
        invite: Invite,
        program: &str,
        name: &str,
        notify: impl Fn(Heard) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let call = Call {
            invite,
            program: program.to_owned(),
            name: name.chars().take(crate::MAX_NAME).collect(),
            shared: Arc::clone(&shared),
            notify,
        };
        thread::Builder::new()
            .name("rustoffice-guest".into())
            .stack_size(STACK)
            .spawn(move || call.keep())?;
        Ok(Self { shared })
    }

    /// Ставит сообщение в очередь. `false` — связи сейчас нет.
    pub fn send(&self, message: &FromGuest) -> bool {
        let state = lock(&self.shared.state);
        let queue = state.queue.as_ref();
        queue.is_some_and(|queue| pack(message).is_some_and(|bytes| queue.send(bytes).is_ok()))
    }

    /// Что сказать ведущему после обрыва.
    pub fn remember(&self, resume: Resume) {
        lock(&self.shared.state).resume = Some(resume);
    }

    /// Рвёт соединение и сразу начинает новое.
    pub fn reconnect(&self) {
        let mut state = lock(&self.shared.state);
        state.queue = None;
        state.is_hurried = true;
        if let Some(stream) = state.stream.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.shared.woken.notify_all();
    }

    /// Пробует соединиться, не дожидаясь конца паузы.
    pub fn hurry(&self) {
        lock(&self.shared.state).is_hurried = true;
        self.shared.woken.notify_all();
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.send(&FromGuest::Bye);
        let mut state = lock(&self.shared.state);
        state.is_stopped = true;
        // До приветствия очереди ещё нет. Прерываем ожидание ответа Relay.
        if state.queue.is_none()
            && let Some(stream) = state.stream.take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        // Очередь закрывается: поток отправит остаток и закроет соединение.
        state.queue = None;
        self.shared.woken.notify_all();
    }
}

struct Call<F> {
    invite: Invite,
    program: String,
    name: String,
    shared: Arc<Shared>,
    notify: F,
}

impl<F: Fn(Heard)> Call<F> {
    fn keep(&self) {
        let mut attempt = 0;
        loop {
            let outcome = self.talk(&mut attempt);
            {
                let mut state = lock(&self.shared.state);
                state.queue = None;
                if let Some(stream) = state.stream.take()
                    && !state.is_stopped
                {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                if state.is_stopped {
                    return;
                }
            }
            if let Ok(refusal) = outcome {
                return (self.notify)(Heard::Refused(refusal));
            }
            let pause = PAUSES[attempt.min(PAUSES.len() - 1)];
            attempt += 1;
            (self.notify)(Heard::Lost(pause));
            let (mut state, _) = self
                .shared
                .woken
                .wait_timeout_while(
                    lock(&self.shared.state),
                    Duration::from_secs(pause),
                    |state| !state.is_stopped && !state.is_hurried,
                )
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.is_hurried = false;
            if state.is_stopped {
                return;
            }
        }
    }

    /// Одно соединение от знакомства до обрыва. `Ok` — ведущий отказал.
    fn talk(&self, attempt: &mut usize) -> io::Result<Refusal> {
        let mut stream = ro_relay::join(&self.invite.relay, &self.invite.room, |socket| {
            let mut state = lock(&self.shared.state);
            if state.is_stopped {
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.stream = Some(socket);
            Ok(())
        })?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(MEETING))?;
        stream.set_write_timeout(Some(SILENCE))?;
        let noise = secure::call(&self.invite, &mut stream)?;
        stream.set_read_timeout(Some(SILENCE))?;
        let mut writer = Writer::new(stream.try_clone()?, Arc::clone(&noise));
        let mut reader = Reader::new(stream.try_clone()?, noise);
        let (queue, messages) = channel();
        let resume = {
            let mut state = lock(&self.shared.state);
            if state.is_stopped {
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.queue = Some(queue);
            state.is_hurried = false;
            state.resume.clone()
        };
        let hello = FromGuest::Hello(Hello {
            program: self.program.clone(),
            name: self.name.clone(),
            resume,
        });
        let hello = pack(&hello).ok_or_else(|| io::Error::other("приветствие не записано"))?;
        writer.send(&hello)?;
        thread::Builder::new()
            .name("rustoffice-guest-out".into())
            .spawn(move || {
                let _ = deliver(writer, &messages, &AtomicUsize::new(0));
                let _ = stream.shutdown(Shutdown::Both);
            })?;
        loop {
            let bytes = reader.receive(MAX_MESSAGE)?;
            if bytes.is_empty() {
                continue;
            }
            let message: Option<FromHost> = unpack(&bytes);
            match message.ok_or_else(|| io::Error::other("сообщение не разобрано"))?
            {
                FromHost::Refused(refusal) => return Ok(refusal),
                message => {
                    if matches!(message, FromHost::Welcome(_)) {
                        *attempt = 0;
                    }
                    (self.notify)(Heard::Message(message));
                }
            }
        }
    }
}
