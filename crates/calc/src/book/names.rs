use std::sync::Arc;

use ro_i18n::Language;

use super::{Book, BookError, Formula, FormulaKind};
use crate::address::{Area, Cell, CellKey, Range, SheetId, parse_column};
use crate::syntax::{Corner, Expr, SheetSpec, StructuredItem, StructuredRef, wrap_references};
use crate::value::ErrorKind;

/// Имя книги или листа.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "WrittenName", into = "WrittenName")]
pub struct DefinedName {
    pub name: String,
    /// Лист, которым ограничено имя.
    pub scope: Option<SheetId>,
    pub source: String,
    /// Выражение в том виде, в каком оно относится к ячейке A1.
    pub expr: Arc<Expr>,
    /// Есть ли ссылки без `$`. Они отсчитываются от ячейки, где имя
    /// использовано.
    is_relative: bool,
}

/// Запись имени для обмена: выражение передаётся формулой.
#[derive(serde::Serialize, serde::Deserialize)]
struct WrittenName {
    name: String,
    scope: Option<SheetId>,
    formula: Formula,
}

impl From<WrittenName> for DefinedName {
    fn from(own: WrittenName) -> Self {
        Self::new(&own.name, own.scope, own.formula)
    }
}

impl From<DefinedName> for WrittenName {
    fn from(own: DefinedName) -> Self {
        Self {
            name: own.name,
            scope: own.scope,
            formula: Formula {
                source: own.source,
                expr: own.expr,
                kind: super::FormulaKind::Dynamic,
            },
        }
    }
}

impl DefinedName {
    fn new(name: &str, scope: Option<SheetId>, formula: Formula) -> Self {
        let mut output = Self {
            name: name.into(),
            scope,
            source: String::new(),
            expr: Arc::clone(&formula.expr),
            is_relative: false,
        };
        output.replace(formula);
        output
    }

    pub(super) fn replace(&mut self, formula: Formula) {
        let is_relative = |corner: &Corner| {
            let axes = [corner.row, corner.column];
            axes.iter().flatten().any(|axis| !axis.absolute)
        };
        self.is_relative = false;
        formula.expr.visit(&mut |node| {
            if let Expr::Reference(reference) = node {
                self.is_relative |= is_relative(&reference.start);
                self.is_relative |= reference.end.as_ref().is_some_and(is_relative);
            }
        });
        self.source = formula.source;
        self.expr = formula.expr;
    }

    /// Выражение для формулы в этой ячейке.
    pub fn expr_at(&self, cell: Cell) -> Arc<Expr> {
        if !self.is_relative {
            return Arc::clone(&self.expr);
        }
        let (rows, columns) = (i64::from(cell.row), i64::from(cell.column));
        Arc::new(wrap_references((*self.expr).clone(), rows, columns))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableColumn {
    pub name: String,
}

/// Таблица листа. Диапазон включает заголовок и строку итогов.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub name: String,
    pub sheet: SheetId,
    pub range: Range,
    pub columns: Vec<TableColumn>,
    pub has_header: bool,
    pub has_totals: bool,
    /// Строки таблицы скрывает её собственный фильтр, а не пользователь.
    #[serde(default)]
    pub is_filtered: bool,
}

impl Table {
    /// Строки между заголовком и итогами.
    pub fn data(&self) -> Range {
        Range {
            start: Cell::new(
                self.range.start.row + u32::from(self.has_header),
                self.range.start.column,
            ),
            end: Cell::new(
                self.range.end.row - u32::from(self.has_totals),
                self.range.end.column,
            ),
        }
    }
}

impl Book {
    pub fn names(&self) -> &[DefinedName] {
        &self.names
    }

    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    pub fn define_name(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        text: &str,
    ) -> Result<(), BookError> {
        self.define_name_in(name, scope, text, self.environment.language)
    }

    /// То же для выражения, записанного на заданном языке.
    pub fn define_name_in(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        text: &str,
        language: Language,
    ) -> Result<(), BookError> {
        if !is_valid_name(name) {
            return Err(BookError::InvalidName(name.into()));
        }
        let formula = Formula::parse(text, language, FormulaKind::Dynamic, Cell::default())?;
        self.names
            .retain(|known| !(known.scope == scope && same_name(&known.name, name)));
        self.names.push(DefinedName::new(name, scope, formula));
        self.rebuild();
        Ok(())
    }

    pub fn remove_name(&mut self, name: &str, scope: Option<SheetId>) -> bool {
        let before = self.names.len();
        self.names
            .retain(|known| !(known.scope == scope && same_name(&known.name, name)));
        let removed = self.names.len() < before;
        if removed {
            self.rebuild();
        }
        removed
    }

