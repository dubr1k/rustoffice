//! Закладки: имя отмечает сам текст, поэтому закладка двигается и делится
//! вместе с ним, как обсуждение.

use std::sync::Arc;

use ro_i18n::Phrase;

use crate::{
    Document, EditError, Fragment, Operation, Position, Selection, TextFormat, WriterTransaction,
};

/// Отмеченный текст.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub name: Arc<str>,
    pub from: Position,
    pub to: Position,
}

/// Действие с закладкой по имени.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarkEdit {
    /// Отмечает выделение или слово у курсора.
    Set(String),
    Remove(String),
    /// Выделяет отмеченный текст.
    Select(String),
}

impl Bookmark {
    /// Word не принимает имена длиннее.
    pub const MAX_LENGTH: usize = 40;

    /// Служебная закладка оглавления или ссылки. В списках её не показывают.
    pub fn is_hidden(&self) -> bool {
        is_hidden(&self.name)
    }

    /// Имя начинается с буквы и состоит из букв, цифр и подчёркиваний.
    pub fn check_name(name: &str) -> Result<(), EditError> {
        let is_known = |symbol: char| symbol.is_alphanumeric() || symbol == '_';
        let is_named = name.starts_with(char::is_alphabetic) && name.chars().all(is_known);
        match is_named && name.chars().count() <= Self::MAX_LENGTH {
            true => Ok(()),
            false => Err(EditError::Structure(Phrase::new(
                "имя закладки начинается с буквы и содержит до 40 букв, цифр и подчёркиваний",
                "a bookmark name starts with a letter and has up to 40 letters, digits and underscores",
            ))),
        }
    }
}

pub(crate) fn is_hidden(name: &str) -> bool {
    name.starts_with('_')
}

impl Document {
    /// Закладки с текстом в порядке документа. Повторы имени пропускаются:
    /// их оставляет вставленная копия текста.
    pub fn bookmarks(&self) -> Vec<Bookmark> {
        let mut output: Vec<Bookmark> = Vec::new();
        // Закладки, которые продолжаются на следующем участке.
        let mut open: Vec<usize> = Vec::new();
        for paragraph in self.paragraphs() {
            let mut start = 0;
            for run in paragraph.content.runs() {
                let from = Position::new(paragraph.id, start);
                start += run.len;
                let to = Position::new(paragraph.id, start);
                let names = &run.format.bookmarks;
                if names.is_empty() && open.is_empty() {
                    continue;
                }
                open.retain(|at| names.contains(&output[*at].name));
                for at in &open {
                    output[*at].to = to;
                }
                for name in names {
                    if output.iter().all(|known| known.name != *name) {
                        open.push(output.len());
                        output.push(Bookmark {
                            name: name.clone(),
                            from,
                            to,
                        });
                    }
                }
            }
        }
        output
    }

    pub fn bookmark(&self, name: &str) -> Option<Bookmark> {
        // Word не различает регистр имён.
        let name = name.to_lowercase();
        let mut all = self.bookmarks().into_iter();
        all.find(|known| known.name.to_lowercase() == name)
    }

    /// Отмечает выделенный текст или слово у курсора. Прежняя закладка с тем
    /// же именем переезжает.
    pub fn set_bookmark(
        &self,
        selection: &Selection,
        name: &str,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let name = name.trim();
        Bookmark::check_name(name)?;
        let place = self.commented(selection)?;
        let (from, to) = self.ordered(&place);
        if from == to {
            return Err(EditError::Structure(Phrase::new(
                "закладка отмечает текст, выделите его",
                "a bookmark marks text, select it first",
            )));
        }
        let old = self.bookmark(name);
        let mut operations = match &old {
            Some(old) => self.forget_bookmark(&old.name)?,
            None => Vec::new(),
        };
        operations.extend(self.restyle_text(&place, |format| {
            add(format, &Arc::from(name), old.as_ref().map(|old| &old.name));
        })?);
        Ok(WriterTransaction::new(
            Phrase::new("Закладка", "Bookmark"),
            operations,
        ))
    }

