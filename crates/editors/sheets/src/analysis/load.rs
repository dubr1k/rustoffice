//! Вывод на лист: новая таблица, обновление прежней, отчёт.

use std::collections::{HashMap, HashSet};

use ro_calc::{BookError, Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId, Value};
use ro_i18n::Phrase;
use ro_session::Model as _;

use super::{CANCELLED, Look, QueryAccess, QueryGrid, explained};
use crate::{
    CellFormat, Content, EditError, Operation, QueryLoad, Selection, SheetTable, SheetsTransaction,
    StyleId, TableLook, Workbook,
};

/// Сколько ячеек можно записать на лист за одну загрузку.
const MAX_LOAD: usize = 2_000_000;

/// Правка книги и итог, который стоит показать.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub edit: SheetsTransaction,
    pub sheet: SheetId,
    pub table: String,
    pub rows: usize,
    pub errors: usize,
}

/// Названия столбцов таблицы Excel: непустые и разные без учёта регистра.
fn titles(columns: &[String]) -> Vec<String> {
    let mut taken = HashSet::new();
    columns
        .iter()
        .enumerate()
        .map(|(at, name)| {
            // Excel хранит в названии столбца не больше 255 знаков.
            let base: String = name.trim().chars().take(240).collect();
            let base = if base.is_empty() {
                format!("Column{}", at + 1)
            } else {
                base
            };
            let mut title = base.clone();
            let mut number = 1;
            while !taken.insert(title.to_lowercase()) {
                number += 1;
                title = format!("{base}{number}");
            }
            title
        })
        .collect()
}

/// Сколько первых строк учитывать при выборе ширины.
const MEASURED_ROWS: usize = 200;

/// Ширина столбцов в знаках: по заголовку и первым строкам, не шире 40.
fn widths<'t>(
    count: usize,
    lines: impl Iterator<Item = Vec<std::borrow::Cow<'t, str>>>,
) -> Vec<f64> {
    let mut output = vec![8.0f64; count];
    for line in lines.take(MEASURED_ROWS) {
        for (own, text) in output.iter_mut().zip(line) {
            *own = own.max(text.chars().count().min(38) as f64 + 2.0);
        }
    }
    output
}

fn check_size(columns: usize, rows: usize) -> Result<(), EditError> {
    if columns == 0 {
        return Err(explained(
            "в ответе нет столбцов, загружать нечего",
            "the result has no columns, there is nothing to load",
        ));
    }
    if columns > MAX_COLUMNS as usize || rows >= MAX_ROWS as usize {
        return Err(explained(
            format!("ответ не помещается на лист: строк {rows}, столбцов {columns}"),
            format!("the result does not fit on a sheet: {rows} rows, {columns} columns"),
        ));
    }
    if columns * (rows + 1) > MAX_LOAD {
        return Err(explained(
            format!("в ответе больше {MAX_LOAD} ячеек, отберите строки или сгруппируйте их"),
            format!("the result has more than {MAX_LOAD} cells, filter or group the rows"),
        ));
    }
    Ok(())
}

/// Записывает значения с форматами, не создавая лишних стилей.
struct Writer<'a> {
    book: &'a Workbook,
    sheet: SheetId,
    styles: HashMap<(Look, StyleId), StyleId>,
    operations: Vec<Operation>,
}

impl<'a> Writer<'a> {
    fn new(book: &'a Workbook, sheet: SheetId, operations: Vec<Operation>) -> Self {
        Self {
            book,
            sheet,
            styles: HashMap::new(),
            operations,
        }
    }

    fn key(&self, row: u32, column: u32) -> CellKey {
        CellKey::new(self.sheet, Cell::new(row, column))
    }

    fn value(&mut self, key: CellKey, value: Value) {
        self.operations.push(Operation::SetCell {
            key,
            content: Content::Value(value),
        });
    }

    fn widths(&mut self, widths: Vec<f64>) {
        for (column, width) in (0..).zip(widths) {
            self.operations.push(Operation::SetWidth {
                sheet: self.sheet,
                column,
                width: Some(width),
            });
        }
    }

    /// Даёт ячейке числовой формат. `base` — ячейка, вид которой наследуется.
    fn look(&mut self, key: CellKey, look: &Look, base: CellKey) {
        let own = self.book.format(base);
        let wanted = look.format(self.book.book.environment.language);
        let keeps = *look == Look::General
            || own.number == wanted
            // Пользователь уже выбрал свой формат даты.
            || (wanted.is_date() && own.number.is_date());
        let old = self.book.style(base);
        let style = if keeps {
            if old == self.book.style(key) {
                return;
            }
            old
        } else if let Some(style) = self.styles.get(&(look.clone(), old)) {
            *style
        } else {
            let format = CellFormat {
                number: wanted,
                ..own.clone()
            };
            let style = self.book.intern(format, base, &mut self.operations);
            self.styles.insert((look.clone(), old), style);
            style
        };
        self.operations.push(Operation::SetStyle {
            key,
            style: Some(style),
        });
    }

