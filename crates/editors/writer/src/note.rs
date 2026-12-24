//! Сноски: знак в тексте и сам текст меняются одной операцией.

use std::collections::BTreeMap;

use ro_i18n::Phrase;

use crate::{
    Document, EditError, Fragment, InlineObject, Note, NoteKind, NumberStyle, OBJECT, ObjectKind,
    Operation, Paragraph, Position, Selection, StyleKind, TextFormat, WriterTransaction,
};

/// Правка сноски из окна. Место задаёт выделение.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteEdit {
    Insert(NoteKind, String),
    SetText(String),
    Remove,
}

/// Знак сноски и её запись. Записи нет, если на неё ссылается другой знак.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NoteContent {
    pub at: Position,
    pub mark: Fragment,
    /// Место в списке сносок и сама сноска.
    pub note: Option<(usize, Note)>,
}

/// Номера сносок в порядке появления в тексте.
pub(crate) type Numbers = BTreeMap<(NoteKind, String), u32>;

impl NoteKind {
    pub(crate) fn of(object: &InlineObject) -> Option<Self> {
        match object.kind {
            ObjectKind::Footnote => Some(Self::Footnote),
            ObjectKind::Endnote => Some(Self::Endnote),
            _ => None,
        }
    }

    fn object(self) -> ObjectKind {
        match self {
            Self::Footnote => ObjectKind::Footnote,
            Self::Endnote => ObjectKind::Endnote,
        }
    }

    /// Имя символьного стиля знака, одинаковое во всех файлах Word.
    pub fn mark_style(self) -> (&'static str, &'static str) {
        match self {
            Self::Footnote => ("FootnoteReference", "footnote reference"),
            Self::Endnote => ("EndnoteReference", "endnote reference"),
        }
    }
}

impl Note {
    pub const MAX_LENGTH: usize = 64 * 1024;

    /// Текст без управляющих символов и пустых краёв.
    pub fn clean(text: &str) -> Result<String, EditError> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text: String = text
            .chars()
            .map(|symbol| if symbol == '\t' { ' ' } else { symbol })
            .filter(|symbol| *symbol == '\n' || !(symbol.is_control() || *symbol == OBJECT))
            .collect();
        let text = text.trim();
        if text.is_empty() || text.len() > Self::MAX_LENGTH {
            return Err(EditError::InvalidNote);
        }
        Ok(text.to_owned())
    }
}

impl Document {
    pub fn note(&self, kind: NoteKind, id: &str) -> Option<&Note> {
        self.notes
            .iter()
            .find(|note| note.kind == kind && note.id == id)
    }

    /// Номер, который видит читатель: 1, 2, 3 у сносок и i, ii, iii у концевых.
    pub fn note_label(&self, kind: NoteKind, id: &str) -> Option<String> {
        let number = *self.note_numbers.get(&(kind, id.to_owned()))?;
        let style = match kind {
            NoteKind::Footnote => NumberStyle::Decimal,
            NoteKind::Endnote => NumberStyle::LowerRoman,
        };
        Some(crate::numbering::number(number, style))
    }

    /// Надпись знака сноски. У остальных объектов её нет.
    pub fn mark_label(&self, object: &InlineObject) -> Option<String> {
        self.note_label(NoteKind::of(object)?, &object.label)
    }

    /// Сноски, на которые есть знаки: сначала обычные, затем концевые.
    pub fn numbered_notes(&self) -> impl Iterator<Item = &Note> {
        let mut order: Vec<_> = self.note_numbers.iter().collect();
        order.sort_by_key(|((kind, _), number)| (*kind, **number));
        order
            .into_iter()
            .filter_map(|((kind, id), _)| self.note(*kind, id))
    }

    /// Надписи знаков в абзаце. По ним вёрстка узнаёт о новой нумерации.
    pub fn mark_labels(&self, paragraph: &Paragraph) -> Vec<String> {
        let objects = paragraph.content.objects().iter();
        objects
            .filter_map(|object| self.mark_label(object))
            .collect()
    }

