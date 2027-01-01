//! Участник: получает документ ведущего, его записи и отправляет свои правки.

use std::sync::mpsc::{Receiver, channel};

use egui::Context;
use ro_coediting::{FromGuest, FromHost, Guest, Heard as Net, Invite, Refusal, Resume, Right};
use ro_documents::{DocumentKind, OpenDocument, RecordParcel};
use ro_session::{Clash, DocumentId, Lane};

use super::PROGRAM;
use super::conflicts::Conflicts;
use super::roster::{PAUSE, Roster, tidy};
use super::spare::Spare;

/// Сколько записей применяется за кадр.
const MAX_RECORDS: usize = 200;

/// На чём остановилась связь.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// Ищем ведущего. Число — через сколько секунд следующая попытка.
    Calling(Option<u64>),
    /// Ведущий решает.
    Waiting,
    /// Документ пришёл и открывается.
    Opening,
    Live,
}

/// Что случилось у участника за кадр.
pub enum FollowNews {
    /// Пришёл документ. Его читают в фоне.
    Document(Vec<u8>),
    /// Своя правка не сошлась с чужой.
    Clashed(Clash),
    Right(Right),
    /// Участник вернулся, и столько его правок не сошлось с чужими.
    Returned(usize),
    /// Копия разошлась с общей, ведущий пришлёт её заново.
    Diverged,
    /// Совместная работа закончилась.
    Ended(Refusal),
}

pub struct Follow {
    pub number: u64,
    guest: Guest,
    heard: Receiver<Net>,
    pub stage: Stage,
    pub right: Right,
    lane: Lane,
    token: [u8; 16],
    document: Option<DocumentId>,
    kind: Option<DocumentKind>,
    /// Целая копия на случай сбоя.
    spare: Option<Spare>,
    pub roster: Roster,
    pub conflicts: Conflicts,
    catching: Option<Catching>,
    /// Место, о котором уже сказано.
    told: Option<Option<Vec<u8>>>,
    next_tell: f64,
}

/// Участник вернулся с правками, сделанными без связи, и догоняет остальных.
struct Catching {
    /// Последняя запись, которую он пропустил.
    last: u64,
    before: Box<OpenDocument>,
    clashes: usize,
}

impl Follow {
    pub fn call(ctx: &Context, number: u64, invite: Invite, name: &str) -> std::io::Result<Self> {
        let (sender, heard) = channel();
        let ctx = ctx.clone();
        let guest = Guest::open(invite, PROGRAM, name, move |message| {
            if sender.send(message).is_ok() {
                ctx.request_repaint();
            }
        })?;
        Ok(Self {
            number,
            guest,
            heard,
            stage: Stage::Calling(None),
            right: Right::Read,
            lane: Lane::HOST,
            token: [0; 16],
            document: None,
            kind: None,
            spare: None,
            roster: Roster::default(),
            conflicts: Conflicts::default(),
            catching: None,
            told: None,
            next_tell: 0.0,
        })
    }

    /// Документ прочитан: дальше в него идут записи ведущего.
    pub fn attach(&mut self, document: &mut OpenDocument) {
        document.join(self.lane, 0);
        self.document = Some(document.id());
        self.kind = Some(document.kind());
        self.spare = Some(Spare::of(document));
        self.stage = Stage::Live;
        self.catching = None;
        self.told = None;
        self.remember(Some(0));
    }

    pub fn fits(&self, document: &mut OpenDocument) -> bool {
        self.document == Some(document.id()) && document.is_joint()
    }

    pub fn hurry(&self) {
        self.guest.hurry();
    }

    fn remember(&self, seen: Option<u64>) {
        self.guest.remember(Resume {
            token: self.token,
            seen,
        });
    }

    /// Просит документ заново: соединение начинается сначала.
    fn start_over(&mut self) {
        self.remember(None);
        self.document = None;
        self.stage = Stage::Calling(None);
        self.guest.reconnect();
    }

    /// Один кадр. Пока документа нет, записи ждут в очереди.
    pub fn tend(
        &mut self,
        ctx: &Context,
        mut document: Option<&mut OpenDocument>,
    ) -> Vec<FollowNews> {
        let mut news = Vec::new();
        let mut count = 0;
        while self.stage != Stage::Opening {
            if count == MAX_RECORDS {
                ctx.request_repaint();
                break;
            }
            count += 1;
            let Ok(heard) = self.heard.try_recv() else {
                break;
            };
            match heard {
                Net::Lost(pause) => self.stage = Stage::Calling(Some(pause)),
                Net::Refused(refusal) => {
                    news.push(FollowNews::Ended(refusal));
                    return news;
                }
                Net::Message(message) => {
                    let now = ctx.input(|input| input.time);
                    self.hear(message, now, document.as_deref_mut(), &mut news);
                }
            }
        }
        if let Some(document) = document {
            if let Some(spare) = &mut self.spare {
                spare.keep(ctx, document);
            }
            if self.stage == Stage::Live {
                self.send_own(document);
                self.tell(ctx, document);
            }
        }
        news
    }

