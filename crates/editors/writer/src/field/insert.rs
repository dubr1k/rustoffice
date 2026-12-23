//! Вставка полей.

use ro_i18n::Phrase;

use super::{Code, value};
use crate::{
    Document, EditError, Fragment, InlineObject, Operation, PageNumber, Position, Selection,
    WriterTransaction,
};

/// Поля, которые предлагает окно.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Page,
    Pages,
    Date,
    Time,
    Created,
    Saved,
    Title,
    Subject,
    Author,
    File,
    Words,
}

impl FieldKind {
    pub const ALL: [Self; 11] = [
        Self::Page,
        Self::Pages,
        Self::Date,
        Self::Time,
        Self::Created,
        Self::Saved,
        Self::Title,
        Self::Subject,
        Self::Author,
        Self::File,
        Self::Words,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Page => Phrase::new("Номер страницы", "Page number"),
            Self::Pages => Phrase::new("Число страниц", "Number of pages"),
            Self::Date => Phrase::new("Текущая дата", "Current date"),
            Self::Time => Phrase::new("Текущее время", "Current time"),
            Self::Created => Phrase::new("Дата создания", "Date created"),
            Self::Saved => Phrase::new("Дата сохранения", "Date saved"),
            Self::Title => Phrase::new("Название документа", "Document title"),
            Self::Subject => Phrase::new("Тема документа", "Document subject"),
            Self::Author => Phrase::new("Автор", "Author"),
            Self::File => Phrase::new("Имя файла", "File name"),
            Self::Words => Phrase::new("Число слов", "Word count"),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Page => "PAGE",
            Self::Pages => "NUMPAGES",
            Self::Date => "DATE",
            Self::Time => "TIME",
            Self::Created => "CREATEDATE",
            Self::Saved => "SAVEDATE",
            Self::Title => "TITLE",
            Self::Subject => "SUBJECT",
            Self::Author => "AUTHOR",
            Self::File => "FILENAME",
            Self::Words => "NUMWORDS",
        }
    }
}

/// Длиннее коды полей не бывают нужны.
const MAX_CODE: usize = 512;

impl InlineObject {
    /// Объект для кода поля. Простой номер страницы модель хранит отдельно:
    /// в колонтитуле он свой у каждого листа.
    fn of_code(code: &str) -> Self {
        let number = match code.to_uppercase().as_str() {
            "PAGE" => Some(PageNumber::Page),
            "NUMPAGES" => Some(PageNumber::Pages),
            _ => None,
        };
        number.map_or_else(|| Self::field(code, ""), Self::page_number)
    }

    /// Код поля, которое стоит в строке целиком.
    pub fn code(&self) -> Option<&str> {
        match (self.number, &self.field) {
            (Some(PageNumber::Page), _) => Some("PAGE"),
            (Some(PageNumber::Pages), _) => Some("NUMPAGES"),
            (None, Some(field)) if field.part == super::FieldPart::Whole => Some(&field.code),
            _ => None,
        }
    }
}

impl Document {
    /// Заменяет выделение полем. Принимаются только поля, значение которых
    /// приложение считает само: код из недоверенного источника не должен
    /// открыть чужой файл в Word.
    pub fn insert_field(
        &self,
        selection: &Selection,
        code: &str,
    ) -> Result<WriterTransaction, EditError> {
        let code = code.trim();
        let parsed = Code::parse(code);
        if let ("MERGEFIELD", [name]) = (parsed.name.as_str(), parsed.words.as_slice())
            && parsed.switches().next().is_none()
        {
            return self.insert_merge_field(selection, name);
        }
        let is_known = value::KNOWN.contains(&parsed.name.as_str());
        if !is_known || code.len() > MAX_CODE || code.contains(char::is_control) {
            return Err(EditError::UnknownField);
        }
        self.put_field(selection, InlineObject::of_code(code))
    }

    /// Ставит поле с уже проверенным кодом.
    pub(super) fn put_field(
        &self,
        selection: &Selection,
        mut object: InlineObject,
    ) -> Result<WriterTransaction, EditError> {
        let (start, end) = self.ordered(selection);
        if start.paragraph != end.paragraph {
            return Err(EditError::Structure(Phrase::new(
                "Поле ставится внутри одного абзаца",
                "A field goes inside one paragraph",
            )));
        }
        if self.tracks_changes && start != end {
            return self.beside_deleted((start, end), |document, at| {
                document.put_field(&Selection::caret(at), object.clone())
            });
        }
        let content = &self.paragraph(start.paragraph)?.content;
        content.check_range(&(start.offset..end.offset))?;
        let format = crate::commands::typing_format(self, content, start.offset);
        let put = |object: &InlineObject| {
            let mut with = Fragment::default();
            with.push_object(object.clone(), format.clone());
            Operation::Replace {
                paragraph: start.paragraph,
                range: start.offset..end.offset,
                with,
            }
        };
        // Значение зависит от места, поэтому считается на копии.
        let mut model = self.clone();
        model.run(&put(&object))?;
        if let Some(label) = value::at(&model, start) {
            object.label = label;
        }
        let next = Position::new(start.paragraph, start.offset + crate::OBJECT.len_utf8());
        let label = Phrase::new("Вставка поля", "Insert field");
        Ok(WriterTransaction::single(label, put(&object)).select(Selection::caret(next)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParagraphId, WriterSession, properties::Property};

    #[test]
    fn a_field_takes_its_value_and_updates_later() {
        let mut document = Document::from_lines(["Автор: "]);
        document.properties.set(Property::Author, "Ира");
        let mut session = WriterSession::new(document);
        let end = Position::new(ParagraphId(0), "Автор: ".len());
        let edit = session
            .model()
            .insert_field(&Selection::caret(end), "AUTHOR");
        session.commit(edit.unwrap()).unwrap();
        let line = |session: &WriterSession| session.model().paragraphs()[0].content.line();
        assert_eq!(line(&session), "Автор: Ира");
        session.brief(|document| document.properties.set(Property::Author, "Оля"));
        let edit = session.model().refresh_fields().unwrap();
        session.commit(edit).unwrap();
        assert_eq!(line(&session), "Автор: Оля");
        let start = Selection::caret(end);
        let outside = session
            .model()
            .insert_field(&start, "INCLUDETEXT \"/etc/passwd\"");
        assert_eq!(outside.unwrap_err(), EditError::UnknownField);
    }
}
