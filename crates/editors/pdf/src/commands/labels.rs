//! Колонтитулы — текстовые пометки в координатах видимой страницы.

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
    /// Явная замена ранее проставленных номеров вместо добавления надписей.
    pub renumber: bool,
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
            renumber: false,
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
        let number = match self.number(offset)? {
            None => String::new(),
            Some(n) => self.format(n)?,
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

    fn number(&self, offset: usize) -> Result<Option<u32>, EditError> {
        if self.numbering == Numbering::None {
            return Ok(None);
        }
        let offset = u32::try_from(offset).map_err(|_| OVERFLOW)?;
        self.start.checked_add(offset).map(Some).ok_or(OVERFLOW)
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
        if label.renumber && label.numbering == Numbering::None {
            return Err(EditError::InvalidLabel(Phrase::new(
                "для перенумерации выберите формат номера",
                "choose a numbering format to renumber pages",
            )));
        }
        let mut ids = (!label.renumber)
            .then(|| self.annotation_ids())
            .into_iter()
            .flatten();
        let mut seen = vec![false; if label.renumber { pages.len() } else { 0 }];
        let mut operations = Vec::with_capacity(pages.len());
        for (offset, page) in pages.enumerate() {
            let sheet = &self.pages[page];
            let style = TextBox {
                size: 10.0,
                turns: 0,
                page_number: label.number(offset)?,
            };
            let contents = label.text(offset)?;
            let (width, height) = style.single_line(&contents);
            let rect = label.place(sheet, width, height)?;
            if label.renumber {
                let previous = label.previous(sheet, &mut seen)?;
                if previous.contents == contents {
                    continue;
                }
                let mut annotation = Box::new(previous.clone());
                annotation.rect = rect;
                annotation.contents = contents;
                annotation.body = Body::Text(style);
                annotation.origin = None;
                sheet.fit(&mut annotation)?;
                operations.push(Operation::SetAnnotation { page, annotation });
                continue;
            }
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
        let name = if label.renumber {
            Phrase::new("Перенумерация страниц", "Renumber pages")
        } else {
            Phrase::new("Колонтитулы", "Headers and footers")
        };
        Ok(PdfTransaction::new(name, operations))
    }
}

const MISMATCH: EditError = EditError::InvalidLabel(Phrase::new(
    "нужен полный набор номеров RustOffice без повторов с тем же шаблоном и положением",
    "a complete set of unique RustOffice numbers with the same format and position is required",
));

impl PageLabel {
    /// По одному ранее созданному номеру на страницу. Индекс в seen берём из
    /// самого номера до перестановки. Разных индексов должно быть ровно столько
    /// же, сколько страниц в диапазоне, поэтому пропуски невозможны.
    fn previous<'a>(
        &self,
        sheet: &'a crate::Page,
        seen: &mut [bool],
    ) -> Result<&'a Annotation, EditError> {
        let mut selected = None;
        // При записи координаты PDF округляются до тысячных долей единицы.
        let near = |a: f32, b: f32| (a - b).abs() <= 0.02;
        for mark in &sheet.annotations {
            if mark.kind != AnnotationKind::TextBox {
                continue;
            }
            let frame = mark.rect;
            let Ok(position) = self.place(sheet, frame.width, frame.height) else {
                continue;
            };
            if !near(frame.x, position.x) || !near(frame.y, position.y) {
                continue;
            }
            // Также отказываем, если на месте номера лежит обычный FreeText.
            let Body::Text(style) = &mark.body else {
                return Err(MISMATCH);
            };
            let number = style.page_number.ok_or(MISMATCH)?;
            let offset = number.checked_sub(self.start).ok_or(MISMATCH)? as usize;
            let slot = seen.get_mut(offset).ok_or(MISMATCH)?;
            if *slot
                || selected.is_some()
                || !mark.author.is_empty()
                || mark.color != [0; 3]
                || style.turns != 0
                || !near(style.size, 10.0)
                || mark.contents != self.text(offset)?
            {
                return Err(MISMATCH);
            }
            let (width, height) = style.single_line(&mark.contents);
            if !near(frame.width, width) || !near(frame.height, height) {
                return Err(MISMATCH);
            }
            *slot = true;
            selected = Some(mark);
        }
        selected.ok_or(MISMATCH)
    }
}