    pub fn add_table(&mut self, table: Table) {
        self.tables
            .retain(|known| !same_name(&known.name, &table.name));
        self.tables.push(table);
        self.rebuild();
    }

    /// Имя листа важнее одноимённого имени книги.
    pub(crate) fn find_name(&self, name: &str, sheet: SheetId) -> Option<&DefinedName> {
        let candidates = || {
            self.names
                .iter()
                .filter(|known| same_name(&known.name, name))
        };
        candidates()
            .find(|known| known.scope == Some(sheet))
            .or_else(|| candidates().find(|known| known.scope.is_none()))
    }

    pub(crate) fn table_area(&self, name: &str) -> Option<Area> {
        let table = self
            .tables
            .iter()
            .find(|table| same_name(&table.name, name))?;
        Some(Area::new(table.sheet, table.data()))
    }

    pub(crate) fn resolve_sheets(
        &self,
        spec: Option<&SheetSpec>,
        home: SheetId,
    ) -> Result<Vec<SheetId>, ErrorKind> {
        let Some(spec) = spec else {
            return Ok(vec![home]);
        };
        if spec.book.is_some() {
            return self.linked_sheets(spec).ok_or(ErrorKind::Ref);
        }
        let index = |name: &str| {
            let wanted = name.to_lowercase();
            self.sheets
                .iter()
                .position(|sheet| sheet.name.to_lowercase() == wanted)
                .ok_or(ErrorKind::Ref)
        };
        let first = index(&spec.first)?;
        let last = match &spec.last {
            Some(last) => index(last)?,
            None => first,
        };
        Ok(self.sheets[first.min(last)..=first.max(last)]
            .iter()
            .map(|sheet| sheet.id)
            .collect())
    }

    pub(crate) fn resolve_structured(
        &self,
        reference: &StructuredRef,
        home: CellKey,
    ) -> Result<Area, ErrorKind> {
        let table = match &reference.table {
            Some(name) => self
                .tables
                .iter()
                .find(|table| same_name(&table.name, name))
                .ok_or(ErrorKind::Name)?,
            // Без имени ссылка относится к таблице, в которой стоит формула.
            None => self
                .tables
                .iter()
                .find(|table| table.sheet == home.sheet && table.range.contains(home.cell))
                .ok_or(ErrorKind::Value)?,
        };
        let data = table.data();
        let header = table.has_header.then_some(table.range.start.row);
        let totals = table.has_totals.then_some(table.range.end.row);
        let mut rows: Option<(u32, u32)> = None;
        let items: &[StructuredItem] = if reference.items.is_empty() {
            &[StructuredItem::Data]
        } else {
            &reference.items
        };
        for item in items {
            let (from, to) = match item {
                StructuredItem::All => (table.range.start.row, table.range.end.row),
                StructuredItem::Data => (data.start.row, data.end.row),
                StructuredItem::Headers => header.map(|row| (row, row)).ok_or(ErrorKind::Ref)?,
                StructuredItem::Totals => totals.map(|row| (row, row)).ok_or(ErrorKind::Ref)?,
                StructuredItem::ThisRow => {
                    let row = home.cell.row;
                    if home.sheet != table.sheet || !(data.start.row..=data.end.row).contains(&row)
                    {
                        return Err(ErrorKind::Value);
                    }
                    (row, row)
                }
            };
            rows = Some(rows.map_or((from, to), |(a, b)| (a.min(from), b.max(to))));
        }
        let (from, to) = rows.ok_or(ErrorKind::Ref)?;
        let column = |name: &str| {
            table
                .columns
                .iter()
                .position(|column| same_name(&column.name, name))
                .map(|index| table.range.start.column + index as u32)
                .ok_or(ErrorKind::Ref)
        };
        let (first, last) = match &reference.columns {
            None => (table.range.start.column, table.range.end.column),
            Some((first, None)) => {
                let index = column(first)?;
                (index, index)
            }
            Some((first, Some(last))) => (column(first)?, column(last)?),
        };
        Ok(Area::new(
            table.sheet,
            Range::new(Cell::new(from, first), Cell::new(to, last)),
        ))
    }
}

pub(super) fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

pub(super) fn is_valid_name(name: &str) -> bool {
    let starts = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '\\'));
    let body = name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?'));
    let digits = name.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let letters = &name[..name.len() - digits.len()];
    let like_cell = Cell::parse(name).is_some() && parse_column(letters).is_some();
    let reserved = matches!(
        name.to_ascii_uppercase().as_str(),
        "R" | "C" | "TRUE" | "FALSE"
    );
    starts && body && !like_cell && !reserved && name.chars().count() <= 255
}
