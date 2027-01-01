//! То, что стоит внутри строк: текст, поля, ссылки, знаки сносок.

use ro_manuscript::{Break, NoteKind, Piece, TextLook, field};

use super::fields::{BEGIN, END, SEPARATOR};
use super::loss::Loss;
use super::notes::Lead;
use super::{Writer, look};
use crate::fib::Part;

/// Знак сноски и знак примечания.
const NOTE: u16 = 0x02;
const COMMENT: u16 = 0x05;
/// Вложенность, глубже которой поле пишется одним результатом.
const MAX_DEPTH: usize = ro_manuscript::MAX_DEPTH;

/// Знаки текста. Неразрывный дефис и мягкий перенос у Word свои.
fn units(text: &str) -> Vec<u16> {
    let mut output = Vec::with_capacity(text.len());
    for symbol in text.chars() {
        match symbol {
            '\t' => output.push(0x09),
            '\n' => output.push(0x0B),
            '\u{2011}' => output.push(0x1E),
            '\u{AD}' => output.push(0x1F),
            // Остальные служебные знаки у Word значат своё.
            _ if symbol < ' ' || symbol == '\u{7F}' => {}
            _ => output.extend_from_slice(symbol.encode_utf16(&mut [0; 2])),
        }
    }
    output
}

/// Оформление первого текста: в нём стоят служебные знаки поля.
fn first_look(pieces: &[Piece]) -> TextLook {
    let own = pieces.iter().find_map(|piece| match piece {
        Piece::Text(_, look) => Some(look.clone()),
        _ => None,
    });
    own.unwrap_or_default()
}

impl Writer<'_> {
    pub fn text(&mut self, text: &str, look: &TextLook) {
        let look = look::text(look, &mut self.names, &self.slots);
        self.text.put(&units(text), &look.0);
    }

    /// Знак с особым значением. `place` — где в потоке данных лежит рисунок.
    pub fn special(&mut self, unit: u16, look: &TextLook, place: Option<u32>) {
        let mut look = look::text(look, &mut self.names, &self.slots);
        if let Some(place) = place {
            look.long(0x6A03, place);
        }
        look.byte(0x0855, 1);
        self.text.put(&[unit], &look.0);
    }

    /// Начало сноски или примечания перед его первым абзацем.
    pub fn lead(&mut self) {
        let plain = TextLook::default();
        match self.lead.take() {
            Some(Lead::Note) => {
                self.special(NOTE, &self.note_look.clone(), None);
                self.text(" ", &plain);
            }
            Some(Lead::Comment { is_spaced }) => {
                self.special(COMMENT, &plain, None);
                if is_spaced {
                    self.text(" ", &plain);
                }
            }
            None => {}
        }
    }

    pub fn pieces(&mut self, pieces: &[Piece]) {
        for piece in pieces {
            self.piece(piece);
        }
    }

    fn piece(&mut self, piece: &Piece) {
        match piece {
            Piece::Text(text, look) => self.text(text, look),
            Piece::Equation(equation, _) => {
                self.text(&equation.to_string(), &TextLook::default());
            }
            Piece::Break(own) => {
                let unit = match own {
                    Break::Line => 0x0B,
                    Break::Page => 0x0C,
                    Break::Column => 0x0E,
                };
                self.text.put(&[unit], &[]);
            }
            Piece::Picture(own) => self.picture(own),
            Piece::Field(code, inner) => self.field(code, inner),
            Piece::Link(target, inner) => self.field(&field::link_code(target), inner),
            Piece::Note(index, look) => self.note(*index, look),
            Piece::BookmarkStart(name) => self.marks.start(name, self.text.at()),
            Piece::BookmarkEnd(name) => self.marks.end(name, self.text.at()),
            Piece::CommentStart(index) => {
                if self.part == Part::Main {
                    self.marks.open_comment(*index, self.text.at());
                }
            }
            Piece::CommentEnd(index) => self.comment(*index),
        }
    }

    fn field(&mut self, code: &str, inner: &[Piece]) {
        // Табуляция отделяет ключи поля. Склеивать её соседей нельзя.
        let code: String = code
            .chars()
            .map(|own| if own.is_control() { ' ' } else { own })
            .collect();
        let code = code.trim();
        if code.is_empty() || self.depth >= MAX_DEPTH {
            return self.pieces(inner);
        }
        if !field::is_safe(code) {
            self.losses.add(Loss::Field);
            return self.pieces(inner);
        }
        let look = TextLook {
            revision: None,
            ..first_look(inner)
        };
        let is_nested = self.depth > 0;
        self.depth += 1;
        self.fields
            .begin(self.part, self.text.at() - self.start, code);
        self.special(BEGIN, &look, None);
        self.text(&format!(" {code} "), &look);
        self.fields.separate(self.part, self.text.at() - self.start);
        self.special(SEPARATOR, &look, None);
        self.pieces(inner);
        self.fields
            .end(self.part, self.text.at() - self.start, is_nested);
        self.special(END, &look, None);
        self.depth -= 1;
    }

    fn note(&mut self, index: usize, look: &TextLook) {
        let Some(note) = self.manuscript.notes.get(index) else {
            return;
        };
        if self.part != Part::Main {
            return self.losses.add(Loss::Reference);
        }
        let own = (self.text.at(), index, look.clone());
        match note.kind {
            NoteKind::Footnote => self.footnotes.push(own),
            NoteKind::Endnote => self.endnotes.push(own),
        }
        self.special(NOTE, look, None);
    }

    /// Знак примечания стоит в конце его участка.
    fn comment(&mut self, index: usize) {
        if index >= self.manuscript.comments.len() {
            return;
        }
        if self.part != Part::Main {
            return self.losses.add(Loss::Reference);
        }
        if self.marks.close_comment(index, self.text.at()) {
            self.special(COMMENT, &TextLook::default(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_letters_become_word_marks() {
        assert_eq!(units("a\tb\n"), [0x61, 0x09, 0x62, 0x0B]);
        assert_eq!(units("\u{2011}\u{AD}\u{7}"), [0x1E, 0x1F]);
        assert_eq!(units("😀").len(), 2);
    }
}
