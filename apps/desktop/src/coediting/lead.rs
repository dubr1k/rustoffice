//! Ведущий: впускает участников, ведёт общий порядок и рассылает его.

use std::sync::mpsc::{Receiver, channel};

use egui::Context;
use ro_coediting::{Arrived, FromGuest, FromHost, Hello, Host, PeerId, Refusal};
use ro_coediting::{RelayProfile, RelayStatus, Resume, Right, Welcome};
use ro_documents::{BatchParcel, OpenDocument};
use ro_session::{DocumentId, JointError, Lane};

use super::PROGRAM;
use super::conflicts::Conflicts;
use super::roster::{PAUSE, Roster, tidy};
use super::spare::Spare;

/// Сколько человек могут ждать решения. Остальным сразу отказывает программа.
const MAX_WAITING: usize = 20;
/// Сколько записей уходит участнику за кадр. Окно не должно замирать, пока
/// новый участник догоняет остальных.
const PORTION: usize = 500;
/// Сколько правок участников принимается за кадр.
const MAX_ARRIVALS: usize = 200;

/// Что случилось у ведущего за кадр.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeadNews {
    /// Участник просит впустить его.
    Knock(String),
    Joined(String),
    Left(String),
    /// Правка участника сбила программу. Документ собран заново.
    Recovered(String),
    /// Документ повреждён, и собрать его заново не удалось.
    Damaged,
}

enum Heard {
    Hello(PeerId, Right, Hello),
    Batch(PeerId, Option<Box<BatchParcel>>),
    Cursor(PeerId, u64, Option<Vec<u8>>),
    Bye(PeerId),
    Gone(PeerId),
}

pub struct Person {
    pub name: String,
    pub right: Right,
    /// Ведущий решил, что участнику можно войти.
    pub is_admitted: bool,
    pub lane: Lane,
    token: [u8; 16],
    /// Живое соединение.
    peer: Option<PeerId>,
    /// Сколько общих записей уже отправлено.
    sent: u64,
    /// Номер последнего движения, о котором участник знает.
    told: u64,
}

impl Person {
    pub fn is_online(&self) -> bool {
        self.peer.is_some()
    }
}

pub struct Lead {
    host: Host,
    heard: Receiver<Heard>,
    /// Документ, с которого начинает каждый участник.
    start: Vec<u8>,
    document: DocumentId,
    pub people: Vec<Person>,
    next_lane: u32,
    spare: Spare,
    pub roster: Roster,
    /// Список участников изменился, остальные ещё не знают.
    is_roster_new: bool,
    /// Движения: чьё место и номер. Сами места хранит документ.
    moves: Vec<(Lane, u64)>,
    last_move: u64,
    /// Место ведущего, о котором уже сказано.
    own_place: Option<Vec<u8>>,
    next_tell: f64,
    pub conflicts: Conflicts,
}

/// Соединение открыли заранее, документ подключают, когда он готов.
pub struct Door {
    host: Host,
    heard: Receiver<Heard>,
}

impl Door {
    pub fn open(
        ctx: &Context,
        profile: RelayProfile,
        kind: ro_documents::DocumentKind,
    ) -> std::io::Result<Self> {
        let (sender, heard) = channel();
        let ctx = ctx.clone();
        let host = Host::open(profile, move |arrived| {
            let message = match arrived {
                // Состояние читаем у Host в момент показа окна.
                Arrived::Relay(_) => return ctx.request_repaint(),
                Arrived::Message(peer, right, FromGuest::Hello(hello)) => {
                    Heard::Hello(peer, right, hello)
                }
                Arrived::Message(peer, _, FromGuest::Batch(bytes)) => {
                    let parcel = BatchParcel::read(kind, &bytes);
                    Heard::Batch(peer, parcel.map(Box::new))
                }
                Arrived::Message(peer, _, FromGuest::Cursor { base, place }) => {
                    Heard::Cursor(peer, base, place)
                }
                Arrived::Message(peer, _, FromGuest::Bye) => Heard::Bye(peer),
                Arrived::Gone(peer) => Heard::Gone(peer),
            };
            if sender.send(message).is_ok() {
                ctx.request_repaint();
            }
        })?;
        Ok(Self { host, heard })
    }

    pub fn status(&self) -> RelayStatus {
        self.host.status()
    }
}

