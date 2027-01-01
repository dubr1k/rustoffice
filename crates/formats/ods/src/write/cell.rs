//! Ячейки одной строки.

use ro_calc::datetime::{OFFSET_1904, from_serial};
use ro_calc::{Cell, FormulaKind, MAX_COLUMNS, Range, Value, general_text};
use ro_codecs::xml::escape_text;
use ro_i18n::Language;
use ro_ledger::Entry;
use ro_odf::attribute;

use super::Writer;
use super::grid::Cuts;
use super::sheet::Page;

/// Дни до 1 марта 1900 года Excel и OpenDocument считают по-разному.
const FIRST_DAY: f64 = 61.0;

/// Простой текст абзацами.
pub(super) fn paragraphs(text: &str) -> String {
    let lines = text.split('\n');
    lines
        .map(|line| format!("<text:p>{}</text:p>", ro_odf::text(line, true)))
        .collect()
}

/// Подряд идущие одинаковые ячейки.
#[derive(Default)]
struct Run {
    /// Имя элемента и всё, что после него.
    last: Option<(&'static str, String)>,
    count: u32,
    output: String,
}

impl Run {
    fn put(&mut self, name: &'static str, rest: String, count: u32, can_repeat: bool) {
        let next = (name, rest);
        if can_repeat && self.last.as_ref() == Some(&next) {
            self.count += count;
            return;
        }
        self.flush();
        self.last = Some(next);
        self.count = count;
        if !can_repeat {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let Some((name, rest)) = self.last.take() else {
            return;
        };
        self.output += &format!("<table:{name}");
        if self.count > 1 {
            self.output += &format!(" table:number-columns-repeated=\"{}\"", self.count);
        }
        self.output += &rest;
    }
}

impl Writer<'_> {
    pub(super) fn cells(&mut self, page: &Page<'_>, row: u32, look: Option<usize>) -> String {
        let sheet = page.sheet;
        let has_row = |range: &&Range| (range.start.row..=range.end.row).contains(&row);
        let merged: Vec<&Range> = sheet.merged.iter().filter(has_row).collect();
        let entries = sheet
            .cells
            .range(Cell::new(row, 0)..=Cell::new(row, u32::MAX));
        let mut cuts = Cuts::default();
        cuts.one(0);
        for (cell, _) in entries {
            cuts.one(cell.column);
        }
        for range in &merged {
            cuts.one(range.start.column);
            cuts.span(range.start.column, range.end.column);
        }
        let checks: Vec<(&str, &Range)> = page
            .validations
            .iter()
            .flat_map(|(name, ranges)| ranges.iter().map(move |range| (name.as_str(), range)))
            .filter(|(_, range)| has_row(range))
            .collect();
        for (_, range) in &checks {
            cuts.span(range.start.column, range.end.column);
        }
        let own = Cell::new(row, 0)..=Cell::new(row, u32::MAX);
        for (cell, _) in page.objects.range(own) {
            cuts.one(cell.column);
        }
        for cell in page.comments.keys().filter(|cell| cell.row == row) {
            cuts.one(cell.column);
        }
        // Calc не применяет стиль строки к пропущенным ячейкам.
        if look.is_some() {
            cuts.span(0, MAX_COLUMNS - 1);
        }
        let mut run = Run::default();
        for (first, last) in cuts.parts() {
            let cell = Cell::new(row, first);
            let own = sheet.cells.get(&cell);
            let area = merged.iter().find(|range| range.contains(cell));
            let is_covered = area.is_some_and(|range| range.start != cell);
            let mut rest = String::new();
            if let Some(look) = own.map(|own| own.look).or(look) {
                rest += &format!(" table:style-name=\"ce{look}\"");
            }
            if let Some((name, _)) = checks.iter().find(|(_, range)| range.contains(cell)) {
                rest += &format!(" table:content-validation-name=\"{name}\"");
            }
            if let Some(range) = area.filter(|_| !is_covered) {
                rest += &format!(
                    " table:number-columns-spanned=\"{}\" table:number-rows-spanned=\"{}\"",
                    range.columns(),
                    range.rows()
                );
            }
            let mut inner = page.comments.get(&cell).cloned().unwrap_or_default();
            let mut has_formula = false;
            if let Some(entry) = own {
                has_formula = entry.formula.is_some();
                rest += &self.formula(page, cell, entry);
                rest += &self.value(entry);
                inner += &self.text(page, cell, entry);
            }
            let object = page.objects.get(&cell);
            inner += object.map_or("", String::as_str);
            let is_plain = area.is_none() || is_covered;
            let can_repeat =
                is_plain && !has_formula && object.is_none() && !page.comments.contains_key(&cell);
            let name = match is_covered {
                true => "covered-table-cell",
                false => "table-cell",
            };
            rest += &match inner.is_empty() {
                true => "/>".to_owned(),
                false => format!(">{inner}</table:{name}>"),
            };
            run.put(name, rest, last - first + 1, can_repeat);
        }
        run.flush();
        run.output
    }