    /// Ячейки отчёта от `start`. В прежней области `old` лишнее очищается, а
    /// шрифт и заливка пользователя остаются.
    fn report(
        &mut self,
        grid: &ro_model::Grid,
        start: Cell,
        old: Option<Range>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), EditError> {
        let date_1904 = self.book.book.settings.date_1904;
        let first = self.key(start.row, start.column);
        let mut bold = None;
        for (row, line) in grid.cells.iter().enumerate() {
            if row % 1_024 == 0 && stop() {
                return Err(EditError::Rule(CANCELLED));
            }
            for (column, value) in line.iter().enumerate() {
                let key = self.key(start.row + row as u32, start.column + column as u32);
                let (value, look) = report_cell(grid, column, value, date_1904);
                let is_known = old.is_some_and(|own| own.contains(key.cell));
                let view = self.book.book.view(key);
                if view.formula.is_some() || view.value != value {
                    self.value(key, value.clone());
                }
                if row < grid.header_rows {
                    if !is_known && value != Value::Blank {
                        let style = match bold {
                            Some(style) => style,
                            None => {
                                let format = CellFormat {
                                    bold: true,
                                    ..self.book.formats[0].clone()
                                };
                                *bold.insert(self.book.intern(format, first, &mut self.operations))
                            }
                        };
                        self.operations.push(Operation::SetStyle {
                            key,
                            style: Some(style),
                        });
                    }
                } else if is_known {
                    self.number(key, &look);
                } else if value != Value::Blank {
                    self.look(key, &look, key);
                }
            }
        }
        let Some(old) = old else {
            return Ok(());
        };
        let (rows, columns) = (grid.cells.len() as u32, grid.cells[0].len() as u32);
        for cell in old.cells() {
            if cell.row < start.row + rows && cell.column < start.column + columns {
                continue;
            }
            let key = CellKey::new(self.sheet, cell);
            let view = self.book.book.view(key);
            if view.formula.is_some() || view.value != Value::Blank {
                self.value(key, Value::Blank);
            }
            self.operations
                .push(Operation::SetStyle { key, style: None });
        }
        Ok(())
    }

    /// Меняет только числовой формат: после обновления в столбце может
    /// оказаться другая мера.
    fn number(&mut self, key: CellKey, look: &Look) {
        let own = self.book.format(key);
        let wanted = look.format(self.book.book.environment.language);
        if own.number == wanted {
            return;
        }
        let old = self.book.style(key);
        let style = if let Some(style) = self.styles.get(&(look.clone(), old)) {
            *style
        } else {
            let format = CellFormat {
                number: wanted,
                ..own.clone()
            };
            let style = self.book.intern(format, key, &mut self.operations);
            self.styles.insert((look.clone(), old), style);
            style
        };
        self.operations.push(Operation::SetStyle {
            key,
            style: Some(style),
        });
    }
}

/// Значение и формат ячейки отчёта. У столбцов мер формат свой.
fn report_cell(
    grid: &ro_model::Grid,
    column: usize,
    value: &ro_model::Scalar,
    date_1904: bool,
) -> (Value, Look) {
    let (value, look) = super::grid::scalar(value, date_1904);
    let own = &grid.formats[column];
    if column >= grid.header_columns && !own.is_empty() {
        return (value, Look::Custom(own.clone()));
    }
    (value, look)
}

/// Имя книги на месте отчёта.
pub(crate) fn mark(area: &str, sheet: &str, range: Range) -> Operation {
    let corner = |cell: Cell| format!("${}${}", ro_calc::column_name(cell.column), cell.row + 1);
    Operation::SetName {
        name: area.to_owned(),
        scope: None,
        formula: Some(format!(
            "{}!{}:{}",
            ro_calc::syntax::quote_sheet(sheet),
            corner(range.start),
            corner(range.end)
        )),
    }
}