    pub(crate) fn number_notes(&mut self) {
        let mut numbers = Numbers::new();
        let mut last = [0u32; 2];
        let objects = self.paragraphs.iter().flat_map(|p| p.content.objects());
        for object in objects {
            let Some(kind) = NoteKind::of(object) else {
                continue;
            };
            numbers
                .entry((kind, object.label.clone()))
                .or_insert_with(|| {
                    last[kind as usize] += 1;
                    last[kind as usize]
                });
        }
        self.note_numbers = numbers;
    }

    /// Все знаки сноски в порядке документа.
    pub fn note_marks(&self, kind: NoteKind, id: &str) -> Vec<Position> {
        let mut output = Vec::new();
        for paragraph in &self.paragraphs {
            let places = paragraph.text().match_indices(OBJECT);
            for ((offset, _), object) in places.zip(paragraph.content.objects()) {
                if object.kind == kind.object() && object.label == id {
                    output.push(Position::new(paragraph.id, offset));
                }
            }
        }
        output
    }

    /// Сноска внутри выделения или рядом с курсором.
    pub fn note_at(&self, selection: &Selection) -> Option<&Note> {
        let (start, end) = self.ordered(selection);
        if start.paragraph != end.paragraph {
            return None;
        }
        let paragraph = self.paragraph(start.paragraph).ok()?;
        let places = paragraph.text().match_indices(OBJECT);
        places
            .zip(paragraph.content.objects())
            .filter(|((offset, mark), _)| {
                let close = offset + mark.len();
                match selection.is_caret() {
                    true => *offset == start.offset || close == start.offset,
                    false => start.offset <= *offset && close <= end.offset,
                }
            })
            .find_map(|(_, object)| self.note(NoteKind::of(object)?, &object.label))
    }

    pub fn edit_note(
        &self,
        selection: &Selection,
        edit: &NoteEdit,
    ) -> Result<WriterTransaction, EditError> {
        let found = || self.note_at(selection).ok_or(EditError::NoNote);
        match edit {
            NoteEdit::Insert(kind, text) => {
                self.insert_note(self.ordered(selection).1, *kind, text)
            }
            NoteEdit::SetText(text) => found().and_then(|n| self.set_note(n.kind, &n.id, text)),
            NoteEdit::Remove => found().and_then(|n| self.remove_note(n.kind, &n.id)),
        }
    }

    pub fn insert_note(
        &self,
        at: Position,
        kind: NoteKind,
        text: &str,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let content = &self.paragraph(at.paragraph)?.content;
        content.check_range(&(at.offset..at.offset))?;
        let text = Note::clean(text)?;
        let known = self.notes.iter().filter(|note| note.kind == kind);
        let known = known.filter_map(|note| note.id.parse::<u32>().ok());
        // Номера служебных разделителей тоже заняты.
        let id = self.lane.next_short(known.chain([self.reserved_notes]));
        let id = id.to_string();
        let (style, name) = kind.mark_style();
        let style = self
            .styles
            .iter()
            .find(|known| {
                known.kind == StyleKind::Character && known.name.eq_ignore_ascii_case(name)
            })
            .map_or(style, |known| known.id.as_str());
        let near = crate::commands::typing_format(self, content, at.offset);
        let format = TextFormat {
            style: Some(style.to_owned()),
            half_points: near.half_points,
            font: near.font,
            revision: near.revision,
            ..TextFormat::default()
        };
        let mut mark = Fragment::default();
        mark.push_object(InlineObject::new(kind.object(), id.clone()), format);
        let next = Position::new(at.paragraph, at.offset + mark.len());
        let note = Note {
            id,
            kind,
            text,
            citation: None,
            citation_frame: None,
            protected_citations: Vec::new(),
            is_protected: false,
        };
        let label = match kind {
            NoteKind::Footnote => Phrase::new("Вставка сноски", "Insert footnote"),
            NoteKind::Endnote => Phrase::new("Вставка концевой сноски", "Insert endnote"),
        };
        let operation = Operation::InsertNote(Box::new(NoteContent {
            at,
            mark,
            note: Some((self.notes.len(), note)),
        }));
        Ok(WriterTransaction::single(label, operation).select(Selection::caret(next)))
    }

