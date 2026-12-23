//! Связи с другими книгами: чтение данных из выбранного файла, обновление и
//! разрыв. Файл открывает тот, у кого есть разрешение, сюда приходит книга.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ro_calc::syntax::{Axis, Corner, Expr, RangeRef, SheetSpec};
use ro_calc::{
    BookLink, Cell, CellKey, Formula, FormulaKind, LinkKind, LinkedName, LinkedSheet, MAX_COLUMNS,
    MAX_ROWS, Range, SheetId, Value, ValueSource, link_specs, map_books,
};
use ro_i18n::{Language, Phrase};

use crate::commands::limit;
use crate::{Content, EditError, Operation, Selection, SheetsTransaction, Workbook};

/// Больше значений одна связь не хранит.
const MAX_VALUES: usize = 500_000;

const IMPORT: Phrase = Phrase::new("Данные из другой книги", "Data from another workbook");
const UPDATE: Phrase = Phrase::new("Обновление связи", "Update link");
const BREAK: Phrase = Phrase::new("Разрыв связи", "Break link");

const UNKNOWN: Phrase = Phrase::new("такой связи в книге нет", "the workbook has no such link");
const PROGRAM: Phrase = Phrase::new(
    "эти данные даёт другая программа, обновить их из книги нельзя",
    "another program provides this data, it cannot be updated from a workbook",
);
const TOO_MUCH: Phrase = Phrase::new(
    "формулы читают из другой книги больше 500 000 заполненных ячеек",
    "the formulas read more than 500,000 filled cells of the other workbook",
);
const NO_SHEET: Phrase = Phrase::new(
    "в выбранной книге нет листа, на который ссылаются формулы",
    "the chosen workbook lacks a sheet the formulas refer to",
);
const NOT_READY: Phrase = Phrase::new(
    "в выбранной книге есть непосчитанные формулы. Откройте её, пересчитайте и сохраните",
    "the chosen workbook has formulas without results. Open, recalculate and save it first",
);
const USED: Phrase = Phrase::new(
    "другие книги указаны в именах, диаграммах, проверке данных или условном форматировании. Сначала уберите их оттуда",
    "names, charts, data validation or conditional formatting refer to other workbooks. Remove those references first",
);

/// Открытая по разрешению книга-источник.
#[derive(Debug, Clone)]
pub struct SourceBook {
    target: String,
    book: Arc<Workbook>,
}

impl PartialEq for SourceBook {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target && Arc::ptr_eq(&self.book, &other.book)
    }
}

impl SourceBook {
    /// `path` — полный путь к файлу книги.
    pub fn new(path: &str, book: Workbook) -> Self {
        Self {
            target: target(path),
            book: Arc::new(book),
        }
    }

    pub fn model(&self) -> &Workbook {
        &self.book
    }

    fn sheets(&self) -> Vec<LinkedSheet> {
        let sheets = self.book.book.sheets().iter();
        sheets.map(|sheet| LinkedSheet::new(&sheet.name)).collect()
    }

    fn names(&self) -> Vec<LinkedName> {
        let sheets = self.book.book.sheets();
        let names = self.book.book.names().iter().map(|name| LinkedName {
            name: name.name.clone(),
            sheet: name
                .scope
                .and_then(|scope| sheets.iter().position(|sheet| sheet.id == scope)),
            refers: name.source.clone(),
        });
        names.collect()
    }

