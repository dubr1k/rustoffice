use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ro_i18n::Language;

use super::places::{Lookups, Places};
use super::{Book, BookError};
use crate::address::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use crate::functions;
use crate::rich::Annotation;
use crate::syntax::{Expr, PrintStyle, RefStyle, parse, print};
use crate::value::{ErrorKind, Value};

/// Как формула ведёт себя с массивами.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum FormulaKind {
    /// Старая формула: диапазон сводится к одной ячейке.
    #[default]
    Legacy,
    /// Результат разливается по соседним ячейкам.
    Dynamic,
    /// Формула массива Ctrl+Shift+Enter с заданным размером.
    Array { rows: u32, columns: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    /// Английская запись без знака равенства и служебных префиксов.
    pub source: String,
    pub expr: Arc<Expr>,
    pub kind: FormulaKind,
}

impl Formula {
    /// Разбирает введённый текст и проверяет число аргументов функций.
    pub fn parse(
        text: &str,
        language: Language,
        kind: FormulaKind,
        origin: Cell,
    ) -> Result<Self, BookError> {
        deep(text.len(), || {
            let expr = parse(text, language, RefStyle::A1, origin)?;
            let expr = expr.transform(&mut restore_operators);
            let mut wrong = None;
            expr.visit(&mut |node| {
                if let Expr::Call(name, arguments) = node
                    && wrong.is_none()
                    && !functions::accepts(name, arguments.len())
                {
                    wrong = Some(name.clone());
                }
            });
            match wrong {
                Some(name) => Err(BookError::Arguments(name)),
                None => Ok(Self::from_expr(expr, kind)),
            }
        })
    }

    pub fn from_expr(expr: Expr, kind: FormulaKind) -> Self {
        Self {
            source: print(&expr, PrintStyle::display(Language::English)),
            expr: Arc::new(expr),
            kind,
        }
    }

    /// Формула, которую не удалось разобрать. Текст и сохранённое значение
    /// остаются как в файле, вычислять её движок отказывается.
    pub fn unparsed(text: &str, kind: FormulaKind) -> Self {
        Self::from_expr(Expr::Unparsed(text.to_owned()), kind)
    }

    /// Запись для показа со знаком равенства.
    pub fn display(&self, language: Language) -> String {
        match language {
            Language::English => format!("={}", self.source),
            Language::Russian => format!("={}", print(&self.expr, PrintStyle::display(language))),
        }
    }

    /// Запись для файла, без знака равенства.
    pub fn for_file(&self) -> String {
        print(&self.expr, PrintStyle::file())
    }
}

/// В файле `@` и `#` записаны служебными функциями. Возвращаем им обычный вид.
fn restore_operators(node: Expr) -> Expr {
    match node {
        Expr::Invoke(callee, mut arguments) if arguments.len() == 1 => match callee.as_ref() {
            Expr::Name { sheets: None, name } if name.eq_ignore_ascii_case("SINGLE") => {
                Expr::Implicit(Box::new(arguments.remove(0)))
            }
            Expr::Name { sheets: None, name } if name.eq_ignore_ascii_case("ANCHORARRAY") => {
                Expr::Spill(Box::new(arguments.remove(0)))
            }
            _ => Expr::Invoke(callee, arguments),
        },
        other => other,
    }
}

/// Выполняет действие с запасом стека, если выражение может быть глубоким.
pub(crate) fn deep<T: Send>(length: usize, action: impl FnOnce() -> T + Send) -> T {
    if length < 800 {
        return action();
    }
    with_stack(64 << 20, action)
}

/// Запускает действие в потоке с большим стеком. Память выделяется системой
/// только по мере использования.
pub(crate) fn with_stack<T: Send>(bytes: usize, action: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("calc".into())
            .stack_size(bytes)
            .spawn_scoped(scope, action);
        match thread.map(|handle| handle.join()) {
            Ok(Ok(value)) => value,
            Ok(Err(panic)) => std::panic::resume_unwind(panic),
            Err(error) => panic!("не удалось запустить поток расчёта: {error}"),
        }
    })
}

/// Состояние расчёта ячейки.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum CalculationState {
    /// Значение соответствует текущим данным.
    #[default]
    Current,
    /// Входные данные изменились или зависят от ненадёжного значения.
    Stale,
    /// Ячейка входит в цикл.
    Circular,
    /// Функция или источник, которые движок не вычисляет.
    Unsupported(String),
}

