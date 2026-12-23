//! Примечания и ответы на них.

use ro_codecs::Moment;
use ro_comments::{CommentId, Remark, Signature, Thread};

use crate::file::{File, Message};
use crate::ids;
use crate::text::author;

/// Начало 2001 года в секундах от 1970.
const START: i64 = 978_307_200;
const MAX_REPLIES: usize = 1_000;

/// Время в записи ISO из секунд от начала 2001 года.
pub fn date(seconds: i64) -> String {
    Moment(START.saturating_add(seconds)).to_iso()
}

/// Автор, время и текст одного примечания.
pub fn read(file: &File, own: Message) -> (String, String, String) {
    let seconds = own.message(2).and_then(|own| own.float(1));
    let seconds = seconds.filter(|own| own.abs() < 1e11);
    (
        author(file, own.reference(3)),
        seconds.map_or_else(String::new, |own| date(own as i64)),
        own.text(1).unwrap_or_default(),
    )
}

fn remark(file: &File, id: u64, number: CommentId) -> Option<Remark> {
    let own = file.get(Some(id), &[ids::COMMENT])?;
    let (author, date, text) = read(file, own);
    Remark::new(number, &Signature::new(&author, date), &text).ok()
}

/// Обсуждение целиком. `next` — номер, с которого идут новые примечания.
pub fn thread(file: &File, id: u64, next: &mut u32) -> Option<Thread> {
    let mut take = |id: u64| {
        let own = remark(file, id, CommentId(*next))?;
        *next += 1;
        Some(own)
    };
    let mut thread = Thread::new(take(id)?);
    let own = file.get(Some(id), &[ids::COMMENT])?;
    let replies = own.references(4).filter(|own| *own != id);
    thread.replies = replies.take(MAX_REPLIES).filter_map(take).collect();
    Some(thread)
}
