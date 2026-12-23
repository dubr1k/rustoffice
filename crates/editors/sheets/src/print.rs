//! Как лист ложится на бумагу: область, поля, масштаб, повтор заголовков.

mod band;
mod notation;

use std::collections::BTreeSet;

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_i18n::Phrase;

use crate::{EditError, Operation, SheetsTransaction, Workbook};

pub use band::{BandFields, BandRun, band_sections};

const LABEL: Phrase = Phrase::new("Параметры печати", "Print settings");

/// Бумага, которую знает Excel. Размер в пунктах, лист стоит вертикально.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    /// Номер в файле.
    pub code: u32,
    pub name: &'static str,
    pub width: f64,
    pub height: f64,
}

const fn mm(code: u32, name: &'static str, width: f64, height: f64) -> Paper {
    Paper {
        code,
        name,
        width: width / 25.4 * 72.0,
        height: height / 25.4 * 72.0,
    }
}

impl Paper {
    pub const A4: u32 = 9;
    pub const ALL: [Self; 10] = [
        mm(8, "A3", 297.0, 420.0),
        mm(9, "A4", 210.0, 297.0),
        mm(11, "A5", 148.0, 210.0),
        mm(70, "A6", 105.0, 148.0),
        mm(12, "B4", 257.0, 364.0),
        mm(13, "B5", 182.0, 257.0),
        mm(1, "Letter", 215.9, 279.4),
        mm(5, "Legal", 215.9, 355.6),
        mm(7, "Executive", 184.15, 266.7),
        mm(3, "Tabloid", 279.4, 431.8),
    ];