impl Lead {
    pub fn new(door: Door, name: &str, start: Vec<u8>, document: &mut OpenDocument) -> Self {
        document.lead();
        let mut roster = Roster::default();
        roster.set(Lane::HOST, &tidy(name), true);
        Self {
            host: door.host,
            heard: door.heard,
            start,
            document: document.id(),
            people: Vec::new(),
            next_lane: 1,
            spare: Spare::of(document),
            roster,
            is_roster_new: false,
            moves: Vec::new(),
            last_move: 0,
            own_place: None,
            next_tell: 0.0,
            conflicts: Conflicts::default(),
        }
    }

    pub fn endpoint(&self) -> &str {
        self.host.endpoint()
    }

    pub fn status(&self) -> RelayStatus {
        self.host.status()
    }

    pub fn code(&self, right: Right) -> Option<String> {
        (self.status() == RelayStatus::Ready).then(|| self.host.invite(right).code())
    }

    /// Тот ли это документ, который открыли участникам. Возвращённая версия
    /// и перечитанный файл — уже другой.
    pub fn fits(&self, document: &mut OpenDocument) -> bool {
        self.document == document.id() && document.is_joint()
    }

    pub fn waiting(&self) -> impl Iterator<Item = &Person> {
        self.people.iter().filter(|own| !own.is_admitted)
    }

    fn refuse(&self, peer: PeerId, reason: Refusal) {
        self.host.send(peer, &FromHost::Refused(reason));
        self.host.dismiss(peer);
    }

    /// Один кадр: принимает правки участников и рассылает общий порядок.
    pub fn tend(&mut self, ctx: &Context, document: &mut OpenDocument) -> Vec<LeadNews> {
        let mut news = Vec::new();
        self.spare.keep(ctx, document);
        for count in 0.. {
            if count == MAX_ARRIVALS {
                ctx.request_repaint();
                break;
            }
            let Ok(heard) = self.heard.try_recv() else {
                break;
            };
            match heard {
                Heard::Hello(peer, right, hello) => {
                    self.meet(peer, right, hello, document.seen(), &mut news);
                }
                Heard::Cursor(peer, base, place) => {
                    let known = self.find(peer).map(|index| &self.people[index]);
                    if let Some(own) = known.filter(|own| own.is_admitted) {
                        let lane = own.lane;
                        document.place_guest(lane, base, place.as_deref());
                        self.roster.moved(lane, ctx.input(|input| input.time));
                        self.note_move(lane);
                    }
                }
                Heard::Batch(peer, parcel) => self.take(peer, parcel, document, &mut news),
                Heard::Bye(peer) => {
                    if let Some(index) = self.find(peer) {
                        let own = self.people.remove(index);
                        if own.is_admitted {
                            news.push(LeadNews::Left(own.name));
                        }
                    }
                }
                Heard::Gone(peer) => {
                    if let Some(index) = self.find(peer) {
                        self.people[index].peer = None;
                        // Кого не впустили, тот попросится заново.
                        if !self.people[index].is_admitted {
                            self.people.remove(index);
                        }
                    }
                }
            }
        }
        self.broadcast(ctx, document);
        self.call_roll(document);
        self.tell(ctx, document);
        news
    }

    /// Сверяет список участников с соединениями. Кто пропал, того не видно.
    fn call_roll(&mut self, document: &mut OpenDocument) {
        let people = self.people.iter().filter(|own| own.is_admitted);
        let online = people.map(|own| (own.lane, own.name.clone(), own.is_online()));
        let online: Vec<_> = online.collect();
        for (lane, name, is_here) in &online {
            self.is_roster_new |= self.roster.set(*lane, name, *is_here);
        }
        let here = self.roster.here();
        let gone = here.map(|(lane, name)| (lane, name.to_owned()));
        let gone: Vec<_> = gone
            .filter(|(lane, _)| *lane != Lane::HOST)
            .filter(|(lane, _)| !online.iter().any(|own| own.0 == *lane))
            .collect();
        for (lane, name) in &gone {
            self.is_roster_new |= self.roster.set(*lane, name, false);
        }
        let away = online.iter().filter(|own| !own.2).map(|own| own.0);
        for lane in away.chain(gone.into_iter().map(|own| own.0)) {
            if self.moves.iter().any(|own| own.0 == lane) && document.guest_place(lane).is_some() {
                document.place_guest(lane, 0, None);
                self.note_move(lane);
            }
        }
        if !std::mem::take(&mut self.is_roster_new) {
            return;
        }
        let list = FromHost::People(self.roster.list());
        for own in self.people.iter().filter(|own| own.is_admitted) {
            if let Some(peer) = own.peer {
                self.host.send(peer, &list);
            }
        }
    }