impl Workbook {
    /// Вычисляет запрос и загружает его. Уже загруженная таблица обновляется
    /// на месте, иначе создаётся новый лист с именем `sheet` или запроса.
    pub fn load_query(
        &self,
        name: &str,
        sheet: Option<&str>,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Loaded, EditError> {
        let query = self.known_query(name)?.name.clone();
        let run = self.run_query(&query, None, access, stop)?;
        let known = self.load_of(&query).filter(|_| sheet.is_none());
        let mut loaded = match known {
            Some(table) => self.refill(&table, &run.grid, stop)?,
            None => self.load_grid(&run.grid, sheet.unwrap_or(&query), &query, stop)?,
        };
        let load = QueryLoad {
            query: query.clone(),
            table: loaded.table.clone(),
        };
        if !self.sources.loads.contains(&load) {
            let edit = self.change_sources(Phrase::new("Запрос", "Query"), |sources| {
                sources.loads.retain(|own| own.query != query);
                sources.loads.push(load);
            });
            loaded.edit.operations.extend(edit.operations);
        }
        loaded.edit.label = Phrase::new("Загрузка запроса", "Load query");
        Ok(loaded)
    }

    /// Таблица, в которую запрос загружен. У книг Excel связь записана именем:
    /// таблица называется как запрос.
    pub fn load_of(&self, query: &str) -> Option<String> {
        let known = self.sources.loads.iter().find(|own| own.query == query);
        if let Some(load) = known {
            return self.table(&load.table).map(|own| own.table.name);
        }
        let name: String = query
            .chars()
            .map(|letter| {
                if letter.is_alphanumeric() {
                    letter
                } else {
                    '_'
                }
            })
            .collect();
        self.table(&name)
            .filter(|own| own.look.is_linked)
            .map(|own| own.table.name)
    }

    /// Обновляет все загруженные запросы по порядку одной правкой. Следующий
    /// запрос видит таблицы, которые уже обновил предыдущий.
    pub fn refresh_queries(
        &self,
        access: &dyn QueryAccess,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<(SheetsTransaction, usize), EditError> {
        let mut draft = self.clone();
        let mut operations = Vec::new();
        let mut count = 0;
        for query in &self.sources.queries {
            if self.load_of(&query.name).is_none() {
                continue;
            }
            let loaded = draft.load_query(&query.name, None, access, stop)?;
            for operation in &loaded.edit.operations {
                draft.apply(operation)?;
            }
            operations.extend(loaded.edit.operations);
            count += 1;
        }
        if count == 0 {
            return Err(explained(
                "ни один запрос ещё не загружен на лист",
                "no query is loaded to a sheet yet",
            ));
        }
        let label = Phrase::new("Обновление запросов", "Refresh queries");
        Ok((SheetsTransaction::new(label, operations), count))
    }

    /// Новый лист `name` с таблицей Excel `title`. Занятые имена дополняются
    /// номером.
    pub fn load_grid(
        &self,
        grid: &QueryGrid,
        name: &str,
        title: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Loaded, EditError> {
        check_size(grid.columns.len(), grid.rows.len())?;
        let edit = self.add_sheet(Some(&self.free_sheet_name(name)), None)?;
        let sheet = edit.selection.ok_or(BookError::UnknownSheet)?.sheet;
        let titles = titles(&grid.columns);
        let mut writer = Writer::new(self, sheet, edit.operations);
        for (at, title) in titles.iter().enumerate() {
            let key = writer.key(0, at as u32);
            writer.value(key, Value::text(title));
        }
        for (row, line) in grid.rows.iter().enumerate() {
            if row % 1_024 == 0 && stop() {
                return Err(EditError::Rule(CANCELLED));
            }
            for (column, (value, look)) in line.iter().enumerate() {
                let key = writer.key(row as u32 + 1, column as u32);
                if *value != Value::Blank {
                    writer.value(key, value.clone());
                }
                writer.look(key, look, key);
            }
        }
        let language = self.book.environment.language;
        // Кнопка отбора занимает место справа от заголовка.
        let header = titles
            .iter()
            .map(|own| format!("{own}   ").into())
            .collect();
        let lines = grid.rows.iter().map(|line| {
            let cells = line.iter();
            cells
                .map(|(value, look)| {
                    look.format(language)
                        .render(value, language, false)
                        .text
                        .into()
                })
                .collect()
        });
        writer.widths(widths(titles.len(), std::iter::once(header).chain(lines)));
        // Таблице Excel нужна хотя бы одна строка данных.
        let last = Cell::new(grid.rows.len().max(1) as u32, titles.len() as u32 - 1);
        let range = Range::new(Cell::new(0, 0), last);
        let table = self.free_table(title);
        let mut operations = writer.operations;
        operations.push(Operation::SetTable {
            name: None,
            table: Some(Box::new(SheetTable {
                table: ro_calc::Table {
                    name: table.clone(),
                    sheet,
                    range,
                    columns: titles
                        .into_iter()
                        .map(|name| ro_calc::TableColumn { name })
                        .collect(),
                    has_header: true,
                    has_totals: false,
                    is_filtered: false,
                },
                look: TableLook::new(&table),
            })),
            undo: None,
        });
        let label = Phrase::new("Загрузка на лист", "Load to sheet");
        Ok(Loaded {
            edit: SheetsTransaction::new(label, operations)
                .select(Selection::cell(CellKey::new(sheet, Cell::new(0, 0)))),
            sheet,
            table,
            rows: grid.rows.len(),
            errors: grid.errors,
        })
    }

    /// Заменяет строки таблицы. Ячейки рядом не затираются.
    fn refill(
        &self,
        name: &str,
        grid: &QueryGrid,
        stop: &dyn Fn() -> bool,
    ) -> Result<Loaded, EditError> {
        let known = self.table(name).ok_or(BookError::UnknownSheet)?;
        check_size(grid.columns.len(), grid.rows.len())?;
        let old = &known.table;
        if old.has_totals {
            return Err(explained(
                format!("выключите строку итогов таблицы {name} перед обновлением"),
                format!("turn off the totals row of {name} before refreshing"),
            ));
        }
        let titles = titles(&grid.columns);
        let is_same = old.columns.len() == titles.len()
            && old
                .columns
                .iter()
                .zip(&titles)
                .all(|(own, title)| own.name == *title);
        if known.look.is_linked && !is_same {
            return Err(explained(
                format!("столбцы запроса изменились, загрузите {name} на новый лист"),
                format!("the query columns have changed, load {name} to a new sheet"),
            ));
        }
        let (sheet, start) = (old.sheet, old.range.start);
        let end = Cell::new(
            start.row + grid.rows.len().max(1) as u32,
            start.column + titles.len() as u32 - 1,
        );
        if end.row >= MAX_ROWS || end.column >= MAX_COLUMNS {
            return Err(EditError::PastEdge);
        }
        let range = Range::new(start, end);
        // Чужие данные под таблицей и справа от неё остаются на месте.
        let foreign = self
            .occupied(sheet, range)
            .into_iter()
            .find(|key| !old.range.contains(key.cell));
        if let Some(key) = foreign {
            return Err(explained(
                format!(
                    "таблице мешает ячейка {}, освободите место",
                    self.address(key)
                ),
                format!("the cell {} is in the way of the table", self.address(key)),
            ));
        }
        let mut writer = Writer::new(self, sheet, Vec::new());
        for (at, title) in titles.iter().enumerate() {
            let key = writer.key(start.row, start.column + at as u32);
            if self.book.view(key).value != Value::text(title) {
                writer.value(key, Value::text(title));
            }
        }
        for (row, line) in grid.rows.iter().enumerate() {
            if row % 1_024 == 0 && stop() {
                return Err(EditError::Rule(CANCELLED));
            }
            for (column, (value, look)) in line.iter().enumerate() {
                let key = writer.key(start.row + row as u32 + 1, start.column + column as u32);
                let view = self.book.view(key);
                if view.formula.is_some() || view.value != *value {
                    writer.value(key, value.clone());
                }
                // Новые строки продолжают вид последней прежней.
                let base = if old.range.contains(key.cell) {
                    key
                } else {
                    let row = old.range.end.row;
                    writer.key(row, key.cell.column.min(old.range.end.column))
                };
                writer.look(key, look, base);
            }
        }
        for key in self.occupied(sheet, old.range) {
            let is_data = key.cell.row > start.row + grid.rows.len() as u32;
            if is_data || !range.contains(key.cell) {
                writer.value(key, Value::Blank);
            }
        }
        let mut operations = writer.operations;
        if range != old.range || !is_same {
            let mut table = known.clone();
            table.table.range = range;
            table.table.columns = titles
                .into_iter()
                .map(|name| ro_calc::TableColumn { name })
                .collect();
            operations.push(Operation::SetTable {
                name: Some(name.to_owned()),
                table: Some(Box::new(table)),
                undo: None,
            });
        }
        let label = Phrase::new("Обновление запроса", "Refresh query");
        Ok(Loaded {
            edit: SheetsTransaction::new(label, operations),
            sheet,
            table: name.to_owned(),
            rows: grid.rows.len(),
            errors: grid.errors,
        })
    }

    /// Отчёт обычными ячейками на новом листе и имя книги, которым отмечено его
    /// место.
    pub(super) fn load_report(
        &self,
        grid: &ro_model::Grid,
        name: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<(Loaded, String), EditError> {
        let width = grid.cells.first().map_or(0, Vec::len);
        check_size(width, grid.cells.len())?;
        let title = self.free_sheet_name(name);
        let edit = self.add_sheet(Some(&title), None)?;
        let sheet = edit.selection.ok_or(BookError::UnknownSheet)?.sheet;
        let mut writer = Writer::new(self, sheet, edit.operations);
        let start = Cell::new(0, 0);
        writer.report(grid, start, None, stop)?;
        let language = self.book.environment.language;
        let lines = grid.cells.iter().map(|line| {
            let cells = line.iter().enumerate();
            cells
                .map(|(column, value)| {
                    let (value, look) = report_cell(grid, column, value, false);
                    look.format(language)
                        .render(&value, language, false)
                        .text
                        .into()
                })
                .collect()
        });
        writer.widths(widths(width, lines));
        let area = self.free_table(name);
        let range = Range::new(
            start,
            Cell::new(grid.cells.len() as u32 - 1, width as u32 - 1),
        );
        writer.operations.push(mark(&area, &title, range));
        let label = Phrase::new("Отчёт по модели", "Model report");
        let loaded = Loaded {
            edit: SheetsTransaction::new(label, writer.operations)
                .select(Selection::cell(CellKey::new(sheet, start))),
            sheet,
            table: String::new(),
            rows: grid.cells.len() - grid.header_rows,
            errors: 0,
        };
        Ok((loaded, area))
    }

    /// Переписывает отчёт на его месте. Ячейки рядом не затираются.
    pub(super) fn refill_report(
        &self,
        area: &str,
        grid: &ro_model::Grid,
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Operation>, EditError> {
        let (sheet, old) = self.report_area(area).ok_or(BookError::UnknownSheet)?;
        let title = &self.book.sheet(sheet).ok_or(BookError::UnknownSheet)?.name;
        // Имя можно переписать вручную, хоть на весь лист.
        if old.rows() as usize * old.columns() as usize > MAX_LOAD {
            return Err(explained(
                format!("имя {area} занимает больше {MAX_LOAD} ячеек, исправьте его"),
                format!("the name {area} covers more than {MAX_LOAD} cells, correct it"),
            ));
        }
        let width = grid.cells.first().map_or(0, Vec::len);
        check_size(width, grid.cells.len())?;
        let end = Cell::new(
            old.start.row + grid.cells.len() as u32 - 1,
            old.start.column + width as u32 - 1,
        );
        if end.row >= MAX_ROWS || end.column >= MAX_COLUMNS {
            return Err(EditError::PastEdge);
        }
        let range = Range::new(old.start, end);
        let occupied = self.occupied(sheet, range);
        if let Some(key) = occupied.iter().find(|key| !old.contains(key.cell)) {
            return Err(explained(
                format!(
                    "отчёту {area} мешает ячейка {}, освободите место",
                    self.address(*key)
                ),
                format!(
                    "the cell {} is in the way of the report {area}",
                    self.address(*key)
                ),
            ));
        }
        let mut writer = Writer::new(self, sheet, Vec::new());
        writer.report(grid, old.start, Some(old), stop)?;
        if range != old {
            writer.operations.push(mark(area, title, range));
        }
        Ok(writer.operations)
    }

    /// Имя листа без запрещённых знаков. Занятое имя дополняется номером.
    fn free_sheet_name(&self, wanted: &str) -> String {
        let clean: String = wanted
            .chars()
            .map(|letter| {
                if "[]:*?/\\".contains(letter) {
                    ' '
                } else {
                    letter
                }
            })
            .take(28)
            .collect();
        let clean = clean.trim().trim_matches('\'').to_owned();
        let clean = if clean.is_empty() {
            self.free_name()
        } else {
            clean
        };
        if self.book.sheet_by_name(&clean).is_none() {
            return clean;
        }
        (2..)
            .map(|number: u32| format!("{clean} {number}"))
            .find(|name| self.book.sheet_by_name(name).is_none())
            .unwrap_or(clean)
    }

    /// Имя таблицы из имени запроса.
    pub(crate) fn free_table(&self, wanted: &str) -> String {
        let mut clean: String = wanted
            .chars()
            .map(|letter| {
                if letter.is_alphanumeric() {
                    letter
                } else {
                    '_'
                }
            })
            .take(240)
            .collect();
        if !clean.starts_with(|letter: char| letter.is_alphabetic() || letter == '_') {
            clean.insert(0, '_');
        }
        if self.book.is_free_name(&clean) {
            return clean;
        }
        (1..)
            .map(|number: u32| format!("{clean}_{number}"))
            .find(|name| self.book.is_free_name(name))
            .unwrap_or(clean)
    }
}
