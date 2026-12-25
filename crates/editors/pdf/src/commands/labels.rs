//! Колонтитулы — текстовые пометки в координатах видимой страницы.

use std::collections::HashSet;
use std::fmt::Alignment;
use std::ops::Range;

use ro_i18n::Phrase;

use crate::{
    Annotation, AnnotationId, AnnotationKind, Body, Document, EditError, Operation, PdfTransaction,
    Rect, TextBox,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbering {
    None,
    Decimal,
    RomanUpper,
    RomanLower,
    LettersUpper,
    LettersLower,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageLabel {
    pub top: bool,
    pub align: Alignment,
    /// От верхнего или нижнего края в пунктах. Без значения — до 18 пт.
    pub edge_margin: Option<f32>,
    /// От левого либо правого края в пунктах. Для центра не задаётся.
    pub side_margin: Option<f32>,
    pub start: u32,
    pub numbering: Numbering,
    /// Минимальное число десятичных цифр. Значащие цифры не обрезаются.
    pub digits: u8,
    pub prefix: String,
    pub suffix: String,
}

impl Default for PageLabel {
    fn default() -> Self {
        Self {
            top: false,
            align: Alignment::Center,
            edge_margin: None,
            side_margin: None,
            start: 1,
            numbering: Numbering::Decimal,
            digits: 1,
            prefix: String::new(),
            suffix: String::new(),
        }
    }
}

const OVERFLOW: EditError = EditError::InvalidLabel(Phrase::new(
    "последний номер больше 4294967295",
    "the last number exceeds 4294967295",
));

impl PageLabel {
    /// Расстояния до внешней рамки надписи на видимой странице.
    /// Автоматические отступы уменьшаются на узких страницах, явные — нет.
    fn place(&self, sheet: &crate::Page, width: f32, height: f32) -> Result<Rect, EditError> {
        let horizontal = sheet.width - width;
        let vertical = sheet.height - height;
        if horizontal < 0.0 || vertical < 0.0 {
            return Err(EditError::TextTooLong);
        }
        let edge = self.edge_margin.unwrap_or(18.0_f32.min(vertical / 2.0));
        let side = self.side_margin.unwrap_or(18.0_f32.min(horizontal / 2.0));
        if !(0.0..=vertical).contains(&edge) || !(0.0..=horizontal).contains(&side) {
            return Err(EditError::InvalidLabel(Phrase::new(
                "с такими отступами колонтитул выходит за край страницы",
                "these margins put the header or footer outside the page",
            )));
        }
        let x = match self.align {
            Alignment::Left => side,
            Alignment::Right => horizontal - side,
            Alignment::Center if self.side_margin.is_none() => horizontal / 2.0,
            Alignment::Center => {
                return Err(EditError::InvalidLabel(Phrase::new(
                    "для бокового отступа выберите выравнивание слева или справа",
                    "select left or right alignment for a side margin",
                )));
            }
        };
        let y = if self.top { edge } else { vertical - edge };
        Ok(Rect::new(x, y, width, height))
    }

    /// Номер отсчитывается с начала выбранного диапазона, а не с начала файла.
    pub fn text(&self, offset: usize) -> Result<String, EditError> {
        if self.prefix.contains(['\n', '\r']) || self.suffix.contains(['\n', '\r']) {
            return Err(EditError::InvalidLabel(Phrase::new(
                "колонтитул должен занимать одну строку",
                "a header or footer must be a single line",
            )));
        }
        let number = if self.numbering == Numbering::None {
            String::new()
        } else {
            let offset = u32::try_from(offset).map_err(|_| OVERFLOW)?;
            let n = self.start.checked_add(offset).ok_or(OVERFLOW)?;
            self.format(n)?
        };
        let text = format!("{}{number}{}", self.prefix, self.suffix);
        if text.trim().is_empty() {
            return Err(EditError::InvalidLabel(Phrase::new(
                "введите текст колонтитула или выберите нумерацию",
                "enter header or footer text or select numbering",
            )));
        }
        Ok(text)
    }

    fn format(&self, n: u32) -> Result<String, EditError> {
        use Numbering::*;
        match self.numbering {
            None => Ok(String::new()),
            Decimal => {
                if !(1..=10).contains(&self.digits) {
                    return Err(EditError::InvalidLabel(Phrase::new(
                        "количество цифр должно быть от 1 до 10",
                        "the digit count must be between 1 and 10",
                    )));
                }
                let width = usize::from(self.digits);
                Ok(format!("{n:0width$}"))
            }
            RomanUpper | RomanLower => {
                if !(1..=3999).contains(&n) {
                    return Err(EditError::InvalidLabel(Phrase::new(
                        "римские номера должны быть от 1 до 3999",
                        "Roman numerals must be between 1 and 3999",
                    )));
                }
                let mut value = roman(n);
                if self.numbering == RomanLower {
                    value.make_ascii_lowercase();
                }
                Ok(value)
            }
            LettersUpper | LettersLower => {
                if n == 0 {
                    return Err(EditError::InvalidLabel(Phrase::new(
                        "буквенная нумерация начинается с 1",
                        "alphabetic numbering starts at 1",
                    )));
                }
                let first = if self.numbering == LettersLower {
                    b'a'
                } else {
                    b'A'
                };
                let mut output = String::new();
                let mut value = n;
                while value > 0 {
                    value -= 1;
                    output.insert(0, char::from(first + (value % 26) as u8));
                    value /= 26;
                }
                Ok(output)
            }
        }
    }
}

fn roman(mut n: u32) -> String {
    let mut output = String::new();
    for (value, letters) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value {
            n -= value;
            output.push_str(letters);
        }
    }
    output
}

impl Document {
    /// Подготавливает все надписи сразу. Если хотя бы одна не помещается,
    /// документ останется без изменений. После добавления это обычные FreeText.
    pub fn add_page_labels(
        &self,
        pages: Range<usize>,
        label: &PageLabel,
    ) -> Result<PdfTransaction, EditError> {
        if pages.is_empty() || pages.end > self.pages.len() {
            return Err(EditError::InvalidLabel(Phrase::new(
                "проверьте диапазон страниц для колонтитулов",
                "check the page range for headers and footers",
            )));
        }
        if let Some(reason) = self.read_only {
            return Err(EditError::ReadOnly(reason));
        }
        // Операции ещё не применены, поэтому следующий номер не ищем заново
        // для каждой страницы. В конце участка участника используем пробелы.
        let used: HashSet<_> = self
            .pages
            .iter()
            .flat_map(|page| &page.annotations)
            .map(|mark| mark.id.0)
            .filter(|id| self.lane.owns(*id))
            .collect();
        let range = self.lane.range();
        let first = used.iter().max().map_or(range.start, |last| last + 1);
        let mut ids = (first..range.end)
            .chain(range.start..first)
            .filter(|id| *id != 0 && !used.contains(id));
        let style = TextBox {
            size: 10.0,
            turns: 0,
        };
        let mut operations = Vec::with_capacity(pages.len());
        for (offset, page) in pages.enumerate() {
            let sheet = &self.pages[page];
            let contents = label.text(offset)?;
            let (width, height) = style.single_line(&contents);
            let rect = label.place(sheet, width, height)?;
            let id = ids.next().ok_or(EditError::InvalidLabel(Phrase::new(
                "не осталось свободных номеров пометок",
                "no annotation IDs are available",
            )))?;
            let mut annotation = Annotation {
                id: AnnotationId(id),
                kind: AnnotationKind::TextBox,
                rect,
                contents,
                author: String::new(),
                body: Body::Text(style),
                color: [0; 3],
                origin: None,
            };
            sheet.fit(&mut annotation)?;
            operations.push(Operation::AddAnnotation {
                page,
                index: sheet.annotations.len(),
                annotation,
            });
        }
        let name = Phrase::new("Колонтитулы", "Headers and footers");
        Ok(PdfTransaction::new(name, operations))
    }
}
