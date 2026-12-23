//! Вставка таблицы из другого редактора или программы: набранный текст
//! ячеек, их видимое оформление и объединения.

use std::collections::HashMap;

use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, Value};
use ro_i18n::{Language, Phrase};

use crate::commands::limit;
use crate::{
    CellFormat, Content, EditError, Entry, HorizontalAlign, NumberFormat, Operation, Selection,
    SheetsTransaction, StyleId, Workbook, parse_entry,
};

/// Оформление, которое видно у вставленной ячейки. Незаданное берётся у места.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PastedLook {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub wrap: bool,
    pub font: Option<String>,
    /// Кегль в пунктах.
    pub size: Option<f64>,
    pub color: Option<[u8; 3]>,
    pub fill: Option<[u8; 3]>,
    pub horizontal: Option<HorizontalAlign>,
}

/// Ячейка относительно левой верхней.
#[derive(Debug, Clone, PartialEq)]
pub struct PastedCell {
    pub row: u32,
    pub column: u32,
    pub text: String,
    pub look: PastedLook,
}

impl PastedLook {
    fn apply(&self, format: &mut CellFormat) {
        format.bold = self.bold;
        format.italic = self.italic;
        format.underline = self.underline;
        format.strike = self.strike;
        format.wrap |= self.wrap;
        if let Some(font) = &self.font {
            format.font.clone_from(font);
        }
        if let Some(size) = self.size.filter(|size| (1.0..=409.0).contains(size)) {
            format.size = size;
        }
        format.color = self.color.or(format.color);
        format.fill = self.fill.or(format.fill);
        format.horizontal = self.horizontal.unwrap_or(format.horizontal);
    }
}

impl Workbook {
    /// Объединения листа без тех, что целиком закроет вставка, и признак, что
    /// такие были. Разрезать объединение нельзя.
    pub(crate) fn merged_around(
        &self,
        selection: &Selection,
        target: Range,
    ) -> Result<(Vec<Range>, bool), EditError> {
        let layout = self.layout(selection.sheet).into_iter();
        let mut merged: Vec<Range> = layout
            .flat_map(|layout| layout.merged.iter().copied())
            .collect();
        let count = merged.len();
        let is_inside = |known: &Range| target.contains(known.start) && target.contains(known.end);
        merged.retain(|known| !is_inside(known));
        let cut = merged
            .iter()
            .find(|known| known.intersection(&target).is_some());
        match cut {
            Some(known) => Err(EditError::CutsMerged(*known)),
            None => Ok((merged.clone(), merged.len() != count)),
        }
    }

    /// Вставляет ячейки с левой верхней выделенной. Текст понимается как
    /// набранный, `joined` — объединения относительно того же места.
    pub fn paste_cells(
        &self,
        selection: &Selection,
        cells: &[PastedCell],
        joined: &[Range],
        language: Language,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, start) = (selection.sheet, selection.range().start);
        let fits = |cell: Cell| {
            let (row, column) = (
                start.row.checked_add(cell.row)?,
                start.column.checked_add(cell.column)?,
            );
            (row < MAX_ROWS && column < MAX_COLUMNS).then(|| Cell::new(row, column))
        };
        let corners = cells.iter().map(|cell| Cell::new(cell.row, cell.column));
        let corners = corners.chain(joined.iter().map(|range| range.end));
        let mut end = start;
        for corner in corners {
            let cell = fits(corner).ok_or(EditError::PastEdge)?;
            end = Cell::new(end.row.max(cell.row), end.column.max(cell.column));
        }
        let target = Range::new(start, end);
        limit(target)?;
        let (mut merged, mut has_merged) = self.merged_around(selection, target)?;
        // Новые форматы стоят впереди: на них ссылаются ячейки.
        let (mut formats, mut operations) = (Vec::new(), Vec::new());
        let mut looks: Vec<&PastedLook> = Vec::new();
        let mut known: HashMap<(StyleId, usize, Option<String>), StyleId> = HashMap::new();
        for cell in cells {
            let place = fits(Cell::new(cell.row, cell.column)).ok_or(EditError::PastEdge)?;
            let key = CellKey::new(sheet, place);
            let mut number = None;
            let content = match parse_entry(&cell.text, language, self.book.environment.now) {
                Entry::Empty => Content::Value(Value::Blank),
                // Чужой текст со знаком равенства не обязан быть формулой.
                Entry::Formula(text) => match self.parse_formula(key, &text, language) {
                    Ok(formula) => Content::Formula(formula),
                    Err(_) => Content::Value(Value::text(&cell.text)),
                },
                Entry::Value { value, format } => {
                    number = format.filter(|_| self.format(key).number.is_general());
                    Content::Value(value)
                }
            };
            let look = match looks.iter().position(|look| **look == cell.look) {
                Some(look) => look,
                None => {
                    looks.push(&cell.look);
                    looks.len() - 1
                }
            };
            let current = self.style(key);
            let number: Option<String> = number.map(Into::into);
            let style = *known
                .entry((current, look, number.clone()))
                .or_insert_with(|| {
                    let mut wanted = self.format(key).clone();
                    if let Some(code) = number {
                        wanted.number = NumberFormat::new(&code);
                    }
                    cell.look.apply(&mut wanted);
                    self.intern(wanted, key, &mut formats)
                });
            if style != current {
                operations.push(Operation::SetStyle {
                    key,
                    style: Some(style),
                });
            }
            operations.push(Operation::SetCell { key, content });
        }
        for range in joined.iter().filter(|range| !range.is_single()) {
            let (from, to) = (fits(range.start), fits(range.end));
            if let (Some(from), Some(to)) = (from, to) {
                merged.push(Range::new(from, to));
                has_merged = true;
            }
        }
        if has_merged {
            operations.push(Operation::SetMerged { sheet, merged });
        }
        formats.extend(operations);
        let label = Phrase::new("Вставка", "Paste");
        Ok(SheetsTransaction::new(label, formats).select(Selection {
            sheet,
            active: target.start,
            anchor: target.end,
        }))
    }
}
