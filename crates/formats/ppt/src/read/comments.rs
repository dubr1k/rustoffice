//! Примечания слайда.

use ro_codecs::bytes::Bytes;
use ro_comments::{CommentId, Remark, Signature, Thread};
use ro_odraw::Record;
use ro_slides::Comment;

use super::{Reader, emu, named, tagged};
use crate::ids;

impl Reader<'_> {
    pub(super) fn comments(&self, slide: &Record) -> Vec<Comment> {
        let Some(data) = tagged(slide, "___PPT10") else {
            return Vec::new();
        };
        let known = self.deck.slides.iter().map(|slide| slide.comments.len());
        let first = known.sum::<usize>() + 1;
        let mut output = Vec::new();
        for own in data.children().filter(|own| own.kind == ids::COMMENT) {
            let atom = own.child(ids::COMMENT_ATOM);
            let (created, at) = atom.and_then(|own| place(own.input())).unwrap_or_default();
            let signature = Signature::new(&named(&own, 0).unwrap_or_default(), created);
            let text = named(&own, 1).unwrap_or_default();
            let id = CommentId((first + output.len()) as u32);
            if let Ok(remark) = Remark::new(id, &signature, &text.replace('\r', "\n")) {
                output.push(Comment {
                    thread: Thread::new(remark),
                    shape: None,
                    at: Some((emu(at.0), emu(at.1))),
                });
            }
        }
        output
    }
}

/// Время и место отметки.
fn place(mut input: Bytes) -> Option<(String, (i32, i32))> {
    input.skip(4)?;
    let (year, month) = (input.u16()?, input.u16()?);
    // День недели не нужен.
    input.skip(2)?;
    let (day, hour) = (input.u16()?, input.u16()?);
    let (minute, second) = (input.u16()?, input.u16()?);
    input.skip(2)?;
    let is_date = (1..=12).contains(&month) && (1..=31).contains(&day);
    let is_time = hour < 24 && minute < 60 && second < 60;
    let created = match is_date && is_time && year < 10_000 {
        true => format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"),
        false => String::new(),
    };
    Some((created, (input.i32()?, input.i32()?)))
}
