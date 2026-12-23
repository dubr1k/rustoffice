//! Канал для внешних агентов, один на всю программу.
//!
//! Порт открыт, только пока хотя бы одна вкладка доступна агентам.

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::Context;
use ro_agent_access::contract::{Decision, ProposeResult};
use ro_agent_access::window::{
    Ask, GREETING, MAX_MESSAGE, MEETING, PATIENCE, RECORD, answer, closed_tab,
};
use ro_agent_access::{Failure, Response};
use ro_channel::{Door, Peer};
use ro_commands::ErrorCode;
use ro_i18n::Phrase;
use ro_shell::TabId;
use ro_storage::Fingerprint;

/// Сколько решений помнить для повторных запросов.
const MAX_KNOWN: usize = 200;

/// Место для ответа на один запрос.
pub(crate) struct Caller(Sender<Vec<u8>>);

impl Caller {
    /// Агент мог уже уйти, тогда ответ никому не нужен.
    pub fn answer(&self, outcome: Result<Response, Failure>) {
        let _ = self.0.send(answer(outcome));
    }
}

/// Запрос агента, который ждёт ответа окна.
pub(crate) struct Incoming {
    pub ask: Ask,
    pub caller: Caller,
}

struct Channel {
    door: Door,
    file: PathBuf,
    asks: Receiver<Incoming>,
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.door.record().withdraw(&self.file);
    }
}

/// Предложение и его судьба.
struct Known {
    tab: TabId,
    key: String,
    mark: Fingerprint,
    result: ProposeResult,
}

#[derive(Default)]
pub(crate) struct Link {
    channel: Option<Channel>,
    known: VecDeque<Known>,
    /// Отличает ревизии этого запуска от прошлых.
    launch: Option<[u8; 16]>,
}

impl Link {
    /// Открывает или закрывает канал. Ошибку возвращает один раз: вызывающий
    /// закрывает доступ, и повторной попытки в следующем кадре не будет.
    pub fn keep(&mut self, ctx: &Context, folder: &Path, is_needed: bool) -> io::Result<()> {
        if !is_needed {
            self.channel = None;
        } else if self.channel.is_none() {
            self.launch = Some(ro_channel::random()?);
            self.channel = Some(Channel::open(ctx, folder)?);
        }
        Ok(())
    }

    pub fn launch(&self) -> [u8; 16] {
        self.launch.unwrap_or_default()
    }

    pub fn arrived(&self) -> Vec<Incoming> {
        let channel = self.channel.as_ref();
        channel.map_or_else(Vec::new, |channel| channel.asks.try_iter().collect())
    }

    /// Что стало с предложением, если окно его уже видело.
    pub fn known(
        &self,
        tab: TabId,
        key: &str,
        mark: Fingerprint,
    ) -> Option<Result<ProposeResult, Failure>> {
        let mut known = self.known.iter();
        let found = known.find(|known| known.tab == tab && known.key == key)?;
        Some(match found.mark == mark {
            true => Ok(found.result.clone()),
            false => Err(Failure::new(
                ErrorCode::Conflict,
                &Phrase::new(
                    "этот key уже относится к другому предложению, возьмите новый",
                    "this key already belongs to another suggestion, use a new one",
                ),
            )),
        })
    }

    pub fn remember(&mut self, tab: TabId, key: String, mark: Fingerprint, result: ProposeResult) {
        self.known.push_back(Known {
            tab,
            key,
            mark,
            result,
        });
        if self.known.len() > MAX_KNOWN {
            self.known.pop_front();
        }
    }

    pub fn decide(&mut self, tab: TabId, key: &str, decision: Decision) {
        let mut known = self.known.iter_mut();
        if let Some(found) = known.find(|known| known.tab == tab && known.key == key) {
            found.result.decision = decision;
        }
    }
}

impl Channel {
    fn open(ctx: &Context, folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let (sender, asks) = channel();
        let ctx = ctx.clone();
        let door = Door::open(GREETING, MEETING, move |peer| {
            let _ = serve(peer, &sender, &ctx);
        })?;
        let file = folder.join(RECORD);
        door.record().replace(&file)?;
        Ok(Self { door, file, asks })
    }
}

/// Передаёт запрос окну и ждёт ответа в потоке соединения.
fn serve(mut peer: Peer, sender: &Sender<Incoming>, ctx: &Context) -> io::Result<()> {
    peer.allow(PATIENCE)?;
    let bytes = peer.receive(MAX_MESSAGE)?;
    let ask = Ask::read(&bytes).ok_or_else(|| io::Error::other("запрос не разобран"))?;
    let (reply, answered) = channel();
    let incoming = Incoming {
        ask,
        caller: Caller(reply),
    };
    let bytes = match sender.send(incoming) {
        Ok(()) => {
            ctx.request_repaint();
            answered.recv_timeout(PATIENCE).map_err(io::Error::other)?
        }
        // Доступ закрыли, пока запрос был в пути.
        Err(_) => answer(Err(closed_tab())),
    };
    peer.allow(PATIENCE)?;
    peer.send(&bytes)
}