    fn note_move(&mut self, lane: Lane) {
        self.last_move += 1;
        self.moves.retain(|own| own.0 != lane);
        self.moves.push((lane, self.last_move));
    }

    /// Рассылает места: своё и тех, кто двигался. Место относится к
    /// последней записи, поэтому догоняющие узнают его позже.
    fn tell(&mut self, ctx: &Context, document: &mut OpenDocument) {
        let own_place = document.cursor().and_then(|own| own.place);
        let is_moved =
            own_place != self.own_place || own_place.is_some() && !document.is_place_known();
        let is_behind =
            |own: &Person| own.is_admitted && own.peer.is_some() && own.told < self.last_move;
        if !is_moved && !self.people.iter().any(is_behind) {
            return;
        }
        let now = ctx.input(|input| input.time);
        // Часы другого окна могли уйти вперёд: вкладку переносят.
        let wait = (self.next_tell - now).min(PAUSE);
        if wait > 0.0 {
            return ctx.request_repaint_after_secs(wait as f32);
        }
        self.next_tell = now + PAUSE;
        if is_moved {
            self.own_place = own_place;
            document.tell_place();
            self.note_move(Lane::HOST);
        }
        let last = document.seen();
        for own in &mut self.people {
            let Some(peer) = own.peer.filter(|_| own.is_admitted && own.sent == last) else {
                continue;
            };
            for (lane, number) in &self.moves {
                if *number <= own.told || *lane == own.lane {
                    continue;
                }
                let place = match *lane == Lane::HOST {
                    true => self.own_place.clone(),
                    false => document.guest_place(*lane),
                };
                let lane = lane.number();
                self.host.send(peer, &FromHost::Cursor { lane, place });
            }
            own.told = self.last_move;
        }
    }

    fn find(&self, peer: PeerId) -> Option<usize> {
        self.people.iter().position(|own| own.peer == Some(peer))
    }

    fn meet(
        &mut self,
        peer: PeerId,
        right: Right,
        hello: Hello,
        last: u64,
        news: &mut Vec<LeadNews>,
    ) {
        if hello.program != PROGRAM {
            return self.refuse(peer, Refusal::Version(PROGRAM.to_owned()));
        }
        if let Some(resume) = &hello.resume {
            let known = |own: &Person| own.is_admitted && own.token == resume.token;
            return match self.people.iter().position(known) {
                Some(index) => self.resume(index, peer, resume, last),
                // Ведущий его уже отключил.
                None => self.refuse(peer, Refusal::Removed),
            };
        }
        if self.waiting().count() >= MAX_WAITING {
            return self.refuse(peer, Refusal::Full);
        }
        let name = tidy(&hello.name);
        news.push(LeadNews::Knock(name.clone()));
        self.host.send(peer, &FromHost::Waiting);
        self.people.push(Person {
            name,
            right,
            is_admitted: false,
            lane: Lane::HOST,
            token: [0; 16],
            peer: Some(peer),
            sent: 0,
            told: 0,
        });
    }

    /// Участник вернулся после обрыва. Старое соединение ещё может считаться
    /// живым: об обрыве узнают не сразу.
    fn resume(&mut self, index: usize, peer: PeerId, resume: &Resume, last: u64) {
        if let Some(old) = self.people[index].peer.replace(peer) {
            self.host.dismiss(old);
        }
        let start = match resume.seen {
            Some(seen) => {
                self.people[index].sent = seen;
                None
            }
            None => {
                // Правки новой копии нумеруются заново. На прежнем месте
                // первую из них приняли бы за повтор.
                let Some(lane) = self.new_lane() else {
                    self.people[index].peer = None;
                    return self.refuse(peer, Refusal::Full);
                };
                self.people[index].lane = lane;
                self.people[index].sent = 0;
                Some(self.start.clone())
            }
        };
        self.welcome(index, start, last);
    }

    fn new_lane(&mut self) -> Option<Lane> {
        let lane = Lane::new(self.next_lane).filter(|_| self.next_lane <= Lane::LAST)?;
        self.next_lane += 1;
        Some(lane)
    }

    fn welcome(&mut self, index: usize, start: Option<Vec<u8>>, last: u64) {
        let own = &mut self.people[index];
        // Места и список он узнаёт заново.
        own.told = 0;
        self.is_roster_new = true;
        let welcome = Welcome {
            lane: own.lane.number(),
            token: own.token,
            right: own.right,
            last,
            start,
        };
        if let Some(peer) = own.peer
            && !self.host.send(peer, &FromHost::Welcome(welcome))
        {
            self.people[index].peer = None;
        }
    }

