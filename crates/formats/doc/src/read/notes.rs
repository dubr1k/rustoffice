//! Сноски, примечания и закладки: где они стоят в основном тексте.

use std::collections::HashMap;

use ro_codecs::bytes::Bytes;
use ro_manuscript::{Comment, Note, NoteKind, Piece, date, drop_leading_space};

use super::Reader;
use crate::fib::{Part, place};
use crate::plc::Plc;
use crate::strings;

/// Порядок событий у одного знака: сначала кончается начатое раньше, затем
/// начинается новое, и последним кончается пустое.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Order {
    End,
    Start,
    EndOfEmpty,
}

#[derive(Debug, Default)]
pub(super) struct Marks {
    /// Номер сноски по месту её знака.
    notes: HashMap<u32, usize>,
    events: HashMap<u32, Vec<(Order, Piece)>>,
}

impl Marks {
    pub fn note(&self, at: u32) -> Option<usize> {
        self.notes.get(&at).copied()
    }

    pub fn has_event(&self, at: u32) -> bool {
        self.events.contains_key(&at)
    }

    /// Забирает события, чтобы ни одно не встретилось дважды.
    pub fn take(&mut self, at: u32) -> Vec<Piece> {
        let mut own = self.events.remove(&at).unwrap_or_default();
        own.sort_by_key(|(order, _)| *order);
        own.into_iter().map(|(_, piece)| piece).collect()
    }

    fn span(&mut self, (start, end): (u32, u32), pieces: [Piece; 2]) {
        let [first, last] = pieces;
        let order = if start == end {
            Order::EndOfEmpty
        } else {
            Order::End
        };
        let mut add = |at, order, piece| self.events.entry(at).or_default().push((order, piece));
        add(start, Order::Start, first);
        add(end, order, last);
    }
}

impl Reader<'_> {
    /// Читает сноски и примечания: в основном тексте от них только знаки.
    pub(super) fn notes(&mut self) {
        let kinds = [
            (
                NoteKind::Footnote,
                Part::Footnotes,
                place::FOOTNOTE_MARKS,
                place::FOOTNOTES,
            ),
            (
                NoteKind::Endnote,
                Part::Endnotes,
                place::ENDNOTE_MARKS,
                place::ENDNOTES,
            ),
        ];
        for (kind, part, marks, texts) in kinds {
            let marks = Plc::new(self.slice(marks), 2);
            let texts = Plc::new(self.slice(texts), 0);
            for (index, (at, _)) in marks.iter().enumerate() {
                let Some(range) = texts.range(index) else {
                    break;
                };
                let mut blocks = self.story(self.within(part, range), None);
                drop_leading_space(&mut blocks);
                self.marks.notes.insert(at, self.manuscript.notes.len());
                self.manuscript.notes.push(Note { kind, blocks });
            }
        }
        self.comments();
    }

    fn comments(&mut self) {
        let marks = Plc::new(self.slice(place::COMMENT_MARKS), 30);
        let texts = Plc::new(self.slice(place::COMMENTS), 0);
        let mut input = Bytes::new(self.slice(place::COMMENT_AUTHORS));
        let authors: Vec<String> = std::iter::from_fn(|| strings::counted(&mut input)).collect();
        let mut dates = Bytes::new(self.slice(place::COMMENT_DATES));
        let spans = self.comment_spans();
        for index in 0..marks.len() {
            let packed = dates.u32().unwrap_or_default();
            dates.skip(14);
            let (Some(range), Some((initials, author, tag))) =
                (texts.range(index), description(marks.data(index)))
            else {
                break;
            };
            let mut blocks = self.story(self.within(Part::Comments, range), None);
            drop_leading_space(&mut blocks);
            let number = self.manuscript.comments.len();
            self.manuscript.comments.push(Comment {
                author: authors.get(author).cloned().unwrap_or_default(),
                initials,
                date: date::from_packed(packed),
                blocks,
            });
            let at = marks.places[index];
            let range = self.inside(spans.get(&tag).copied().unwrap_or((at, at)));
            let pieces = [Piece::CommentStart(number), Piece::CommentEnd(number)];
            self.marks.span(range, pieces);
        }
    }

    /// Участки, к которым относятся примечания, по их меткам.
    fn comment_spans(&self) -> HashMap<i32, (u32, u32)> {
        let names = strings::table(self.slice(place::COMMENT_NAMES));
        let spans = self.spans(place::COMMENT_STARTS, place::COMMENT_ENDS);
        let mut output = HashMap::new();
        for ((_, extra), span) in names.into_iter().zip(spans) {
            let mut input = Bytes::new(extra);
            let tag = input.skip(2).and_then(|()| input.i32());
            if let (Some(tag), Some(span)) = (tag, span) {
                output.insert(tag, span);
            }
        }
        output
    }

    /// Начала и концы, записанные двумя перечнями.
    fn spans(&self, starts: usize, ends: usize) -> Vec<Option<(u32, u32)>> {
        let starts = Plc::new(self.slice(starts), 4);
        let ends = Plc::new(self.slice(ends), 0);
        let span = |(start, mut data): (u32, Bytes)| {
            let end = *ends.places.get(usize::from(data.u16()?))?;
            (start <= end).then_some((start, end))
        };
        starts.iter().map(span).collect()
    }

    /// Держит участок в пределах основного текста, чтобы у начала всегда был
    /// конец.
    fn inside(&self, (start, end): (u32, u32)) -> (u32, u32) {
        let last = self.part(Part::Main).1.saturating_sub(1);
        (start.min(last), end.min(last))
    }

    /// Закладки основного текста.
    pub(super) fn marks(&mut self) {
        let names = strings::table(self.slice(place::BOOKMARK_NAMES));
        let spans = self.spans(place::BOOKMARK_STARTS, place::BOOKMARK_ENDS);
        let end = self.part(Part::Main).1;
        for ((name, _), span) in names.into_iter().zip(spans) {
            let Some(span) = span.filter(|(start, _)| *start < end && !name.is_empty()) else {
                continue;
            };
            let range = self.inside(span);
            let pieces = [Piece::BookmarkStart(name.clone()), Piece::BookmarkEnd(name)];
            self.marks.span(range, pieces);
        }
    }
}

/// Инициалы, номер автора и метка участка.
fn description(mut input: Bytes) -> Option<(String, usize, i32)> {
    let count = usize::from(input.u16()?).min(9);
    let mut name = Bytes::new(input.take(18)?);
    let initials = name.utf16(count)?;
    let author = usize::from(input.u16()?);
    input.skip(4)?;
    Some((initials, author, input.i32()?))
}