/// Откуда взято значение.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ValueSource {
    /// Введено пользователем.
    #[default]
    Input,
    /// Вычислено движком.
    Computed,
    /// Сохранено в файле другой программой.
    Cached,
    /// Значения нет.
    None,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Content {
    Constant,
    Formula(Arc<Formula>),
    /// Часть результата другой ячейки.
    Spilled(Cell),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Record {
    pub content: Content,
    pub value: Value,
    /// Поля, формат или чтение. У обычной ячейки их нет.
    pub annotation: Option<Arc<Annotation>>,
    pub state: CalculationState,
    pub source: ValueSource,
    /// Ожидает вычисления в текущем пересчёте.
    pub dirty: bool,
}

impl Record {
    pub fn is_uncertain(&self) -> bool {
        matches!(
            self.state,
            CalculationState::Stale | CalculationState::Unsupported(_)
        )
    }
}

/// Полные сведения о ячейке для интерфейса, CLI и MCP.
#[derive(Debug, Clone, PartialEq)]
pub struct CellView {
    pub value: Value,
    pub formula: Option<Arc<Formula>>,
    pub source: ValueSource,
    pub state: CalculationState,
    /// Ячейка с формулой, результат которой показан здесь.
    pub spilled_from: Option<Cell>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetData {
    pub id: SheetId,
    pub name: String,
    /// Столбцы, внутри которых строки. Формулы чаще читают столбцы.
    pub(crate) columns: BTreeMap<u32, BTreeMap<u32, Record>>,
    /// Строки, скрытые вручную. Влияют на SUBTOTAL с кодом больше 100.
    pub hidden_rows: BTreeSet<u32>,
    /// Строки, скрытые фильтром.
    pub filtered_rows: BTreeSet<u32>,
    #[serde(skip)]
    pub(super) lookups: Lookups,
}

impl SheetData {
    pub(crate) fn new(id: SheetId, name: &str) -> Self {
        Self {
            id,
            name: name.into(),
            columns: BTreeMap::new(),
            hidden_rows: BTreeSet::new(),
            filtered_rows: BTreeSet::new(),
            lookups: Lookups::default(),
        }
    }

    /// Указатель значений столбца, если он уже окупается. Пока в столбце есть
    /// непосчитанные формулы, его нет.
    pub(crate) fn places(&self, range: Range, language: Language) -> Option<Arc<Places>> {
        let (column, first, last) = (range.start.column, range.start.row, range.end.row);
        self.lookups.get((column, first, last), || {
            let mut output = Places::default();
            for (cell, record) in self.records_in(range) {
                if record.dirty {
                    return None;
                }
                output.uncertain |= record.is_uncertain();
                output.has_rich |=
                    matches!(record.annotation.as_deref(), Some(Annotation::Rich(_)));
                match record.annotation.as_deref() {
                    Some(Annotation::Rich(rich)) if rich.is_entity() => {
                        let own = Value::Rich(Arc::clone(rich));
                        output.add(cell.row, &own, language);
                    }
                    _ => output.add(cell.row, &record.value, language),
                }
            }
            Some(output)
        })
    }

    pub(crate) fn record(&self, cell: Cell) -> Option<&Record> {
        self.columns.get(&cell.column)?.get(&cell.row)
    }

    pub(crate) fn record_mut(&mut self, cell: Cell) -> Option<&mut Record> {
        self.lookups.forget(cell.column);
        self.columns.get_mut(&cell.column)?.get_mut(&cell.row)
    }

    pub(crate) fn insert(&mut self, cell: Cell, record: Record) {
        self.lookups.forget(cell.column);
        self.columns
            .entry(cell.column)
            .or_default()
            .insert(cell.row, record);
    }

    pub(crate) fn remove(&mut self, cell: Cell) -> Option<Record> {
        self.lookups.forget(cell.column);
        let column = self.columns.get_mut(&cell.column)?;
        let record = column.remove(&cell.row);
        if column.is_empty() {
            self.columns.remove(&cell.column);
        }
        record
    }

    pub(crate) fn records_in(&self, range: Range) -> impl Iterator<Item = (Cell, &Record)> {
        self.columns
            .range(range.start.column..=range.end.column)
            .flat_map(move |(column, rows)| {
                rows.range(range.start.row..=range.end.row)
                    .map(move |(row, record)| (Cell::new(*row, *column), record))
            })
    }

    /// Занятые ячейки и их значения, по столбцам.
    pub fn values(&self) -> impl Iterator<Item = (Cell, &Value)> {
        self.columns.iter().flat_map(|(column, rows)| {
            rows.iter()
                .map(move |(row, record)| (Cell::new(*row, *column), &record.value))
        })
    }

    /// Формулы листа.
    pub fn formulas(&self) -> impl Iterator<Item = (Cell, &Arc<Formula>)> {
        self.columns.iter().flat_map(|(column, rows)| {
            rows.iter()
                .filter_map(move |(row, record)| match &record.content {
                    Content::Formula(formula) => Some((Cell::new(*row, *column), formula)),
                    _ => None,
                })
        })
    }

    pub fn cell_count(&self) -> usize {
        self.columns.values().map(BTreeMap::len).sum()
    }

    /// Последние занятые строка и столбец.
    pub fn extent(&self) -> Cell {
        let column = self.columns.keys().next_back().copied().unwrap_or(0);
        let row = self
            .columns
            .values()
            .filter_map(|rows| rows.keys().next_back())
            .max()
            .copied()
            .unwrap_or(0);
        Cell::new(row, column)
    }

    /// Есть ли в области значения или формулы.
    pub fn has_content(&self, range: Range) -> bool {
        self.records_in(range).any(|(_, record)| {
            !record.value.is_blank() || !matches!(record.content, Content::Constant)
        })
    }

    /// Связная область данных вокруг ячейки: её окружают пустые строки и
    /// столбцы или край листа.
    pub fn region(&self, cell: Cell) -> Range {
        let mut area = Range::cell(cell);
        loop {
            let known = area;
            let left = area.start.column.saturating_sub(1);
            let right = (area.end.column + 1).min(MAX_COLUMNS - 1);
            // Строки сначала: проверка столбца обходит всю высоту области.
            let line = |row| Range::new(Cell::new(row, left), Cell::new(row, right));
            while area.start.row > 0 && self.has_content(line(area.start.row - 1)) {
                area.start.row -= 1;
            }
            while area.end.row + 1 < MAX_ROWS && self.has_content(line(area.end.row + 1)) {
                area.end.row += 1;
            }
            let top = area.start.row.saturating_sub(1);
            let bottom = (area.end.row + 1).min(MAX_ROWS - 1);
            let side = |column| Range::new(Cell::new(top, column), Cell::new(bottom, column));
            if area.start.column > 0 && self.has_content(side(left)) {
                area.start.column = left;
            }
            if area.end.column + 1 < MAX_COLUMNS && self.has_content(side(right)) {
                area.end.column = right;
            }
            if area == known {
                return area;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }
}

/// Прежнее содержимое ячейки вместе с сохранённым значением. Нужно отмене:
/// повторный ввод формулы потерял бы значение, которое движок не вычисляет.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StoredCell {
    record: Option<Record>,
    /// Результат формулы в соседних ячейках.
    spill: Option<(Range, Vec<(Cell, Value)>)>,
}

impl StoredCell {
    /// То же содержимое после правки строения книги: `cell` даёт новые адреса
    /// соседних ячеек, `formula` — новую запись формулы.
    pub fn moved(
        mut self,
        cell: impl Fn(Cell) -> Option<Cell>,
        formula: impl FnOnce(&Formula) -> Formula,
    ) -> Self {
        if let Some(record) = &mut self.record
            && let Content::Formula(known) = &mut record.content
        {
            *known = Arc::new(formula(known));
        }
        self.spill = self.spill.and_then(|(range, values)| {
            let range = Range::new(cell(range.start)?, cell(range.end)?);
            let values = values.into_iter();
            let values = values.map(|(place, value)| Some((cell(place)?, value)));
            Some((range, values.collect::<Option<_>>()?))
        });
        self
    }
}

impl Book {
    /// Запоминает содержимое ячейки до правки.
    pub fn store_cell(&self, key: CellKey) -> StoredCell {
        let record = self.record(key);
        let record = record.filter(|record| !matches!(record.content, Content::Spilled(_)));
        let spill = self.spills.get(&key).zip(self.sheet(key.sheet));
        StoredCell {
            record: record.cloned(),
            spill: spill.map(|(range, sheet)| {
                let cells = sheet.records_in(*range);
                let own = cells.filter(|(_, part)| part.content == Content::Spilled(key.cell));
                let values = own.map(|(cell, part)| (cell, part.value.clone()));
                (*range, values.collect())
            }),
        }
    }

    /// Возвращает содержимое, полученное от [`Book::store_cell`].
    pub fn restore_cell(&mut self, key: CellKey, stored: StoredCell) -> Result<(), BookError> {
        self.check_cell(key)?;
        self.detach(key);
        match stored.record {
            Some(Record {
                content: Content::Formula(formula),
                value,
                annotation,
                state,
                source,
                ..
            }) => {
                self.attach(key, formula, value, source);
                if let Some(record) = self.record_mut(key) {
                    record.annotation = annotation;
                    record.state = state;
                }
                // Область могли занять, пока формулы не было.
                if let Some((range, values)) = stored.spill
                    && values.iter().all(|(cell, _)| {
                        let place = CellKey::new(key.sheet, *cell);
                        self.record(place).is_none()
                    })
                {
                    self.load_spilled(key, range, &values);
                }
            }
            Some(record) => self.put(key, record),
            None => {}
        }
        self.changed.insert(key);
        Ok(())
    }

    pub(crate) fn record(&self, key: CellKey) -> Option<&Record> {
        self.sheet(key.sheet)?.record(key.cell)
    }

    pub(crate) fn record_mut(&mut self, key: CellKey) -> Option<&mut Record> {
        self.sheet_mut(key.sheet)?.record_mut(key.cell)
    }

    /// Ячейка с формулой, которая отвечает за значение.
    pub(crate) fn owner_of(&self, key: CellKey) -> CellKey {
        match self.record(key).map(|record| &record.content) {
            Some(Content::Spilled(owner)) => CellKey::new(key.sheet, *owner),
            _ => key,
        }
    }

    pub fn value(&self, key: CellKey) -> Value {
        self.record(key)
            .map(|record| record.value.clone())
            .unwrap_or_default()
    }

    pub fn view(&self, key: CellKey) -> CellView {
        match self.record(key) {
            None => CellView {
                value: Value::Blank,
                formula: None,
                source: ValueSource::None,
                state: CalculationState::Current,
                spilled_from: None,
            },
            Some(record) => CellView {
                value: record.value.clone(),
                formula: match &record.content {
                    Content::Formula(formula) => Some(Arc::clone(formula)),
                    _ => None,
                },
                source: record.source,
                state: record.state.clone(),
                spilled_from: match &record.content {
                    Content::Spilled(owner) => Some(*owner),
                    _ => None,
                },
            },
        }
    }

    pub fn formula(&self, key: CellKey) -> Option<&Arc<Formula>> {
        match &self.record(key)?.content {
            Content::Formula(formula) => Some(formula),
            _ => None,
        }
    }

    /// Область, которую занимает результат формулы.
    pub fn spill_range(&self, key: CellKey) -> Option<Range> {
        self.spills.get(&key).copied()
    }

    fn check_cell(&self, key: CellKey) -> Result<(), BookError> {
        if self.sheet(key.sheet).is_none() {
            return Err(BookError::UnknownSheet);
        }
        if key.cell.row >= MAX_ROWS || key.cell.column >= MAX_COLUMNS {
            return Err(BookError::OutOfSheet);
        }
        // Член старой формулы массива меняется только вместе с ней.
        let owner = self.owner_of(key);
        let is_fixed = owner != key
            && self
                .formula(owner)
                .is_some_and(|formula| matches!(formula.kind, FormulaKind::Array { .. }));
        if is_fixed {
            return Err(BookError::ArrayMember(key));
        }
        Ok(())
    }

    /// Записывает постоянное значение. `Blank` очищает ячейку.
    /// Зависимые ячейки обновит [`Book::recalculate`].
    pub fn set_value(&mut self, key: CellKey, value: Value) -> Result<(), BookError> {
        self.check_cell(key)?;
        self.detach(key);
        if !value.is_blank() {
            self.put(
                key,
                Record {
                    content: Content::Constant,
                    value,
                    annotation: None,
                    state: CalculationState::Current,
                    source: ValueSource::Input,
                    dirty: false,
                },
            );
        }
        self.changed.insert(key);
        Ok(())
    }

    pub fn set_formula(&mut self, key: CellKey, formula: Arc<Formula>) -> Result<(), BookError> {
        self.check_cell(key)?;
        if let FormulaKind::Array { rows, columns } = formula.kind {
            let last = Cell::new(key.cell.row + rows - 1, key.cell.column + columns - 1);
            if rows == 0 || columns == 0 || last.row >= MAX_ROWS || last.column >= MAX_COLUMNS {
                return Err(BookError::OutOfSheet);
            }
        }
        self.detach(key);
        self.attach(key, formula, Value::Blank, ValueSource::None);
        self.changed.insert(key);
        Ok(())
    }

    /// Разбирает и записывает формулу, введённую пользователем.
    pub fn enter_formula(&mut self, key: CellKey, text: &str) -> Result<(), BookError> {
        let language = self.environment.language;
        let formula = Formula::parse(text, language, FormulaKind::Dynamic, key.cell)?;
        self.set_formula(key, Arc::new(formula))
    }

    /// Загружает ячейку из файла. Сохранённое значение остаётся видимым, пока
    /// не изменятся входные данные или не будет запрошен полный расчёт.
    pub fn load_formula(
        &mut self,
        key: CellKey,
        formula: Arc<Formula>,
        cached: Option<Value>,
    ) -> Result<(), BookError> {
        self.check_cell(key)?;
        self.detach(key);
        match cached {
            Some(value) => {
                let is_dynamic = formula.kind == FormulaKind::Dynamic;
                let is_blocked = matches!(value, Value::Error(ErrorKind::Value | ErrorKind::Spill));
                self.attach(key, formula, value, ValueSource::Cached);
                if is_dynamic && is_blocked {
                    // Файл не хранит, какая ячейка помешала массиву. Любая правка
                    // ниже или правее заставит вычислить его заново.
                    let end = Cell::new(MAX_ROWS - 1, MAX_COLUMNS - 1);
                    self.blocked.insert(key, Range::new(key.cell, end));
                }
            }
            None => {
                self.attach(key, formula, Value::Blank, ValueSource::None);
                self.changed.insert(key);
            }
        }
        Ok(())
    }

    /// Загружает из файла введённое значение. Пересчёт оно не вызывает.
    pub fn load_value(&mut self, key: CellKey, value: Value) -> Result<(), BookError> {
        self.set_value(key, value)?;
        self.changed.remove(&key);
        Ok(())
    }

    /// Загружает сохранённую часть массива, принадлежащую другой ячейке.
    pub fn load_spilled(&mut self, owner: CellKey, range: Range, values: &[(Cell, Value)]) {
        self.spills.insert(owner, range);
        for (cell, value) in values {
            if *cell != owner.cell && range.contains(*cell) {
                self.put(
                    CellKey::new(owner.sheet, *cell),
                    Record {
                        content: Content::Spilled(owner.cell),
                        value: value.clone(),
                        annotation: None,
                        state: CalculationState::Current,
                        source: ValueSource::Cached,
                        dirty: false,
                    },
                );
            }
        }
    }

    pub(crate) fn put(&mut self, key: CellKey, record: Record) {
        if let Some(sheet) = self.sheet_mut(key.sheet) {
            sheet.insert(key.cell, record);
        }
    }

    fn attach(&mut self, key: CellKey, formula: Arc<Formula>, value: Value, source: ValueSource) {
        let (areas, volatile) = self.precedents(key, &formula.expr);
        self.graph.insert(key, areas, volatile);
        self.put(
            key,
            Record {
                content: Content::Formula(formula),
                value,
                annotation: None,
                state: CalculationState::Current,
                source,
                dirty: false,
            },
        );
    }

    /// Убирает прежнее содержимое вместе с разлитым результатом.
    fn detach(&mut self, key: CellKey) {
        let Some(record) = self.record(key) else {
            return;
        };
        match record.content.clone() {
            Content::Formula(_) => {
                self.graph.remove(key);
                self.blocked.remove(&key);
                for cell in self.clear_spill(key) {
                    self.changed.insert(CellKey::new(key.sheet, cell));
                }
            }
            Content::Spilled(owner) => {
                // Ввод поверх результата: формула-владелец узнает о помехе.
                self.changed.insert(CellKey::new(key.sheet, owner));
            }
            Content::Constant => {}
        }
        if let Some(sheet) = self.sheet_mut(key.sheet) {
            sheet.remove(key.cell);
        }
    }

    /// Удаляет разлитые значения и возвращает освобождённые ячейки.
    pub(crate) fn clear_spill(&mut self, owner: CellKey) -> Vec<Cell> {
        let Some(range) = self.spills.remove(&owner) else {
            return Vec::new();
        };
        let Some(sheet) = self.sheet_mut(owner.sheet) else {
            return Vec::new();
        };
        let cells: Vec<Cell> = sheet
            .records_in(range)
            .filter(|(_, record)| record.content == Content::Spilled(owner.cell))
            .map(|(cell, _)| cell)
            .collect();
        for cell in &cells {
            sheet.remove(*cell);
        }
        cells
    }

    /// Ошибка для ячейки, чьё значение посчитать нельзя и нечем заменить.
    pub(crate) fn missing_result() -> Value {
        Value::Error(ErrorKind::Name)
    }
}