    /// Значения областей листа. Пустые ячейки не перечисляются.
    fn values(
        &self,
        sheet: usize,
        ranges: &BTreeSet<Range>,
    ) -> Result<Vec<(Cell, Value)>, EditError> {
        let own = self.book.book.sheets().get(sheet);
        let own = own.ok_or(EditError::Rule(NO_SHEET))?;
        // Отдельных ячеек бывают тысячи, перебирать нужно только области.
        let areas: Vec<&Range> = ranges.iter().filter(|range| !range.is_single()).collect();
        let is_read = |cell: Cell| {
            ranges.contains(&Range::cell(cell)) || areas.iter().any(|area| area.contains(cell))
        };
        let mut output = BTreeMap::new();
        for (cell, value) in own.values() {
            if !is_read(cell) {
                continue;
            }
            output.insert(cell, value.clone().plain());
            if output.len() > MAX_VALUES {
                return Err(EditError::Rule(TOO_MUCH));
            }
        }
        for (cell, _) in own.formulas() {
            let view = is_read(cell).then(|| self.book.book.view(CellKey::new(own.id, cell)));
            if view.is_some_and(|view| view.source == ValueSource::None) {
                return Err(EditError::Rule(NOT_READY));
            }
        }
        Ok(output.into_iter().collect())
    }
}

/// Путь в том виде, в каком Excel хранит полный адрес книги.
fn target(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut output = String::from(match path.as_bytes() {
        [b'/', b'/', ..] => "file:",
        [b'/', ..] => "file://",
        _ => "file:///",
    });
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => output.push(char::from(byte)),
            b'/' | b':' | b'-' | b'_' | b'.' | b'~' => output.push(char::from(byte)),
            _ => output.push_str(&format!("%{byte:02X}")),
        }
    }
    output
}

/// Номера связей, которые называет формула правила, имени или диаграммы.
fn mentions(text: &str) -> bool {
    // Без скобки ссылки на другую книгу не бывает.
    if !text.contains('[') {
        return false;
    }
    let text = format!("={}", text.trim_start_matches('='));
    let kind = FormulaKind::Dynamic;
    let formula = Formula::parse(&text, Language::English, kind, Cell::default());
    formula.map_or(true, |formula| !link_specs(&formula.expr).is_empty())
}

impl Workbook {
    /// Читает из источника листы, имена и нужные формулам значения.
    fn read_link(
        &self,
        mut links: Vec<Arc<BookLink>>,
        at: usize,
        source: &SourceBook,
        added: Option<(usize, Range)>,
    ) -> Result<Vec<Arc<BookLink>>, EditError> {
        let known = links.get(at).ok_or(EditError::Rule(UNKNOWN))?;
        if known.kind != LinkKind::Workbook {
            return Err(EditError::Rule(PROGRAM));
        }
        let mut link = (**known).clone();
        link.sheets = source.sheets();
        link.names = source.names();
        let used = self.book.linked_ranges().into_keys();
        for (_, sheet) in used.filter(|(own, _)| *own == at) {
            let name = known
                .sheets
                .get(sheet)
                .map(|sheet| sheet.name().to_lowercase());
            let mut sheets = link.sheets.iter();
            if name.is_some_and(|name| !sheets.any(|own| own.name().to_lowercase() == name)) {
                return Err(EditError::Rule(NO_SHEET));
            }
        }
        // Области зависят от имён источника, поэтому их ищет копия книги.
        links[at] = Arc::new(link.clone());
        let mut trial = self.book.clone();
        trial.set_links(links.clone());
        let mut wanted: BTreeMap<usize, BTreeSet<Range>> = BTreeMap::new();
        for ((own, sheet), ranges) in trial.linked_ranges() {
            if own == at {
                wanted.entry(sheet).or_default().extend(ranges);
            }
        }
        if let Some((sheet, range)) = added {
            wanted.entry(sheet).or_default().insert(range);
        }
        let mut total = 0;
        for (sheet, ranges) in wanted {
            let values = source.values(sheet, &ranges)?;
            total += values.len();
            if total > MAX_VALUES {
                return Err(EditError::Rule(TOO_MUCH));
            }
            if let Some(own) = link.sheets.get_mut(sheet) {
                own.set_values(values);
                ranges.into_iter().for_each(|range| own.trust(range));
            }
        }
        links[at] = Arc::new(link);
        Ok(links)
    }