    pub fn remove_bookmark(&self, name: &str) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let known = self.bookmark(name).ok_or(EditError::NoBookmark)?;
        Ok(WriterTransaction::new(
            Phrase::new("Удаление закладки", "Remove bookmark"),
            self.forget_bookmark(&known.name)?,
        ))
    }

    fn forget_bookmark(&self, name: &Arc<str>) -> Result<Vec<Operation>, EditError> {
        let mut operations = Vec::new();
        for paragraph in self.paragraphs() {
            let mut runs = paragraph.content.runs().iter();
            if !runs.any(|run| run.format.bookmarks.contains(name)) {
                continue;
            }
            let range = 0..paragraph.len();
            let content = paragraph.content.slice(range.clone())?;
            operations.push(Operation::Replace {
                paragraph: paragraph.id,
                range,
                with: content.restyle(|format| format.bookmarks.retain(|known| known != name)),
            });
        }
        Ok(operations)
    }

    /// Текст между двумя местами одной строкой, вместе со значениями полей.
    pub(crate) fn text_between(&self, from: Position, to: Position) -> String {
        let (Ok(first), Ok(last)) = (self.index_of(from.paragraph), self.index_of(to.paragraph))
        else {
            return String::new();
        };
        let paragraphs = self.paragraphs().get(first..=last).unwrap_or_default();
        let lines = paragraphs.iter().enumerate().map(|(index, paragraph)| {
            let start = if index == 0 { from.offset } else { 0 };
            let end = match first + index == last {
                true => to.offset,
                false => paragraph.len(),
            };
            let part = paragraph.content.slice(start..end);
            part.map(|part| part.line()).unwrap_or_default()
        });
        lines.collect::<Vec<_>>().join(" ")
    }
}

/// Помечает текст. `old` — прежнее имя, если оно отличалось регистром.
pub(crate) fn add(format: &mut TextFormat, name: &Arc<str>, old: Option<&Arc<str>>) {
    format
        .bookmarks
        .retain(|known| known != name && Some(known) != old);
    let at = format.bookmarks.partition_point(|known| known < name);
    format.bookmarks.insert(at, name.clone());
}

impl Fragment {
    /// Видимый текст одной строкой: поля показаны значением, удалённого
    /// исправлением нет.
    pub fn line(&self) -> String {
        self.shown().replace(['\n', '\t'], " ")
    }

    /// Видимый текст с табуляцией и переводами строк.
    pub(crate) fn shown(&self) -> String {
        let mut output = String::new();
        let mut objects = self.objects().iter();
        let mut at = 0;
        for run in self.runs() {
            let text = &self.text()[at..at + run.len];
            at += run.len;
            let is_deleted = crate::review::is_deleted(&run.format);
            for symbol in text.chars() {
                let object = (symbol == crate::OBJECT).then(|| objects.next()).flatten();
                match (object, symbol) {
                    _ if is_deleted => {}
                    (Some(object), _) if object.code().is_some() => output.push_str(&object.label),
                    (Some(_), _) | (None, crate::OBJECT) => {}
                    (None, symbol) => output.push(symbol),
                }
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParagraphId, WriterSession};

    #[test]
    fn a_bookmark_follows_its_text_and_moves_by_name() {
        let mut session = WriterSession::new(Document::from_lines(["Первый абзац", "Второй"]));
        let first = ParagraphId(0);
        let word = Selection::within(first, 0.."Первый".len());
        let edit = session.model().set_bookmark(&word, "Место").unwrap();
        session.commit(edit).unwrap();
        let start = Selection::caret(Position::new(first, 0));
        let edit = session.model().insert_text(&start, "Вот ").unwrap();
        session.commit(edit).unwrap();
        let known = session.model().bookmark("место").unwrap();
        assert_eq!(
            session.model().text_between(known.from, known.to),
            "Вот Первый"
        );
        let second = Selection::within(ParagraphId(1), 0.."Второй".len());
        let edit = session.model().set_bookmark(&second, "Место").unwrap();
        session.commit(edit).unwrap();
        let all = session.model().bookmarks();
        assert_eq!((all.len(), all[0].from.paragraph), (1, ParagraphId(1)));
        assert!(session.model().set_bookmark(&second, "1 место").is_err());
        let edit = session.model().remove_bookmark("Место").unwrap();
        session.commit(edit).unwrap();
        assert!(session.model().bookmarks().is_empty());
        assert!(session.undo());
        assert_eq!(session.model().bookmarks().len(), 1);
    }
}
