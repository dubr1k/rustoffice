//! Подписи к рисункам, таблицам и формулам: слово и номер по порядку.

use ro_i18n::Phrase;

use super::style::built_in;
use super::{Code, refresh};
use crate::{
    Document, EditError, Fragment, InlineObject, Operation, Paragraph, ParagraphId, Place,
    Position, Selection, TextFormat, WriterTransaction,
};

/// Слова, с которых начинается подпись.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionKind {
    Figure,
    Table,
    Equation,
}

impl CaptionKind {
    pub const ALL: [Self; 3] = [Self::Figure, Self::Table, Self::Equation];

    pub fn title(self) -> Phrase {
        match self {
            Self::Figure => Phrase::new("Рисунок", "Figure"),
            Self::Table => Phrase::new("Таблица", "Table"),
            Self::Equation => Phrase::new("Формула", "Equation"),
        }
    }
}

/// Новая подпись.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caption {
    /// Слово перед номером. Подписи с разными словами нумеруются отдельно.
    pub label: String,
    /// Текст после номера. Может быть пустым.
    pub text: String,
    /// Поставить над абзацем. Подпись таблицы всегда стоит над ней.
    pub is_above: bool,
}

/// Длиннее слово подписи не бывает нужно.
const MAX_LABEL: usize = 60;
const MAX_TEXT: usize = 4096;

/// Слово счётчика в коде поля. Пробелы Word заменяет подчёркиванием.
pub(super) fn counter(label: &str) -> String {
    label.split_whitespace().collect::<Vec<_>>().join("_")
}

impl Document {
    /// Ставит подпись под абзацем с курсором, а у таблицы — над ней.
    pub fn insert_caption(
        &self,
        selection: &Selection,
        caption: &Caption,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let (label, text) = (caption.label.trim(), caption.text.trim());
        let is_word = |symbol: char| symbol.is_alphanumeric() || " _-.".contains(symbol);
        if !label.starts_with(char::is_alphabetic)
            || !label.chars().all(is_word)
            || label.chars().count() > MAX_LABEL
            || text.len() > MAX_TEXT
            || text.contains(char::is_control)
        {
            return Err(EditError::Structure(Phrase::new(
                "Подпись начинается со слова до 60 букв, а её текст занимает одну строку",
                "A caption starts with a word of up to 60 letters and its text takes one line",
            )));
        }
        let (start, _) = self.ordered(selection);
        let index = self.index_of(start.paragraph)?;
        let near = &self.paragraphs()[index];
        let (at, place, is_above) = match near.place {
            Place::Body => {
                let at = if caption.is_above { index } else { index + 1 };
                (at, Place::Body, caption.is_above)
            }
            Place::Cell { table, .. } => {
                let number = table as usize;
                let own = self.tables.get(number).ok_or(EditError::InvalidFragment)?;
                (self.table_start(number), own.place, true)
            }
        };
        let mut steps = Vec::new();
        let id = ParagraphId(self.next_id);
        let mut paragraph = Paragraph::new(id, "");
        paragraph.place = place;
        paragraph.style = Some(built_in(self, "caption", &mut steps));
        // Подпись над таблицей не остаётся одна внизу страницы.
        paragraph.format.keep_with_next = is_above.then_some(true);
        let format = TextFormat::default();
        let mut content = Fragment::plain(&format!("{label} "), format.clone());
        let code = format!("SEQ {} \\* ARABIC", counter(label));
        content.push_object(InlineObject::field(code, "1"), format.clone());
        let sign = self.surroundings.language.pick(" — ", ". ");
        if !text.is_empty() {
            content.push_text(&format!("{sign}{text}"), format);
        }
        let caret = Position::new(id, content.len());
        paragraph.content = content;
        steps.push(Operation::Insert {
            index: at,
            paragraph: Box::new(paragraph),
        });
        // Номера следующих подписей и ссылки на них сдвигаются.
        let mut model = self.clone();
        refresh::apply(&mut model, &steps)?;
        steps.extend(refresh::recalculate(&mut model)?);
        let label = Phrase::new("Подпись", "Caption");
        Ok(WriterTransaction::new(label, steps).select(Selection::caret(caret)))
    }
}

impl Document {
    /// Первый абзац таблицы вместе с вложенными в неё.
    fn table_start(&self, number: usize) -> usize {
        let is_own = |own: &Paragraph| {
            let mut place = own.place;
            while let Place::Cell { table, .. } = place {
                if table as usize == number {
                    return true;
                }
                let outer = self.tables.get(table as usize);
                place = outer.map_or(Place::Body, |outer| outer.place);
            }
            false
        };
        let start = self.paragraphs().iter().position(is_own);
        start.unwrap_or(self.paragraphs().len())
    }
}

/// Место номера в подписи и слово его счётчика.
pub(super) fn number_of(content: &Fragment) -> Option<(usize, String)> {
    let places = content.text().match_indices(crate::OBJECT);
    let mut objects = content.objects().iter().zip(places);
    objects.find_map(|(object, (at, _))| {
        let code = Code::parse(object.code()?);
        let name = code.words.first().filter(|_| code.name == "SEQ")?;
        Some((at, name.clone()))
    })
}