    /// Заменяет сохранённые значения связи данными выбранной книги. `relink`
    /// записывает в связь её путь.
    pub fn update_link(
        &self,
        at: usize,
        source: &SourceBook,
        relink: bool,
    ) -> Result<SheetsTransaction, EditError> {
        let mut links = self.read_link(self.book.links().to_vec(), at, source, None)?;
        if relink {
            Arc::make_mut(&mut links[at])
                .target
                .clone_from(&source.target);
        }
        let operation = Operation::SetBookLinks(links);
        Ok(SheetsTransaction::single(UPDATE, operation))
    }

    /// Вставляет диапазон другой книги значениями с их числовыми форматами или
    /// формулами, которые остаются связаны с ней.
    pub fn import_cells(
        &self,
        place: CellKey,
        source: &SourceBook,
        (sheet, range): (SheetId, Range),
        is_linked: bool,
    ) -> Result<SheetsTransaction, EditError> {
        limit(range)?;
        let end = (
            place.cell.row.checked_add(range.rows() - 1),
            place.cell.column.checked_add(range.columns() - 1),
        );
        let end = match end {
            (Some(row), Some(column)) if row < MAX_ROWS && column < MAX_COLUMNS => {
                Cell::new(row, column)
            }
            _ => return Err(EditError::PastEdge),
        };
        let area = Range::new(place.cell, end);
        let selection = Selection {
            sheet: place.sheet,
            active: area.start,
            anchor: area.end,
        };
        let (merged, has_merged) = self.merged_around(&selection, area)?;
        let sheets = source.book.book.sheets();
        let index = sheets.iter().position(|own| own.id == sheet);
        let index = index.ok_or(EditError::Rule(NO_SHEET))?;
        let values = source.values(index, &BTreeSet::from([range]))?;
        let values: BTreeMap<Cell, Value> = values.into_iter().collect();
        let mut operations = Vec::new();
        let mut number = 0;
        if is_linked {
            let mut links = self.book.links().to_vec();
            let same = |link: &Arc<BookLink>| link.target == source.target;
            let at = links.iter().position(same).unwrap_or_else(|| {
                links.push(Arc::new(BookLink::new(source.target.clone())));
                links.len() - 1
            });
            let links = self.read_link(links, at, source, Some((index, range)))?;
            operations.push(Operation::SetBookLinks(links));
            number = at + 1;
        }
        let mut looks = Vec::new();
        for from in range.cells() {
            let cell = Cell::new(
                area.start.row + (from.row - range.start.row),
                area.start.column + (from.column - range.start.column),
            );
            let content = match is_linked {
                true => Content::Formula(Arc::new(linked(number, &sheets[index].name, from))),
                false => Content::Value(values.get(&from).cloned().unwrap_or(Value::Blank)),
            };
            let key = CellKey::new(place.sheet, cell);
            operations.push(Operation::SetCell { key, content });
            let format = source.book.format(CellKey::new(sheet, from));
            looks.push((cell, &format.number));
        }
        operations.extend(
            self.restyle_cells(place.sheet, looks.into_iter(), |number, format| {
                format.number.clone_from(*number);
            }),
        );
        if has_merged {
            let sheet = place.sheet;
            operations.push(Operation::SetMerged { sheet, merged });
        }
        Ok(SheetsTransaction::new(IMPORT, operations).select(selection))
    }

    /// Ссылаются ли на другие книги имена, правила и диаграммы.
    fn mentions_books(&self) -> bool {
        let names = self.book.names().iter().map(|name| &name.source);
        let rules = self.layouts.iter().flat_map(|layout| {
            let rules = layout.rules.iter();
            let rules = rules.flat_map(|rule| rule.condition.formulas());
            let checks = layout.validations.iter();
            rules.chain(checks.flat_map(|own| own.criterion.formulas()))
        });
        let charts = self.layouts.iter().flat_map(|layout| &layout.charts);
        let charts = charts.flat_map(|own| &own.chart.series).flat_map(|series| {
            let formulas = [
                &series.values.formula,
                &series.positions.formula,
                &series.sizes.formula,
                &series.categories.formula,
                &series.name.formula,
            ];
            formulas.into_iter().flatten()
        });
        names.chain(rules).chain(charts).any(|text| mentions(text))
    }