    pub fn set_note(
        &self,
        kind: NoteKind,
        id: &str,
        text: &str,
    ) -> Result<WriterTransaction, EditError> {
        let note = self.note(kind, id).ok_or(EditError::NoNote)?;
        if note.is_protected {
            return Err(EditError::ComplexNote);
        }
        let operation = Operation::NoteText(kind, id.to_owned(), Note::clean(text)?);
        let label = Phrase::new("Текст сноски", "Note text");
        Ok(WriterTransaction::single(label, operation))
    }

    /// Убирает сноску вместе со всеми её знаками.
    pub fn remove_note(&self, kind: NoteKind, id: &str) -> Result<WriterTransaction, EditError> {
        let marks = self.note_marks(kind, id);
        let first = *marks.first().ok_or(EditError::NoNote)?;
        if self.tracks_changes {
            let label = Phrase::new("Удаление сноски", "Remove note");
            let edit = WriterTransaction::new(label, self.mark_symbols(&marks)?);
            return Ok(edit.select(Selection::caret(first)));
        }
        // С конца, чтобы места предыдущих знаков не сдвигались.
        let operations = marks.into_iter().rev().map(Operation::RemoveNote).collect();
        let label = Phrase::new("Удаление сноски", "Remove note");
        let edit = WriterTransaction::new(label, operations).select(Selection::caret(first));
        if self
            .note(kind, id)
            .is_some_and(|note| note.citation.is_some() || !note.protected_citations.is_empty())
        {
            self.with_list_update(edit)
        } else {
            Ok(edit)
        }
    }

    pub(crate) fn put_note(&mut self, content: &NoteContent) -> Result<Operation, EditError> {
        let NoteContent { at, mark, note } = content;
        let [object] = mark.objects() else {
            return Err(EditError::InvalidFragment);
        };
        let kind = NoteKind::of(object).ok_or(EditError::InvalidFragment)?;
        let known = self.note(kind, &object.label).is_some();
        let fits = match note {
            Some((index, note)) => {
                !known && *index <= self.notes.len() && note.kind == kind && note.id == object.label
            }
            // Знак без записи встречается в чужих файлах, его тоже возвращает отмена.
            None => true,
        };
        if !fits || mark.len() != OBJECT.len_utf8() {
            return Err(EditError::InvalidFragment);
        }
        let index = self.index_of(at.paragraph)?;
        let place = at.offset..at.offset;
        self.paragraphs[index].content.splice(place, mark.clone())?;
        if let Some((index, note)) = note {
            self.notes.insert(*index, note.clone());
        }
        Ok(Operation::RemoveNote(*at))
    }

    pub(crate) fn take_note(&mut self, at: Position) -> Result<Operation, EditError> {
        let index = self.index_of(at.paragraph)?;
        let place = at.offset..at.offset + OBJECT.len_utf8();
        let content = &mut self.paragraphs[index].content;
        let mark = content.slice(place.clone())?;
        let [object] = mark.objects() else {
            return Err(EditError::NoNote);
        };
        let kind = NoteKind::of(object).ok_or(EditError::NoNote)?;
        let id = object.label.clone();
        content.splice(place, Fragment::default())?;
        let known = self.notes.iter().position(|n| n.kind == kind && n.id == id);
        let note = known
            .filter(|_| self.note_marks(kind, &id).is_empty())
            .map(|index| (index, self.notes.remove(index)));
        Ok(Operation::InsertNote(Box::new(NoteContent {
            at,
            mark,
            note,
        })))
    }

    pub(crate) fn swap_note_text(
        &mut self,
        kind: NoteKind,
        id: &str,
        text: &str,
    ) -> Result<Operation, EditError> {
        let mut notes = self.notes.iter_mut();
        let note = notes
            .find(|note| note.kind == kind && note.id == id)
            .ok_or(EditError::NoNote)?;
        let old = std::mem::replace(&mut note.text, text.to_owned());
        Ok(Operation::NoteText(kind, id.to_owned(), old))
    }
}

/// Стоит ли перед позицией знак сноски. Его вид не переходит на новый текст.
pub(crate) fn follows_mark(content: &Fragment, offset: usize) -> bool {
    let before = content.text().get(..offset).unwrap_or_default();
    let count = before.matches(OBJECT).count();
    before.ends_with(OBJECT)
        && content
            .objects()
            .get(count - 1)
            .is_some_and(|object| NoteKind::of(object).is_some())
}
