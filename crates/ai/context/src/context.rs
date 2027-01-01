//! Снимок выделения. Кроме него, из документа ничего не передаётся.

use ro_calc::{CellKey, Range};
use ro_commands::{CommandError, Item, read, selected};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::{Language, Localize, localized_error, tr};
use ro_session::{DocumentId, Revision};

/// Наибольший размер фрагмента в знаках. Больше не помещается в память
/// небольших локальных моделей, а молча обрезать текст нельзя.
pub const LIMIT: usize = 30_000;

/// Абзац, ячейка, фигура, строка или распознанное слово.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub at: String,
    /// Роль в документе: уровень заголовка, вид фигуры, уверенность OCR.
    pub note: Option<String>,
    pub text: String,
}

/// Согласованный фрагмент одного документа в одной ревизии.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    pub kind: DocumentKind,
    document: DocumentId,
    revision: Revision,
    /// Адреса, внутри которых разрешены правки.
    pub scope: Vec<String>,
    pub parts: Vec<Part>,
    /// Сколько ячеек скрытых строк и столбцов осталось за пределами запроса.
    pub hidden: usize,
    /// Документ можно менять, а не только спрашивать о нём.
    pub is_editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextError {
    /// В выделении нет текста, например скан ещё не распознан.
    Nothing,
    TooLarge,
    Unknown(CommandError),
}

/// Можно ли применить к документу ответ, полученный для этого снимка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Ревизия та же.
    Current,
    /// Документ меняли, но выделенный фрагмент прежний. Правки нужно
    /// проверить и показать заново.
    Moved,
    /// Изменился сам фрагмент.
    Changed,
    /// Это другой документ.
    Foreign,
}

impl Context {
    /// Снимок текущего выделения.
    pub fn of_selection(document: &OpenDocument) -> Result<Self, ContextError> {
        Self::of(document, selected(document))
    }

    pub fn of(document: &OpenDocument, scope: Vec<String>) -> Result<Self, ContextError> {
        let mut context = Self {
            kind: document.kind(),
            document: document.id(),
            revision: document.revision(),
            scope,
            parts: Vec::new(),
            hidden: 0,
            is_editable: document.read_only().is_none(),
        };
        let mut size = 0;
        for at in &context.scope {
            let hidden = parts(document, at, &mut |part| {
                size += part.size();
                if size > LIMIT {
                    return false;
                }
                context.parts.push(part);
                true
            });
            context.hidden += hidden.map_err(ContextError::Unknown)?;
            // Приёмник останавливает один адрес. Не начинаем обход следующего,
            // если превышен предел для всего выделения.
            if size > LIMIT {
                return Err(ContextError::TooLarge);
            }
        }
        if let [at] = context.scope.as_slice() {
            let blanks = empty_cells(document, at);
            // Список пустых адресов не должен вытеснить данные выделения.
            if blanks.iter().map(Part::size).sum::<usize>() <= LIMIT - size {
                context.parts.extend(blanks);
            }
        }
        // В пустую ячейку или абзац текст ещё предстоит написать, а странице
        // PDF без текста сначала нужно распознавание.
        let is_blank = context.parts.iter().all(|part| part.text.trim().is_empty());
        if context.scope.is_empty() || (context.kind == DocumentKind::Pdf && is_blank) {
            return Err(ContextError::Nothing);
        }
        Ok(context)
    }

    /// Тот же фрагмент в нынешнем состоянии документа.
    pub fn refreshed(&self, document: &OpenDocument) -> Result<Self, ContextError> {
        Self::of(document, self.scope.clone())
    }

    pub fn freshness(&self, document: &OpenDocument) -> Freshness {
        if self.document != document.id() {
            return Freshness::Foreign;
        }
        if self.is_current(document) {
            return Freshness::Current;
        }
        match self.refreshed(document) {
            Ok(other) if other.parts == self.parts => Freshness::Moved,
            _ => Freshness::Changed,
        }
    }

    /// Документ не меняли с тех пор, как собран фрагмент.
    pub fn is_current(&self, document: &OpenDocument) -> bool {
        self.document == document.id() && self.revision == document.revision()
    }

    /// Размер текста в знаках.
    pub fn size(&self) -> usize {
        self.parts
            .iter()
            .map(|part| part.text.chars().count())
            .sum()
    }

    /// Фрагмент в том виде, в котором его получит модель.
    pub fn text(&self) -> String {
        let lines = self.parts.iter().map(|part| {
            let note = part.note.as_ref();
            let note = note.map(|note| format!(" ({note})")).unwrap_or_default();
            format!("[{}]{note} {}\n", part.at, part.text)
        });
        lines.collect()
    }
}

/// Обходит части по адресу, пока приёмник их берёт. Возвращает число скрытых
/// ячеек.
pub(crate) fn parts(
    document: &OpenDocument,
    at: &str,
    sink: &mut dyn FnMut(Part) -> bool,
) -> Result<usize, CommandError> {
    let mut hidden = 0;
    // Числа и формулы передаются в одной записи независимо от языка окна.
    read(document, Some(at), Language::English, &mut |item| {
        if is_hidden(document, &item) {
            hidden += 1;
            return true;
        }
        describe(item).is_none_or(&mut *sink)
    })?;
    Ok(hidden)
}