    /// Заменяет формулы связи их значениями и убирает её из книги.
    pub fn break_link(&self, at: usize) -> Result<SheetsTransaction, EditError> {
        let mut links = self.book.links().to_vec();
        if at >= links.len() {
            return Err(EditError::Rule(UNKNOWN));
        }
        if self.mentions_books() {
            return Err(EditError::Rule(USED));
        }
        links.remove(at);
        let mut operations = Vec::new();
        for sheet in self.book.sheets() {
            for (cell, formula) in sheet.formulas() {
                let books = link_specs(&formula.expr);
                if books.is_empty() {
                    continue;
                }
                let key = CellKey::new(sheet.id, cell);
                let mut numbers = books.iter().filter_map(|book| self.book.link_index(book));
                if numbers.any(|number| number == at) {
                    let area = self.book.spill_range(key).unwrap_or(Range::cell(cell));
                    // Первая ячейка снимает массив, остальные получают значения.
                    operations.extend(area.cells().map(|cell| {
                        let key = CellKey::new(sheet.id, cell);
                        let content = Content::Value(self.book.value(key).plain());
                        Operation::SetCell { key, content }
                    }));
                    continue;
                }
                // Номера следующих связей уменьшаются на единицу.
                let expr = map_books((*formula.expr).clone(), &mut |book| match book
                    .parse::<usize>()
                {
                    Ok(number) if number > at + 1 => (number - 1).to_string(),
                    _ => book,
                });
                if expr != *formula.expr {
                    let formula = Arc::new(Formula::from_expr(expr, formula.kind));
                    let content = Content::Formula(formula);
                    operations.push(Operation::SetCell { key, content });
                }
            }
        }
        operations.push(Operation::SetBookLinks(links));
        Ok(SheetsTransaction::new(BREAK, operations))
    }
}

/// Ссылка на ячейку связанной книги.
fn linked(number: usize, sheet: &str, cell: Cell) -> Formula {
    let axis = |index: u32| {
        Some(Axis {
            index,
            absolute: false,
        })
    };
    let reference = RangeRef {
        sheets: Some(SheetSpec {
            book: Some(number.to_string()),
            first: sheet.to_owned(),
            last: None,
        }),
        start: Corner {
            row: axis(cell.row),
            column: axis(cell.column),
        },
        end: None,
    };
    Formula::from_expr(Expr::Reference(reference), FormulaKind::Dynamic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> SourceBook {
        let mut book = Workbook::with_sheet("Data").unwrap();
        let sheet = book.book.sheets()[0].id;
        for (at, value) in [("A1", 4.0), ("A2", 6.0)] {
            let key = CellKey::new(sheet, Cell::parse(at).unwrap());
            book.book.set_value(key, Value::Number(value)).unwrap();
        }
        SourceBook::new("/data/Rates 1.xlsx", book)
    }

    #[test]
    fn linked_cells_are_counted_and_broken_into_values() {
        let source = source();
        let from = source.model().book.sheets()[0].id;
        let range = Range::new(Cell::new(0, 0), Cell::new(1, 0));
        let mut session = crate::SheetsSession::new(Workbook::with_sheet("Лист1").unwrap());
        let place = CellKey::new(session.model().book.sheets()[0].id, Cell::new(2, 1));
        let edit = session
            .model()
            .import_cells(place, &source, (from, range), true);
        session.commit(edit.unwrap()).unwrap();
        let link = &session.model().book.links()[0];
        assert_eq!(link.target, "file:///data/Rates%201.xlsx");
        assert_eq!(link.location(), "/data/Rates 1.xlsx");
        assert_eq!(session.model().book.value(place), Value::Number(4.0));
        let edit = session.model().break_link(0).unwrap();
        session.commit(edit).unwrap();
        assert!(session.model().book.links().is_empty());
        assert!(session.model().book.formula(place).is_none());
        assert_eq!(session.model().book.value(place), Value::Number(4.0));
        assert!(session.undo());
        assert!(session.model().book.formula(place).is_some());
        assert_eq!(session.model().book.links().len(), 1);
    }
}
