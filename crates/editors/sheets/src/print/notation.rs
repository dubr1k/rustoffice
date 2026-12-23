//! Запись областей, повторяемых строк и разрывов для панели и команд.

use std::collections::BTreeSet;

use ro_calc::{MAX_COLUMNS, MAX_ROWS, Range, column_name};

use super::PrintSetup;
use crate::SheetLine;

fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
}

/// Строки `1:2` или столбцы `A:B`. Одно имя означает одну строку или столбец.
fn lines(text: &str, line: SheetLine) -> Option<(u32, u32)> {
    let text = match text.contains(':') {
        true => text.to_owned(),
        false => format!("{text}:{text}"),
    };
    let range = Range::parse(&text)?;
    match line {
        SheetLine::Rows => {
            (range.columns() == MAX_COLUMNS).then_some((range.start.row, range.end.row))
        }
        SheetLine::Columns => {
            (range.rows() == MAX_ROWS).then_some((range.start.column, range.end.column))
        }
    }
}

fn name(index: u32, line: SheetLine) -> String {
    match line {
        SheetLine::Rows => (index + 1).to_string(),
        SheetLine::Columns => column_name(index),
    }
}

fn join(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(",")
}

/// `None` у функций `with_*` означает непонятную запись. Пустая строка убирает
/// заданное.
impl PrintSetup {
    pub fn area_text(&self) -> String {
        join(self.areas.iter().map(Range::to_string))
    }

    /// `A1:F40,H1:K20`.
    pub fn with_areas(mut self, text: &str) -> Option<Self> {
        self.areas = parts(text).map(Range::parse).collect::<Option<_>>()?;
        Some(self)
    }

    pub fn titles_text(&self, line: SheetLine) -> String {
        let titles = match line {
            SheetLine::Rows => self.title_rows,
            SheetLine::Columns => self.title_columns,
        };
        let text = |(first, last)| format!("{}:{}", name(first, line), name(last, line));
        titles.map(text).unwrap_or_default()
    }

    /// `1:2` или `A:B`.
    pub fn with_titles(mut self, line: SheetLine, text: &str) -> Option<Self> {
        let titles = match text.trim() {
            "" => None,
            text => Some(lines(text, line)?),
        };
        match line {
            SheetLine::Rows => self.title_rows = titles,
            SheetLine::Columns => self.title_columns = titles,
        }
        Some(self)
    }

    pub fn breaks_text(&self, line: SheetLine) -> String {
        let breaks = match line {
            SheetLine::Rows => &self.row_breaks,
            SheetLine::Columns => &self.column_breaks,
        };
        join(breaks.iter().map(|index| name(*index, line)))
    }

    /// Строки `21,45` или столбцы `F,K`, с которых начинается новая страница.
    pub fn with_breaks(mut self, line: SheetLine, text: &str) -> Option<Self> {
        let index = |part| {
            let (first, last) = lines(part, line)?;
            (first == last).then_some(first)
        };
        let breaks: BTreeSet<u32> = parts(text).map(index).collect::<Option<_>>()?;
        match line {
            SheetLine::Rows => self.row_breaks = breaks,
            SheetLine::Columns => self.column_breaks = breaks,
        }
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_read_back() {
        let setup = PrintSetup::default()
            .with_areas("A1:F40; H1:K20")
            .and_then(|own| own.with_titles(SheetLine::Rows, "1"))
            .and_then(|own| own.with_titles(SheetLine::Columns, "A:B"))
            .and_then(|own| own.with_breaks(SheetLine::Rows, "45, 21"))
            .unwrap();
        assert_eq!(setup.area_text(), "A1:F40,H1:K20");
        assert_eq!(setup.titles_text(SheetLine::Rows), "1:1");
        assert_eq!(setup.titles_text(SheetLine::Columns), "A:B");
        assert_eq!(setup.breaks_text(SheetLine::Rows), "21,45");
        assert!(setup.clone().with_breaks(SheetLine::Rows, "B").is_none());
        assert!(setup.with_areas("").unwrap().areas.is_empty());
    }
}
