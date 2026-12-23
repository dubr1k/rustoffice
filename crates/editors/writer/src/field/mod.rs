//! Поля: значение, которое считается из документа. Код и готовый текст лежат в
//! файле, пересчитывает их отдельная команда, как F9 в Word.

mod anchor;
mod bibliography;
mod block;
mod caption;
mod code;
mod contents;
mod date;
mod edit;
mod index;
mod insert;
mod mark;
mod merge;
mod reference;
mod refresh;
pub(crate) mod style;
mod value;

use crate::{Document, EditError, InlineObject, ObjectKind, Position};

pub use bibliography::SourceEdit;
pub use caption::{Caption, CaptionKind};
pub use code::Code;
pub use contents::ContentsKind;
pub(crate) use date::Moment;
pub use edit::FieldEdit;
pub use insert::FieldKind;
pub use mark::IndexMark;
pub use merge::MergeRecord;
pub use reference::{PlaceKind, ReferencePlace, ReferenceTarget, ReferenceView};
pub use refresh::{PageCounter, PageNumbers, Surroundings};

/// Какую часть поля занимает объект.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum FieldPart {
    /// Поле целиком стоит в строке.
    #[default]
    Whole,
    /// Начало поля, которое занимает несколько абзацев: оглавление, указатель.
    Open,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Field {
    /// Код вроде `REF _Ref1 \h`. У конца поля он пуст.
    pub code: String,
    pub part: FieldPart,
}

impl Field {
    pub fn whole(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            part: FieldPart::Whole,
        }
    }
}

impl InlineObject {
    pub fn field(code: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            field: Some(Field::whole(code)),
            ..Self::new(ObjectKind::Field, label)
        }
    }

    /// Граница поля из нескольких абзацев.
    pub fn field_edge(code: &str, part: FieldPart) -> Self {
        Self {
            field: Some(Field {
                code: code.to_owned(),
                part,
            }),
            ..Self::new(ObjectKind::Field, "")
        }
    }

    pub fn edge(&self) -> Option<FieldPart> {
        let part = self.field.as_ref()?.part;
        (part != FieldPart::Whole).then_some(part)
    }
}

impl Document {
    /// Стоят ли границы полей парами. Лишняя граница испортила бы файл.
    pub fn unpaired_fields(&self) -> usize {
        let objects = self.paragraphs().iter();
        let objects = objects.flat_map(|paragraph| paragraph.content.objects());
        unpaired(objects.filter_map(InlineObject::edge))
    }

    /// Удаление от `start` до `end` не должно оставить половину поля.
    pub fn check_field_edges(&self, start: Position, end: Position) -> Result<(), EditError> {
        let (first, last) = (
            self.index_of(start.paragraph)?,
            self.index_of(end.paragraph)?,
        );
        let mut edges = Vec::new();
        for (index, paragraph) in self.paragraphs()[first..=last].iter().enumerate() {
            if paragraph.content.objects().is_empty() {
                continue;
            }
            let from = if index == 0 { start.offset } else { 0 };
            let to = match first + index == last {
                true => end.offset,
                false => paragraph.len(),
            };
            let part = paragraph.content.slice(from..to)?;
            edges.extend(part.objects().iter().filter_map(InlineObject::edge));
        }
        match unpaired(edges.into_iter()) {
            0 => Ok(()),
            _ => Err(EditError::SplitField),
        }
    }
}

fn unpaired(edges: impl Iterator<Item = FieldPart>) -> usize {
    let (mut open, mut lost) = (0, 0);
    for edge in edges {
        match edge {
            FieldPart::Open => open += 1,
            FieldPart::Close if open > 0 => open -= 1,
            FieldPart::Close => lost += 1,
            FieldPart::Whole => {}
        }
    }
    open + lost
}