    fn hear(
        &mut self,
        message: FromHost,
        now: f64,
        document: Option<&mut OpenDocument>,
        news: &mut Vec<FollowNews>,
    ) {
        match message {
            FromHost::Waiting => self.stage = Stage::Waiting,
            FromHost::Welcome(welcome) => {
                let Some(lane) = Lane::new(welcome.lane) else {
                    return news.push(FollowNews::Ended(Refusal::Broken));
                };
                (self.lane, self.token) = (lane, welcome.token);
                if self.right != welcome.right {
                    self.right = welcome.right;
                    news.push(FollowNews::Right(self.right));
                }
                match welcome.start {
                    Some(start) => {
                        self.document = None;
                        self.stage = Stage::Opening;
                        self.remember(None);
                        news.push(FollowNews::Document(start));
                    }
                    None => {
                        self.stage = Stage::Live;
                        self.told = None;
                        let Some(document) = document else { return };
                        // Право могли отозвать во время разрыва. Для правки,
                        // набранной без связи, ещё нет отправленного пакета и
                        // отказа ведущего не будет. Окно сохранит её отдельно
                        // при получении новой копии, как при отзыве в сети.
                        if self.right == Right::Read && document.has_pending() {
                            self.start_over();
                            return news.push(FollowNews::Diverged);
                        }
                        if document.has_pending() && document.seen() < welcome.last {
                            self.catching = Some(Catching {
                                last: welcome.last,
                                before: Box::new(document.clone()),
                                clashes: 0,
                            });
                        }
                        // Ведущий мог не получить правку до обрыва. Повтор он
                        // узнает по номеру.
                        if let Some(batch) = document.sent_batch() {
                            self.guest.send(&FromGuest::Batch(batch));
                        }
                    }
                }
            }
            FromHost::Record(bytes) => {
                // Записи до нового документа относятся к прежней копии.
                let (Some(document), Some(kind)) = (document, self.kind) else {
                    return;
                };
                if self.document.is_none() {
                    return;
                }
                let parcel = RecordParcel::read(kind, &bytes);
                match parcel.map(|parcel| document.receive(&parcel)) {
                    Some(Ok(arrival)) => {
                        let seen = document.seen();
                        self.remember(Some(seen));
                        for clash in arrival.clashes {
                            self.conflicts.add(&clash, None, None);
                            match &mut self.catching {
                                Some(own) => own.clashes += 1,
                                None => news.push(FollowNews::Clashed(clash)),
                            }
                        }
                        if let Some(own) = self.catching.take_if(|own| own.last <= seen)
                            && own.clashes > 0
                        {
                            self.conflicts.own_version = Some(own.before);
                            news.push(FollowNews::Returned(own.clashes));
                        }
                    }
                    outcome => {
                        // Правка могла примениться наполовину.
                        if outcome.is_some()
                            && let Some(spare) = self.spare.take()
                        {
                            document.restore(spare.document);
                        }
                        self.start_over();
                        news.push(FollowNews::Diverged);
                    }
                }
            }
            FromHost::Right(right) => {
                if self.right != right {
                    self.right = right;
                    news.push(FollowNews::Right(right));
                }
                // Эти правки ведущий уже не примет, а копия с ними не
                // совпадает с общей.
                if right == Right::Read && document.is_some_and(OpenDocument::has_pending) {
                    self.start_over();
                    news.push(FollowNews::Diverged);
                }
            }
            FromHost::People(list) => {
                for own in list {
                    if let Some(lane) = Lane::new(own.lane) {
                        self.roster.set(lane, &tidy(&own.name), own.is_here);
                    }
                }
            }
            FromHost::Cursor { lane, place } => {
                if let (Some(document), Some(lane)) = (document, Lane::new(lane))
                    && self.document.is_some()
                {
                    let seen = document.seen();
                    document.place_guest(lane, seen, place.as_deref());
                    self.roster.moved(lane, now);
                }
            }
            FromHost::Refused(refusal) => news.push(FollowNews::Ended(refusal)),
        }
    }

    /// Сообщает ведущему, где стоит курсор.
    fn tell(&mut self, ctx: &Context, document: &mut OpenDocument) {
        // Пока есть неотправленные правки, место подождёт.
        let Some(own) = document.cursor() else { return };
        let is_known = own.place.is_none() || document.is_place_known();
        if self.told.as_ref() == Some(&own.place) && is_known {
            return;
        }
        let now = ctx.input(|input| input.time);
        let wait = (self.next_tell - now).min(PAUSE);
        if wait > 0.0 {
            return ctx.request_repaint_after_secs(wait as f32);
        }
        self.next_tell = now + PAUSE;
        let place = own.place.clone();
        let message = FromGuest::Cursor {
            base: own.base,
            place,
        };
        if self.guest.send(&message) {
            self.told = Some(own.place);
            document.tell_place();
        }
    }

    pub fn lane(&self) -> Lane {
        self.lane
    }

    fn send_own(&mut self, document: &mut OpenDocument) {
        if self.right == Right::Edit
            && self.document.is_some()
            && let Some(batch) = document.next_batch()
        {
            // Без связи правка останется отправленной и уйдёт повторно.
            self.guest.send(&FromGuest::Batch(batch));
        }
    }
}