    pub fn of(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|paper| paper.code == code)
    }

    pub fn named(name: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|paper| paper.name.eq_ignore_ascii_case(name.trim()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PrintScale {
    /// От 10 до 400.
    Percent(u32),
    /// Не больше стольких страниц в ширину и в высоту. Ноль — сколько выйдет.
    Fit { wide: u32, tall: u32 },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PrintSetup {
    /// Номер бумаги. Незнакомый сохраняется, а показывается как A4.
    pub paper: u32,
    pub is_landscape: bool,
    /// Поля в дюймах: слева, справа, сверху, снизу, затем расстояния от края
    /// листа до верхнего и нижнего колонтитула.
    pub margins: [f64; 6],
    pub scale: PrintScale,
    /// По горизонтали и по вертикали.
    pub is_centered: [bool; 2],
    pub has_grid: bool,
    /// Буквы столбцов и номера строк.
    pub has_headings: bool,
    /// Страницы идут сначала вправо, а потом вниз.
    pub goes_across: bool,
    /// Колонтитулы в записи Excel: `&LОтчёт&R&P из &N`.
    pub header: String,
    pub footer: String,
    /// Печатаемые области, каждая со своей страницы. Пусто — весь лист.
    pub areas: Vec<Range>,
    /// Первая и последняя строка, которые повторяются на каждой странице.
    pub title_rows: Option<(u32, u32)>,
    pub title_columns: Option<(u32, u32)>,
    /// Строки и столбцы, с которых начинается новая страница.
    pub row_breaks: BTreeSet<u32>,
    pub column_breaks: BTreeSet<u32>,
}

impl Default for PrintSetup {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            is_landscape: false,
            margins: [0.7, 0.7, 0.75, 0.75, 0.3, 0.3],
            scale: PrintScale::Percent(100),
            is_centered: [false; 2],
            has_grid: false,
            has_headings: false,
            goes_across: false,
            header: String::new(),
            footer: String::new(),
            areas: Vec::new(),
            title_rows: None,
            title_columns: None,
            row_breaks: BTreeSet::new(),
            column_breaks: BTreeSet::new(),
        }
    }
}

impl PrintSetup {
    /// Пределы Excel.
    pub const SCALE: std::ops::RangeInclusive<u32> = 10..=400;
    pub const MAX_BAND: usize = 255;
    pub const MAX_BREAKS: usize = 1026;
    const MAX_FIT: u32 = 32_767;
    const MAX_AREAS: usize = 256;
    /// Наименьшая область листа между полями в дюймах.
    const LEAST: f64 = 0.5;

    /// Ширина и высота листа в пунктах с учётом ориентации.
    pub fn size(&self) -> (f64, f64) {
        let paper = Paper::of(self.paper).unwrap_or(Paper::ALL[1]);
        match self.is_landscape {
            true => (paper.height, paper.width),
            false => (paper.width, paper.height),
        }
    }

    fn check(&self) -> Result<(), Phrase> {
        let is_length = |value: &f64| (0.0..=50.0).contains(value);
        let (width, height) = self.size();
        let [left, right, top, bottom, ..] = self.margins;
        if !self.margins.iter().all(is_length)
            || width / 72.0 - left - right < Self::LEAST
            || height / 72.0 - top - bottom < Self::LEAST
        {
            return Err(Phrase::new(
                "Поля не оставляют на листе места",
                "The margins leave no room on the page",
            ));
        }
        let is_scale = match self.scale {
            PrintScale::Percent(percent) => Self::SCALE.contains(&percent),
            PrintScale::Fit { wide, tall } => {
                wide.max(tall) <= Self::MAX_FIT && (wide > 0 || tall > 0)
            }
        };
        if !is_scale {
            return Err(Phrase::new(
                "Масштаб печати: от 10 до 400 % или число страниц в ширину и в высоту",
                "Print scale: from 10 to 400 % or the number of pages wide and tall",
            ));
        }
        for band in [&self.header, &self.footer] {
            let is_bad = |symbol: char| symbol.is_control() && symbol != '\n';
            if band.chars().count() > Self::MAX_BAND || band.contains(is_bad) {
                return Err(Phrase::new(
                    "Колонтитул вмещает до 255 знаков",
                    "A header or footer holds up to 255 characters",
                ));
            }
        }
        let is_range = |range: &Range| range.end.row < MAX_ROWS && range.end.column < MAX_COLUMNS;
        if self.areas.len() > Self::MAX_AREAS || !self.areas.iter().all(is_range) {
            return Err(Phrase::new(
                "Область печати выходит за пределы листа",
                "The print area goes outside the sheet",
            ));
        }
        let is_lines = |lines: Option<(u32, u32)>, limit: u32| {
            lines.is_none_or(|(first, last)| first <= last && last < limit)
        };
        if !is_lines(self.title_rows, MAX_ROWS) || !is_lines(self.title_columns, MAX_COLUMNS) {
            return Err(Phrase::new(
                "Повторяемые строки или столбцы заданы неверно",
                "The repeated rows or columns are wrong",
            ));
        }
        let is_breaks = |breaks: &BTreeSet<u32>, limit: u32| {
            breaks.len() <= Self::MAX_BREAKS
                && breaks.first().is_none_or(|first| *first > 0)
                && breaks.last().is_none_or(|last| *last < limit)
        };
        if !is_breaks(&self.row_breaks, MAX_ROWS) || !is_breaks(&self.column_breaks, MAX_COLUMNS) {
            return Err(Phrase::new(
                "Разрыв страницы не может стоять перед первой строкой или столбцом, всего их до 1026",
                "A page break cannot stand before the first row or column, 1026 of them at most",
            ));
        }
        Ok(())
    }

    /// Следует за вставкой и удалением строк и столбцов.
    pub(crate) fn follow(&mut self, edit: StructureEdit) {
        let areas = self.areas.iter();
        self.areas = areas.filter_map(|range| edit.range(*range)).collect();
        let (titles, breaks) = match edit.is_rows() {
            true => (&mut self.title_rows, &mut self.row_breaks),
            false => (&mut self.title_columns, &mut self.column_breaks),
        };
        *titles = titles.and_then(|(first, last)| {
            let cell = |line: u32| match edit.is_rows() {
                true => Cell::new(line, 0),
                false => Cell::new(0, line),
            };
            let moved = edit.range(Range::new(cell(first), cell(last)))?;
            Some(match edit.is_rows() {
                true => (moved.start.row, moved.end.row),
                false => (moved.start.column, moved.end.column),
            })
        });
        *breaks = std::mem::take(breaks)
            .into_iter()
            .filter_map(|line| edit.index(line))
            .filter(|line| *line > 0)
            .collect();
    }
}

impl Workbook {
    /// Записывает параметры печати листа целиком.
    pub fn set_print(
        &self,
        sheet: SheetId,
        print: PrintSetup,
    ) -> Result<SheetsTransaction, EditError> {
        print.check().map_err(EditError::Rule)?;
        let known = self.layout(sheet).map(|layout| &layout.print);
        if known.is_none() {
            return Err(EditError::Book(ro_calc::BookError::UnknownSheet));
        }
        let operations = match known == Some(&print) {
            true => Vec::new(),
            false => vec![Operation::SetPrint {
                sheet,
                print: Box::new(print),
            }],
        };
        Ok(SheetsTransaction::new(LABEL, operations))
    }

    pub(crate) fn apply_print(
        &mut self,
        sheet: SheetId,
        print: &PrintSetup,
    ) -> Result<Operation, EditError> {
        let known = &mut self.sheet_layout(sheet)?.print;
        let print = Box::new(std::mem::replace(known, print.clone()));
        Ok(Operation::SetPrint { sheet, print })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_follow_inserted_rows() {
        let mut setup = PrintSetup {
            areas: vec![Range::new(Cell::new(1, 0), Cell::new(9, 3))],
            title_rows: Some((1, 2)),
            row_breaks: [5].into(),
            ..PrintSetup::default()
        };
        setup.follow(StructureEdit::InsertRows { at: 0, count: 2 });
        assert_eq!(setup.areas[0].start.row, 3);
        assert_eq!(setup.title_rows, Some((3, 4)));
        assert_eq!(setup.row_breaks, [7].into());
        setup.follow(StructureEdit::DeleteRows { at: 0, count: 5 });
        assert_eq!(setup.title_rows, None);
        assert_eq!(setup.areas[0].start.row, 0);
    }

    #[test]
    fn page_must_have_room() {
        let mut setup = PrintSetup::default();
        assert!(setup.check().is_ok());
        setup.margins[0] = 8.0;
        assert!(setup.check().is_err());
        setup.margins[0] = 0.7;
        setup.scale = PrintScale::Percent(5);
        assert!(setup.check().is_err());
    }
}