    fn formula(&self, page: &Page<'_>, cell: Cell, entry: &Entry) -> String {
        let text = self.formulas.get(&(page.index, cell));
        let Some((formula, text)) = entry.formula.as_ref().zip(text) else {
            return String::new();
        };
        let mut output = attribute("table:formula", text);
        if let FormulaKind::Array { rows, columns } = formula.kind {
            output += &format!(
                " table:number-matrix-columns-spanned=\"{columns}\" table:number-matrix-rows-spanned=\"{rows}\""
            );
        }
        output
    }

    fn value(&self, entry: &Entry) -> String {
        let format = self.formats.get(entry.look);
        match &entry.value {
            Value::Number(number) => {
                let code = format.map_or("", |format| format.code());
                if format.is_some_and(|format| format.is_date())
                    && let Some(date) = self.date(*number)
                {
                    return format!(" office:value-type=\"date\" office:date-value=\"{date}\"");
                }
                let kind = match code.contains('%') && !code.contains('"') {
                    true => "percentage",
                    false => "float",
                };
                format!(" office:value-type=\"{kind}\" office:value=\"{number}\"")
            }
            Value::Bool(value) => {
                format!(" office:value-type=\"boolean\" office:boolean-value=\"{value}\"")
            }
            Value::Text(_) => " office:value-type=\"string\"".to_owned(),
            Value::Error(_) => {
                " office:value-type=\"string\" office:string-value=\"\" calcext:value-type=\"error\""
                    .to_owned()
            }
            _ => String::new(),
        }
    }

    /// Дата без времени. Дробную часть дня точнее хранит само число.
    fn date(&self, number: f64) -> Option<String> {
        let serial = match self.ledger.is_1904 {
            true => number + OFFSET_1904,
            false => number,
        };
        if serial.fract() != 0.0 || serial < FIRST_DAY {
            return None;
        }
        let date = from_serial(serial)?;
        Some(format!(
            "{:04}-{:02}-{:02}",
            date.year, date.month, date.day
        ))
    }

    fn text(&mut self, page: &Page<'_>, cell: Cell, entry: &Entry) -> String {
        let link = page.links.get(&cell);
        let wrap = |inner: String| match link {
            Some(address) => {
                format!("<text:a xlink:type=\"simple\" xlink:href=\"{address}\">{inner}</text:a>")
            }
            None => inner,
        };
        match &entry.value {
            Value::Text(_) if entry.runs.iter().any(|run| run.font.is_some()) => {
                // Перевод строки внутри куска начинает новый абзац.
                let mut lines = vec![String::new()];
                let mut is_after_space = true;
                for run in &entry.runs {
                    let style = run.font.as_ref().map(|font| self.run(font));
                    for (index, part) in run.text.split('\n').enumerate() {
                        if index > 0 {
                            lines.push(String::new());
                            is_after_space = true;
                        }
                        let text = ro_odf::text(part, is_after_space);
                        if !part.is_empty() {
                            is_after_space = part.ends_with([' ', '\t']);
                        }
                        if let Some(line) = lines.last_mut() {
                            *line += &match &style {
                                Some(style) => format!(
                                    "<text:span text:style-name=\"{style}\">{text}</text:span>"
                                ),
                                None => text,
                            };
                        }
                    }
                }
                let lines = lines.into_iter();
                lines
                    .map(|line| format!("<text:p>{}</text:p>", wrap(line)))
                    .collect()
            }
            Value::Text(text) => {
                let lines = text
                    .split('\n')
                    .map(|line| format!("<text:p>{}</text:p>", wrap(ro_odf::text(line, true))));
                lines.collect()
            }
            Value::Error(kind) => format!("<text:p>{}</text:p>", kind.code()),
            Value::Blank => String::new(),
            value => {
                let format = self.formats.get(entry.look);
                let shown = format.map(|format| {
                    format
                        .render(value, Language::English, self.ledger.is_1904)
                        .text
                });
                let shown = shown.unwrap_or_else(|| match value {
                    Value::Number(number) => general_text(*number),
                    _ => String::new(),
                });
                format!("<text:p>{}</text:p>", escape_text(shown.trim()))
            }
        }
    }
}