    /// Впускает участника с таким правом.
    pub fn admit(&mut self, index: usize, right: Right, last: u64) -> Option<LeadNews> {
        let own = self.people.get(index).filter(|own| !own.is_admitted)?;
        let peer = own.peer?;
        let mut token = [0; 16];
        let lane = match getrandom::fill(&mut token) {
            Ok(()) => self.new_lane(),
            Err(_) => None,
        };
        let Some(lane) = lane else {
            self.people.remove(index);
            self.refuse(peer, Refusal::Full);
            return None;
        };
        let own = &mut self.people[index];
        (own.lane, own.token, own.right) = (lane, token, right);
        own.is_admitted = true;
        let name = own.name.clone();
        self.welcome(index, Some(self.start.clone()), last);
        Some(LeadNews::Joined(name))
    }

    /// Отказывает тому, кто просится, или отключает участника.
    pub fn remove(&mut self, index: usize) {
        if index >= self.people.len() {
            return;
        }
        let own = self.people.remove(index);
        let reason = match own.is_admitted {
            true => Refusal::Removed,
            false => Refusal::Declined,
        };
        if let Some(peer) = own.peer {
            self.refuse(peer, reason);
        }
    }

    pub fn set_right(&mut self, index: usize, right: Right) {
        let Some(own) = self.people.get_mut(index) else {
            return;
        };
        own.right = right;
        if let Some(peer) = own.peer.filter(|_| own.is_admitted) {
            self.host.send(peer, &FromHost::Right(right));
        }
    }

    fn take(
        &mut self,
        peer: PeerId,
        parcel: Option<Box<BatchParcel>>,
        document: &mut OpenDocument,
        news: &mut Vec<LeadNews>,
    ) {
        let Some(index) = self.find(peer) else { return };
        let own = &self.people[index];
        // Право проверяет ведущий: программа участника могла его не знать.
        if !own.is_admitted || own.right != Right::Edit {
            self.host.send(peer, &FromHost::Right(own.right));
            return;
        }
        let (lane, name) = (own.lane, own.name.clone());
        let outcome = parcel.map(|parcel| document.accept(lane, *parcel));
        let reason = match outcome.unwrap_or(Err(JointError::Diverged)) {
            Ok(arrival) => {
                for clash in &arrival.clashes {
                    let address = clash
                        .replacement
                        .and_then(|id| document.replacement_address(id));
                    self.conflicts.add(clash, Some(name.clone()), address);
                }
                return;
            }
            Err(JointError::Forgotten | JointError::Gap) => Refusal::Forgotten,
            Err(JointError::Crashed) => {
                news.push(match document.recover(self.spare.document.clone()) {
                    Ok(()) => LeadNews::Recovered(name),
                    Err(_) => LeadNews::Damaged,
                });
                Refusal::Broken
            }
            Err(_) => Refusal::Broken,
        };
        self.people.remove(index);
        self.refuse(peer, reason);
    }

    /// Каждый участник получает записи, которых у него ещё нет.
    fn broadcast(&mut self, ctx: &Context, document: &mut OpenDocument) {
        let last = document.seen();
        let online = |own: &&mut Person| own.is_admitted && own.peer.is_some() && own.sent < last;
        let behind = self.people.iter_mut().filter(online).map(|own| own.sent);
        let Some(from) = behind.min() else { return };
        let records = document.records_after(from, PORTION);
        let mut forgotten = Vec::new();
        for (index, own) in self.people.iter_mut().enumerate() {
            let Some(peer) = own.peer.filter(|_| own.is_admitted && own.sent < last) else {
                continue;
            };
            let Some(records) = &records else {
                // Догнать уже не удастся только самым отставшим.
                if own.sent == from {
                    forgotten.push((index, peer));
                }
                continue;
            };
            let skip = usize::try_from(own.sent - from).unwrap_or(usize::MAX);
            for record in records.iter().skip(skip) {
                if !self.host.send(peer, &FromHost::Record(record.clone())) {
                    own.peer = None;
                    break;
                }
                own.sent += 1;
            }
        }
        for (index, peer) in forgotten.into_iter().rev() {
            self.people.remove(index);
            self.refuse(peer, Refusal::Forgotten);
        }
        if self.people.iter_mut().any(|own| online(&own)) {
            ctx.request_repaint();
        }
    }
}

impl Drop for Lead {
    fn drop(&mut self) {
        for own in &self.people {
            if let Some(peer) = own.peer {
                self.host.send(peer, &FromHost::Refused(Refusal::Ended));
            }
        }
    }
}

#[cfg(test)]
mod tests;
