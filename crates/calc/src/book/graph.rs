use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::Book;
use crate::address::{Area, CellKey, Range, SheetId};
use crate::catalog;
use crate::eval::range_of;
use crate::syntax::{BinaryOp, Expr, SheetSpec};

const ROW_BLOCK: u32 = 128;
const COLUMN_BLOCK: u32 = 8;
/// Диапазон, покрывающий больше блоков, хранится в общем списке листа.
const MAX_BLOCKS: u64 = 64;

type Entries = Vec<(Range, CellKey)>;

/// Обратные зависимости: какие формулы читают ячейку.
#[derive(Debug, Clone, Default)]
pub(super) struct Graph {
    precedents: HashMap<CellKey, Vec<Area>>,
    points: HashMap<CellKey, Vec<CellKey>>,
    blocks: HashMap<(SheetId, u32, u32), Entries>,
    wide: HashMap<SheetId, Entries>,
    volatile: BTreeSet<CellKey>,
}

impl Graph {
    pub fn insert(&mut self, formula: CellKey, areas: Vec<Area>, volatile: bool) {
        for area in &areas {
            if area.range.is_single() {
                self.points
                    .entry(CellKey::new(area.sheet, area.range.start))
                    .or_default()
                    .push(formula);
                continue;
            }
            match blocks(area.range) {
                Some(blocks) => {
                    for (row, column) in blocks {
                        self.blocks
                            .entry((area.sheet, row, column))
                            .or_default()
                            .push((area.range, formula));
                    }
                }
                None => self
                    .wide
                    .entry(area.sheet)
                    .or_default()
                    .push((area.range, formula)),
            }
        }
        if volatile {
            self.volatile.insert(formula);
        }
        self.precedents.insert(formula, areas);
    }

    pub fn remove(&mut self, formula: CellKey) {
        for area in self.precedents.remove(&formula).unwrap_or_default() {
            if area.range.is_single() {
                let key = CellKey::new(area.sheet, area.range.start);
                if let Some(list) = self.points.get_mut(&key) {
                    list.retain(|known| *known != formula);
                    if list.is_empty() {
                        self.points.remove(&key);
                    }
                }
                continue;
            }
            let forget = |list: &mut Entries| list.retain(|(_, known)| *known != formula);
            match blocks(area.range) {
                Some(blocks) => {
                    for (row, column) in blocks {
                        if let Some(list) = self.blocks.get_mut(&(area.sheet, row, column)) {
                            forget(list);
                        }
                    }
                }
                None => {
                    if let Some(list) = self.wide.get_mut(&area.sheet) {
                        forget(list);
                    }
                }
            }
        }
        self.volatile.remove(&formula);
    }

    /// Забывает много формул за один проход по спискам.
    pub fn remove_all(&mut self, formulas: &HashSet<CellKey>) {
        if formulas.is_empty() {
            return;
        }
        self.points.retain(|_, list| {
            list.retain(|known| !formulas.contains(known));
            !list.is_empty()
        });
        self.blocks.retain(|_, list| {
            list.retain(|(_, known)| !formulas.contains(known));
            !list.is_empty()
        });
        self.wide.retain(|_, list| {
            list.retain(|(_, known)| !formulas.contains(known));
            !list.is_empty()
        });
        for formula in formulas {
            self.precedents.remove(formula);
            self.volatile.remove(formula);
        }
    }

    /// Формулы, которые читают хотя бы одну из ячеек. Каждый диапазон
    /// проверяется один раз, а не для каждой ячейки.
    pub fn dependents_of_many(&self, keys: &[CellKey], output: &mut Vec<CellKey>) {
        let mut columns: BTreeMap<(SheetId, u32), Vec<u32>> = BTreeMap::new();
        let mut touched = BTreeSet::new();
        for key in keys {
            let CellKey { sheet, cell } = *key;
            if let Some(list) = self.points.get(key) {
                output.extend(list);
            }
            columns
                .entry((sheet, cell.column))
                .or_default()
                .push(cell.row);
            touched.insert((sheet, cell.row / ROW_BLOCK, cell.column / COLUMN_BLOCK));
        }
        for rows in columns.values_mut() {
            rows.sort_unstable();
        }
        let is_read = |sheet: SheetId, range: &Range| {
            let known = (sheet, range.start.column)..=(sheet, range.end.column);
            columns.range(known).any(|(_, rows)| {
                let at = rows.partition_point(|row| *row < range.start.row);
                rows.get(at).is_some_and(|row| *row <= range.end.row)
            })
        };
        let mut collect = |sheet: SheetId, list: Option<&Entries>| {
            let list = list.into_iter().flatten();
            let read = list.filter(|(range, _)| is_read(sheet, range));
            output.extend(read.map(|(_, formula)| *formula));
        };
        for block in &touched {
            collect(block.0, self.blocks.get(block));
        }
        let sheets: BTreeSet<SheetId> = touched.iter().map(|block| block.0).collect();
        for sheet in sheets {
            collect(sheet, self.wide.get(&sheet));
        }
    }

