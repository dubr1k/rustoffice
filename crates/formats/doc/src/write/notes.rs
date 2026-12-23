//! Сноски и примечания: их текст лежит после основного, а перечни говорят,
//! какой участок к какому знаку относится.

use ro_codecs::bytes::Put;
use ro_manuscript::{Block, Piece, TextLook, date};

use super::names::counted;
use super::story::Mark;
use super::{Writer, plc};
use crate::fib::{Part, place};

/// Инициалам отведено девять знаков, имени автора — чуть больше полусотни.
const MAX_INITIALS: usize = 9;
const MAX_AUTHOR: usize = 55;

/// Знак, с которого начинается текст сноски или примечания.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    Note,
    /// Пробел после знака примечания при чтении отбрасывается, поэтому перед
    /// текстом с пробелом в начале нужен ещё один.
    Comment {
        is_spaced: bool,
    },
}

impl Writer<'_> {
    pub fn footnotes(&mut self) {
        let own = std::mem::take(&mut self.footnotes);
        self.notes(&own, [place::FOOTNOTE_MARKS, place::FOOTNOTES]);
    }

    pub fn endnotes(&mut self) {
        let own = std::mem::take(&mut self.endnotes);
        self.notes(&own, [place::ENDNOTE_MARKS, place::ENDNOTES]);
    }

    /// Сноски одного вида: место знака, номер и оформление знака.
    fn notes(&mut self, own: &[(u32, usize, TextLook)], [marks, texts]: [usize; 2]) {
        if own.is_empty() {
            return;
        }
        let manuscript = self.manuscript;
        let mut starts = Vec::new();
        for (_, index, look) in own {
            starts.push(self.text.at() - self.start);
            self.lead = Some(Lead::Note);
            self.note_look = TextLook {
                revision: None,
                ..look.clone()
            };
            let note = manuscript.notes.get(*index);
            let blocks = note.map_or(&[][..], |note| &note.blocks);
            self.blocks(blocks, 0, Mark::Paragraph);
        }
        self.stories(starts, texts);
        let end = self.counts[Part::Main as usize];
        let mut data = plc(own.iter().map(|(at, _, _)| *at).chain([end]));
        // Номер ставит сам Word.
        own.iter().for_each(|_| data.put_u16(1));
        self.directory.put(marks, &data);
    }

    /// Закрывает перечень участков: за последним стоит пустой абзац.
    pub fn stories(&mut self, mut starts: Vec<u32>, index: usize) {
        starts.push(self.text.at() - self.start);
        self.guard();
        starts.push(self.text.at() - self.start);
        self.directory.put(index, &plc(starts));
    }

    pub fn comments(&mut self) {
        let own = self.marks.comments.clone();
        if own.is_empty() {
            return;
        }
        let manuscript = self.manuscript;
        let mut starts = Vec::new();
        let mut authors: Vec<&str> = Vec::new();
        let (mut data, mut dates) = (Vec::new(), Vec::new());
        for remark in &own {
            let Some(comment) = manuscript.comments.get(remark.index) else {
                continue;
            };
            starts.push(self.text.at() - self.start);
            let is_spaced = is_spaced(&comment.blocks);
            self.lead = Some(Lead::Comment { is_spaced });
            self.blocks(&comment.blocks, 0, Mark::Paragraph);
            let name = comment.author.as_str();
            let known = authors.iter().position(|own| *own == name);
            let author = known.unwrap_or_else(|| {
                authors.push(name);
                authors.len() - 1
            });
            let from = data.len();
            counted(&mut data, &comment.initials, MAX_INITIALS);
            data.resize(from + 2 + MAX_INITIALS * 2, 0);
            data.put_u16(author as u16);
            data.put_u32(0);
            let has_span = remark.start < remark.end;
            let tag = if has_span {
                remark.index as u32
            } else {
                u32::MAX
            };
            data.put_u32(tag);
            dates.put_u32(date::to_packed(&comment.date));
            dates.put(&[0; 14]);
        }
        self.stories(starts, place::COMMENTS);
        let end = self.counts[Part::Main as usize];
        let mut marks = plc(own.iter().map(|own| own.end).chain([end]));
        marks.put(&data);
        self.directory.put(place::COMMENT_MARKS, &marks);
        self.directory.put(place::COMMENT_DATES, &dates);
        let mut names = Vec::new();
        for name in authors {
            counted(&mut names, name, MAX_AUTHOR);
        }
        self.directory.put(place::COMMENT_AUTHORS, &names);
    }
}

fn is_spaced(blocks: &[Block]) -> bool {
    let Some(Block::Paragraph(own)) = blocks.first() else {
        return false;
    };
    matches!(own.pieces.first(), Some(Piece::Text(text, _)) if text.starts_with([' ', '\t']))
}