impl Part {
    pub(crate) fn size(&self) -> usize {
        // Context::text добавляет «[адрес] текст» с переводом строки и,
        // при наличии пометки, ещё один пробел и две круглые скобки.
        let note = self
            .note
            .as_ref()
            .map_or(0, |text| text.chars().count() + 3);
        self.at.chars().count() + note + self.text.chars().count() + 4
    }
}

fn describe(item: Item) -> Option<Part> {
    let text_of = |name: &str| item.details.get(name).and_then(|value| value.as_str());
    let number_of = |name: &str| item.details.get(name).and_then(|value| value.as_f64());
    let mut text = item.text.clone();
    let note = match &*item.kind {
        // Название слайда повторяет его заголовок.
        "slide" => return None,
        "paragraph" => match (number_of("heading"), text_of("list")) {
            (Some(level), _) => Some(format!("heading {level}")),
            (None, Some(_)) => Some("list item".to_owned()),
            _ if item.details.contains_key("cell") => Some("table cell".to_owned()),
            _ => None,
        },
        "cell" => {
            if let Some(formula) = text_of("formula") {
                text = format!("{formula} → {text}");
            }
            None
        }
        "line" => None,
        "recognized" => {
            let confidence = number_of("confidence").unwrap_or_default();
            // Уверенное слово читается как обычный текст, внимание — на остальных.
            Some(match item.details.contains_key("doubtful") {
                true => format!("recognized, doubtful, confidence {confidence:.0} %"),
                false => "recognized".to_owned(),
            })
        }
        kind => Some(text_of("placeholder").unwrap_or(kind).to_owned()),
    };
    if let Some(rows) = item.details.get("table").and_then(|table| table.as_array()) {
        let cells = |row: &serde_json::Value| {
            let cells = row.as_array().into_iter().flatten();
            let cells: Vec<&str> = cells.filter_map(|cell| cell.as_str()).collect();
            cells.join(" | ")
        };
        text = rows.iter().map(cells).collect::<Vec<_>>().join(" / ");
    }
    Some(Part {
        at: item.at,
        note,
        text,
    })
}

/// В небольшом выделении указываем модели точные адреса для заполнения.
/// Большие диапазоны читаются по занятым ячейкам без перебора пустот.
fn empty_cells(document: &OpenDocument, at: &str) -> Vec<Part> {
    const MAX_CELLS: u64 = 60;
    let OpenDocument::Sheets(opened) = document else {
        return Vec::new();
    };
    let book = opened.session.model();
    let Some((sheet, range)) = book
        .first_sheet()
        .and_then(|first| book.parse_range(at, first))
    else {
        return Vec::new();
    };
    if u64::from(range.rows()) * u64::from(range.columns()) > MAX_CELLS {
        return Vec::new();
    }
    let Some(layout) = book.layout(sheet) else {
        return Vec::new();
    };
    range
        .cells()
        .filter_map(|cell| {
            if !book.range_is_visible(sheet, Range::cell(cell)) || layout.merged_at(cell).is_some()
            {
                return None;
            }
            let key = CellKey::new(sheet, cell);
            let view = book.book.view(key);
            if !view.value.is_blank() || view.formula.is_some() || view.spilled_from.is_some() {
                return None;
            }
            Some(Part {
                at: book.address(key),
                note: Some("empty".into()),
                text: String::new(),
            })
        })
        .collect()
}

/// Скрытые строки и столбцы пользователь не видит и мог о них забыть.
fn is_hidden(document: &OpenDocument, item: &Item) -> bool {
    let OpenDocument::Sheets(opened) = document else {
        return false;
    };
    let book = opened.session.model();
    let place = book
        .first_sheet()
        .and_then(|first| book.parse_range(&item.at, first));
    !place.is_some_and(|(sheet, range)| book.range_is_visible(sheet, range))
}

impl Localize for ContextError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Nothing => language
                .pick(
                    "в выделении нет текста, скан сначала нужно распознать",
                    "the selection has no text, a scan must be recognized first",
                )
                .to_owned(),
            Self::TooLarge => tr!(
                language,
                "выделено больше {LIMIT} знаков, выберите часть",
                "more than {LIMIT} characters are selected, choose a part"
            ),
            Self::Unknown(error) => error.localize(language),
        }
    }
}

localized_error!(ContextError);

#[cfg(test)]
mod tests {
    use super::*;
    use ro_documents::OpenOptions;

    #[test]
    fn size_matches_rendered_characters_with_addresses_and_notes() {
        let document = OpenDocument::open(b"text\n".as_slice(), &OpenOptions::default()).unwrap();
        let mut context = Context::of(&document, vec!["1".into()]).unwrap();
        context.parts = vec![
            Part {
                at: "Лист1!A2".into(),
                note: None,
                text: "Книжка".into(),
            },
            Part {
                at: "2/w1".into(),
                note: Some("recognized".into()),
                text: "счёт".into(),
            },
        ];
        for part in &context.parts {
            let only = Context {
                parts: vec![part.clone()],
                ..context.clone()
            };
            assert_eq!(part.size(), only.text().chars().count());
        }
    }

    #[test]
    fn stop_reading_after_first_oversized_fragment() {
        let source = format!("{}\n", "я".repeat(LIMIT));
        let document = OpenDocument::open(source.as_bytes(), &OpenOptions::default()).unwrap();
        assert_eq!(
            Context::of(&document, vec!["1".into(), "9999".into()]),
            Err(ContextError::TooLarge)
        );
    }
}
