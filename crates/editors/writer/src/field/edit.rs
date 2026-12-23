//! Действия с полями документа.

use super::{
    Caption, CaptionKind, ContentsKind, FieldKind, IndexMark, ReferenceTarget, ReferenceView,
    SourceEdit,
};
use crate::{Document, EditError, Position, Selection, WriterTransaction};

/// Правка полей. Для номеров страниц нужна вёрстка, поэтому окно выполняет
/// её в фоне.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldEdit {
    Insert(FieldKind),
    /// Оглавление из заголовков до этого уровня.
    Contents(u8),
    /// Список подписей одного вида.
    CaptionList(CaptionKind),
    /// Подпись без текста: его набирают следом.
    Caption(CaptionKind),
    Reference(ReferenceTarget, ReferenceView),
    /// Отмечает термин указателя.
    IndexMark(IndexMark),
    RemoveIndexMark(Position),
    /// Указатель с таким числом колонок.
    Index(u8),
    Sources(SourceEdit),
    /// Ссылка на источник и страницы в нём.
    Citation(String, String),
    CitationNote(crate::NoteKind, String, String),
    /// Список литературы.
    Bibliography,
    /// Поле рассылки со столбцом таблицы.
    Merge(String),
    /// Пересчитывает все поля.
    Refresh,
}

impl Document {
    pub fn edit_fields(
        &self,
        selection: &Selection,
        edit: &FieldEdit,
    ) -> Result<WriterTransaction, EditError> {
        let label = |kind: &CaptionKind| {
            let title = kind.title();
            title.get(self.surroundings.language).to_owned()
        };
        match edit {
            FieldEdit::Insert(kind) => self.insert_field(selection, kind.code()),
            FieldEdit::Contents(levels) => {
                self.insert_contents(selection, &ContentsKind::Headings(*levels))
            }
            FieldEdit::CaptionList(kind) => {
                self.insert_contents(selection, &ContentsKind::Captions(label(kind)))
            }
            FieldEdit::Caption(kind) => {
                let caption = Caption {
                    label: label(kind),
                    text: String::new(),
                    is_above: *kind == CaptionKind::Table,
                };
                self.insert_caption(selection, &caption)
            }
            FieldEdit::Reference(target, view) => self.insert_reference(selection, target, *view),
            FieldEdit::IndexMark(mark) => self.mark_index(selection, mark),
            FieldEdit::RemoveIndexMark(at) => self.unmark_index(*at),
            FieldEdit::Index(columns) => self.insert_index(selection, *columns),
            FieldEdit::Sources(edit) => self.edit_sources(edit),
            FieldEdit::Citation(tag, pages) => self.insert_citation(selection, tag, pages),
            FieldEdit::CitationNote(kind, tag, pages) => {
                self.insert_citation_note(selection, *kind, tag, pages)
            }
            FieldEdit::Bibliography => self.insert_bibliography(selection),
            FieldEdit::Merge(name) => self.insert_merge_field(selection, name),
            FieldEdit::Refresh => self.refresh_fields(),
        }
    }
}