    pub fn dependents(&self, key: CellKey, output: &mut Vec<CellKey>) {
        if let Some(list) = self.points.get(&key) {
            output.extend(list);
        }
        let block = (
            key.sheet,
            key.cell.row / ROW_BLOCK,
            key.cell.column / COLUMN_BLOCK,
        );
        let ranges = self
            .blocks
            .get(&block)
            .into_iter()
            .chain(self.wide.get(&key.sheet));
        output.extend(
            ranges
                .flatten()
                .filter(|(range, _)| range.contains(key.cell))
                .map(|(_, formula)| *formula),
        );
    }

    pub fn volatile(&self) -> impl Iterator<Item = CellKey> + '_ {
        self.volatile.iter().copied()
    }

    pub fn precedents(&self, formula: CellKey) -> &[Area] {
        self.precedents.get(&formula).map_or(&[], Vec::as_slice)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

fn blocks(range: Range) -> Option<impl Iterator<Item = (u32, u32)>> {
    let rows = range.start.row / ROW_BLOCK..=range.end.row / ROW_BLOCK;
    let columns = range.start.column / COLUMN_BLOCK..=range.end.column / COLUMN_BLOCK;
    let count =
        u64::from(rows.end() - rows.start() + 1) * u64::from(columns.end() - columns.start() + 1);
    (count <= MAX_BLOCKS)
        .then(|| rows.flat_map(move |row| columns.clone().map(move |column| (row, column))))
}

impl Book {
    /// Области, от которых зависит выражение, и признак изменчивости.
    pub(super) fn precedents(&self, home: CellKey, expr: &Expr) -> (Vec<Area>, bool) {
        let mut scan = Scan {
            book: self,
            home,
            areas: Vec::new(),
            volatile: false,
            names: Vec::new(),
        };
        scan.walk(expr);
        scan.areas
            .sort_unstable_by_key(|area| (area.sheet, area.range));
        scan.areas.dedup();
        (scan.areas, scan.volatile)
    }

    /// Ячейки и диапазоны, которые читает формула.
    pub fn precedents_of(&self, key: CellKey) -> &[Area] {
        self.graph.precedents(key)
    }

    /// То же, если области не зависят от вычислений, как у INDIRECT.
    pub(crate) fn fixed_precedents(&self, key: CellKey) -> Option<&[Area]> {
        let is_fixed = !self.graph.volatile.contains(&key);
        is_fixed.then(|| self.graph.precedents(key))
    }

    /// Формулы, которые напрямую читают ячейку.
    pub fn dependents_of(&self, key: CellKey) -> Vec<CellKey> {
        let mut output = Vec::new();
        self.graph.dependents(key, &mut output);
        output.sort_unstable();
        output.dedup();
        output
    }
}

struct Scan<'a> {
    book: &'a Book,
    home: CellKey,
    areas: Vec<Area>,
    volatile: bool,
    /// Имена, которые уже раскрываются. Защищает от рекурсивных определений.
    names: Vec<String>,
}

impl Scan<'_> {
    fn walk(&mut self, expr: &Expr) {
        expr.visit(&mut |node| self.node(node));
    }

    fn node(&mut self, node: &Expr) {
        match node {
            Expr::Reference(reference) => {
                let range = range_of(reference);
                self.add(reference.sheets.as_ref(), range);
            }
            Expr::Structured(reference) => {
                if let Ok(area) = self.book.resolve_structured(reference, self.home) {
                    self.areas.push(area);
                }
            }
            Expr::Name { sheets, name } => self.name(sheets.as_ref(), name),
            Expr::Call(name, _) => self.function(name),
            Expr::Function(name) => self.function(name),
            // Граница вычисляемого диапазона известна только при расчёте.
            Expr::Binary(BinaryOp::Range, left, right) => {
                let fixed = |side: &Expr| matches!(side, Expr::Reference(_));
                self.volatile |= !(fixed(left) && fixed(right));
            }
            _ => {}
        }
    }

    fn function(&mut self, name: &str) {
        self.volatile |= catalog::find(name).is_some_and(|entry| entry.volatile);
    }

    fn add(&mut self, sheets: Option<&SheetSpec>, range: Range) {
        if let Ok(sheets) = self.book.resolve_sheets(sheets, self.home.sheet) {
            self.areas
                .extend(sheets.into_iter().map(|sheet| Area::new(sheet, range)));
        }
    }

    fn name(&mut self, sheets: Option<&SheetSpec>, name: &str) {
        let key = name.to_lowercase();
        if self.names.contains(&key) {
            return;
        }
        if let Some(spec) = sheets.filter(|spec| spec.book.is_some()) {
            if let Some((spec, range)) = self.book.linked_name(spec, name) {
                self.add(Some(&spec), range);
            }
            return;
        }
        let sheet = match self.book.resolve_sheets(sheets, self.home.sheet) {
            Ok(found) => found[0],
            Err(_) => return,
        };
        if let Some(defined) = self.book.find_name(name, sheet) {
            let expr = defined.expr_at(self.home.cell);
            self.names.push(key);
            self.walk(&expr);
            self.names.pop();
        } else if let Some(area) = self.book.table_area(name) {
            self.areas.push(area);
        }
    }
}
