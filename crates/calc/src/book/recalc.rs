use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use super::cells::with_stack;
use super::parallel::{CHUNK, PATIENCE};
use super::places::{MIN_ROWS, Places};
use super::{
    Book, CalculationMode, CalculationState, Content, Formula, FormulaKind, Record, ValueSource,
};
use crate::address::{Area, Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range};
use crate::eval::{Evaluator, Outcome};
use crate::rich::{Annotation, split};
use crate::syntax::Expr;
use crate::value::{Array, ErrorKind, Value};

/// Стек потока расчёта. Нужен глубокой рекурсии LAMBDA.
const STACK: usize = 512 << 20;
/// Сколько раз одна формула может пересчитаться из-за изменения разлива.
const MAX_ROUNDS: usize = 64;
/// С какого числа изменённых ячеек зависимые формулы ищутся сразу для всех.
const MANY: usize = 1024;

/// Что произошло при пересчёте.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recalculation {
    /// Вычисленные формулы в порядке вычисления.
    pub evaluated: Vec<CellKey>,
    /// Ячейки, входящие в циклы.
    pub circular: Vec<CellKey>,
    /// Ячейки с неподдержанными функциями.
    pub unsupported: Vec<CellKey>,
}

impl Book {
    /// Пересчитывает последствия правок. В ручном режиме вычисляет только
    /// введённые формулы, а зависимые помечает устаревшими.
    pub fn recalculate(&mut self) -> Recalculation {
        if self.changed.is_empty() {
            return Recalculation::default();
        }
        match self.settings.mode {
            CalculationMode::Automatic => self.calculate_now(),
            CalculationMode::Manual => self.mark_stale(),
        }
    }

    /// Пересчитывает всё изменившееся независимо от режима.
    pub fn calculate_now(&mut self) -> Recalculation {
        let seeds: Vec<CellKey> = std::mem::take(&mut self.changed)
            .into_iter()
            .chain(self.graph.volatile())
            .collect();
        self.run(seeds)
    }

    /// Вычисляет все формулы заново, не доверяя сохранённым значениям.
    pub fn calculate_all(&mut self) -> Recalculation {
        self.changed.clear();
        let seeds = self.formula_keys();
        self.run(seeds)
    }

    fn formula_keys(&self) -> Vec<CellKey> {
        self.sheets
            .iter()
            .flat_map(|sheet| {
                sheet
                    .formulas()
                    .map(|(cell, _)| CellKey::new(sheet.id, cell))
            })
            .collect()
    }

    /// Строит граф заново. Нужен после изменения имён, таблиц и структуры.
    pub(super) fn rebuild(&mut self) {
        self.graph.clear();
        for key in self.formula_keys() {
            if let Some(formula) = self.formula(key).cloned() {
                let (areas, volatile) = self.precedents(key, &formula.expr);
                self.graph.insert(key, areas, volatile);
            }
            self.changed.insert(key);
        }
    }

    fn mark_stale(&mut self) -> Recalculation {
        // Список изменений сохраняется для последующего ручного расчёта.
        let edited: Vec<CellKey> = self
            .changed
            .iter()
            .copied()
            .filter(|key| {
                self.formula(*key).is_some()
                    && self
                        .record(*key)
                        .is_some_and(|r| r.source == ValueSource::None)
            })
            .collect();
        let seeds: Vec<CellKey> = self.changed.iter().copied().collect();
        let mut report = Recalculation::default();
        for key in edited {
            let outcome = with_stack(STACK, || self.evaluate(key));
            self.store(key, outcome, &mut report);
        }
        let (dirty, _) = self.affected(&seeds);
        for key in dirty {
            if !report.evaluated.contains(&key)
                && let Some(record) = self.record_mut(key)
            {
                record.state = CalculationState::Stale;
            }
        }
        report
    }

    fn run(&mut self, seeds: Vec<CellKey>) -> Recalculation {
        if seeds.is_empty() {
            return Recalculation::default();
        }
        self.set_running(true);
        let report = with_stack(STACK, || {
            let mut report = Recalculation::default();
            let mut counts: HashMap<CellKey, usize> = HashMap::new();
            let mut seeds = seeds;
            for _ in 0..MAX_ROUNDS * 4 {
                seeds = self.round(&seeds, &mut counts, &mut report);
                if seeds.is_empty() {
                    break;
                }
            }
            let mut seen = HashSet::new();
            report.evaluated.reverse();
            report.evaluated.retain(|key| seen.insert(*key));
            report.evaluated.reverse();
            report
        });
        self.set_running(false);
        report
    }

    fn set_running(&mut self, is_running: bool) {
        self.is_running = is_running;
        for sheet in &mut self.sheets {
            sheet.lookups.clear();
        }
    }

    /// Указатель значений столбца. Есть только во время пересчёта.
    pub(crate) fn places(&self, area: Area) -> Option<Arc<Places>> {
        if !self.is_running || area.range.columns() != 1 || area.range.rows() < MIN_ROWS {
            return None;
        }
        let sheet = self.sheets.iter().find(|sheet| sheet.id == area.sheet)?;
        sheet.places(area.range, self.environment.language)
    }

    /// Формулы, на которые влияют изменённые ячейки, и связи между ними.
    fn affected(&self, seeds: &[CellKey]) -> (Vec<CellKey>, Vec<Vec<usize>>) {
        let mut index: HashMap<CellKey, usize> = HashMap::new();
        let mut nodes: Vec<CellKey> = Vec::new();
        let mut edges: Vec<Vec<usize>> = Vec::new();
        let mut found = Vec::new();
        let is_bulk = seeds.len() > MANY;
        if is_bulk {
            self.graph.dependents_of_many(seeds, &mut found);
        }
        for seed in seeds {
            let owner = self.owner_of(*seed);
            if self.formula(owner).is_some() {
                found.push(owner);
            }
            if !is_bulk {
                self.graph.dependents(*seed, &mut found);
            }
            found.extend(
                self.blocked
                    .iter()
                    .filter(|(key, range)| key.sheet == seed.sheet && range.contains(seed.cell))
                    .map(|(key, _)| *key),
            );
        }
        let mut add = |key: CellKey, nodes: &mut Vec<CellKey>, edges: &mut Vec<Vec<usize>>| {
            *index.entry(key).or_insert_with(|| {
                nodes.push(key);
                edges.push(Vec::new());
                nodes.len() - 1
            })
        };
        for key in found.drain(..) {
            add(key, &mut nodes, &mut edges);
        }
        let mut at = 0;
        while at < nodes.len() {
            let key = nodes[at];
            self.graph.dependents(key, &mut found);
            if let Some(range) = self.spill_range(key) {
                for cell in range.cells().filter(|cell| *cell != key.cell) {
                    self.graph
                        .dependents(CellKey::new(key.sheet, cell), &mut found);
                }
            }
            found.sort_unstable();
            found.dedup();
            for dependent in found.drain(..) {
                let target = add(dependent, &mut nodes, &mut edges);
                edges[at].push(target);
            }
            at += 1;
        }
        (nodes, edges)
    }

    /// Один проход в порядке зависимостей. Возвращает ячейки, значения которых
    /// изменились из-за разлива после того, как их уже прочитали.
    fn round(
        &mut self,
        seeds: &[CellKey],
        counts: &mut HashMap<CellKey, usize>,
        report: &mut Recalculation,
    ) -> Vec<CellKey> {
        let (nodes, edges) = self.affected(seeds);
        let mut waiting = vec![0usize; nodes.len()];
        for target in edges.iter().flatten() {
            waiting[*target] += 1;
        }
        for key in &nodes {
            self.set_dirty(*key, true);
        }
        let mut ready: Vec<usize> = (0..nodes.len())
            .filter(|index| waiting[*index] == 0)
            .collect();
        let mut touched: Vec<CellKey> = Vec::new();
        // Формулы одного уровня не зависят друг от друга.
        while !ready.is_empty() {
            let level = std::mem::take(&mut ready);
            let started = Instant::now();
            let mut ahead: VecDeque<Outcome> = VecDeque::new();
            for (at, index) in level.iter().enumerate() {
                let left = level.len() - at;
                if ahead.is_empty() && left > 1 && started.elapsed() > PATIENCE {
                    let keys = level[at..].iter().take(CHUNK).map(|index| nodes[*index]);
                    ahead = self.evaluate_many(&keys.collect::<Vec<_>>(), STACK).into();
                }
                let known = touched.len();
                let prepared = ahead.pop_front();
                self.compute(nodes[*index], prepared, counts, report, &mut touched);
                if touched.len() != known {
                    // Разлив изменил ячейки, которые уже могли прочитать.
                    ahead.clear();
                }
                for target in &edges[*index] {
                    waiting[*target] -= 1;
                    if waiting[*target] == 0 {
                        ready.push(*target);
                    }
                }
            }
        }
        // Остались циклы и всё, что от них зависит.
        for key in &nodes {
            self.compute(*key, None, counts, report, &mut touched);
        }
        touched
    }

    fn set_dirty(&mut self, key: CellKey, dirty: bool) {
        let range = self.spill_range(key);
        if let Some(record) = self.record_mut(key) {
            record.dirty = dirty;
        }
        let Some(range) = range else { return };
        let Some(sheet) = self.sheet_mut(key.sheet) else {
            return;
        };
        let cells: Vec<Cell> = sheet.records_in(range).map(|(cell, _)| cell).collect();
        for cell in cells {
            if let Some(record) = sheet.record_mut(cell)
                && record.content == Content::Spilled(key.cell)
            {
                record.dirty = dirty;
            }
        }
    }

    fn is_dirty(&self, key: CellKey) -> bool {
        self.record(key).is_some_and(|record| record.dirty)
    }

    /// Вычисляет формулу, а перед ней всё, что она неожиданно прочитала.
    /// `prepared` — результат, который уже посчитал другой поток.
    fn compute(
        &mut self,
        key: CellKey,
        prepared: Option<Outcome>,
        counts: &mut HashMap<CellKey, usize>,
        report: &mut Recalculation,
        touched: &mut Vec<CellKey>,
    ) {
        let mut prepared = prepared.filter(|own| own.pending.is_none());
        let mut stack = vec![key];
        while let Some(top) = stack.last().copied() {
            if !self.is_dirty(top) {
                stack.pop();
                continue;
            }
            let outcome = prepared.take().unwrap_or_else(|| self.evaluate(top));
            match outcome.pending {
                None => {
                    let count = counts.entry(top).or_default();
                    *count += 1;
                    let settled = *count > MAX_ROUNDS;
                    let changed = self.store(top, outcome, report);
                    if !settled {
                        touched.extend(changed);
                    }
                    stack.pop();
                }
                Some(needed) => match stack.iter().position(|known| *known == needed) {
                    Some(start) => {
                        let members = stack.split_off(start);
                        self.resolve_cycle(&members, report);
                    }
                    None => stack.push(needed),
                },
            }
        }
    }

    fn resolve_cycle(&mut self, members: &[CellKey], report: &mut Recalculation) {
        for key in members {
            if !self.settings.iterate
                && let Some(record) = self.record_mut(*key)
            {
                record.value = Value::Number(0.0);
                record.annotation = None;
                record.state = CalculationState::Circular;
                record.source = ValueSource::Computed;
            }
            self.set_dirty(*key, false);
            report.evaluated.push(*key);
        }
        if !self.settings.iterate {
            report.circular.extend(members);
            return;
        }
        for _ in 0..self.settings.max_iterations.max(1) {
            let mut largest = 0.0f64;
            for key in members {
                let before = self.value(*key);
                let outcome = self.evaluate(*key);
                if outcome.pending.is_some() {
                    continue;
                }
                let after = match outcome.value {
                    Value::Array(array) => array.get(0, 0).clone(),
                    other => other,
                };
                let (after, annotation) = split(after);
                largest = largest.max(match (&before, &after) {
                    (Value::Number(a), Value::Number(b)) => (a - b).abs(),
                    (Value::Blank, Value::Number(b)) => b.abs(),
                    (a, b) if a == b => 0.0,
                    _ => f64::INFINITY,
                });
                if let Some(record) = self.record_mut(*key) {
                    record.value = after;
                    record.annotation = annotation;
                    record.state = CalculationState::Current;
                    record.source = ValueSource::Computed;
                }
            }
            if largest < self.settings.max_change {
                break;
            }
        }
    }

    /// Вычисляет выражение, не записывая его в книгу: диапазон диаграммы или
    /// проверку предложенной формулы. `home` нужен ссылкам без имени листа.
    pub fn calculate(&self, formula: &Formula, home: CellKey) -> Value {
        super::cells::with_stack(STACK, || {
            let outcome = Evaluator::new(self, home, true).run(&formula.expr);
            outcome.value.plain()
        })
    }

    /// То же для многих выражений подряд. Поток с большим стеком запускается
    /// один на все: условное форматирование считает их для каждой ячейки.
    pub fn calculate_each<T: Send>(
        &self,
        action: impl FnOnce(&dyn Fn(&Expr, CellKey) -> Value) -> T + Send,
    ) -> T {
        super::cells::with_stack(STACK, || {
            action(&|expr, home| {
                let outcome = Evaluator::new(self, home, true).run(expr);
                outcome.value.plain()
            })
        })
    }

    /// Области, на которые указывает выражение. `None` — это не ссылка или
    /// ссылка разрушена.
    pub fn areas(&self, formula: &Formula, home: CellKey) -> Option<Arc<[Area]>> {
        let value = super::cells::with_stack(STACK, || {
            Evaluator::new(self, home, true).evaluate_reference(&formula.expr)
        });
        match value {
            Value::Reference(areas) => Some(areas),
            _ => None,
        }
    }

    pub(super) fn evaluate(&self, key: CellKey) -> Outcome {
        match self.formula(key) {
            Some(formula) => {
                let formula = Arc::clone(formula);
                let array_mode = formula.kind != FormulaKind::Legacy;
                Evaluator::of_cell(self, key, array_mode).run(&formula.expr)
            }
            None => Outcome {
                value: self.value(key),
                pending: None,
                unsupported: None,
                uncertain: false,
            },
        }
    }

    /// Записывает результат. Возвращает ячейки разлива, значения которых изменились.
    fn store(
        &mut self,
        key: CellKey,
        outcome: Outcome,
        report: &mut Recalculation,
    ) -> Vec<CellKey> {
        report.evaluated.push(key);
        self.set_dirty(key, false);
        let Some(kind) = self.formula(key).map(|formula| formula.kind) else {
            return Vec::new();
        };
        if let Some(name) = outcome.unsupported {
            report.unsupported.push(key);
            if let Some(record) = self.record_mut(key) {
                // Значение из файла остаётся видимым, но считается ненадёжным.
                if record.source == ValueSource::None {
                    record.value = Book::missing_result();
                }
                record.state = CalculationState::Unsupported(name);
            }
            return Vec::new();
        }
        let state = if outcome.uncertain {
            CalculationState::Stale
        } else {
            CalculationState::Current
        };
        let (anchor, array, range) = self.place(key, kind, outcome.value);
        let (anchor, annotation) = split(anchor);
        let old = self.spilled_values(key);
        self.clear_spill(key);
        let mut changed = Vec::new();
        if let (Some(array), Some(range)) = (array, range) {
            self.spills.insert(key, range);
            for cell in range.cells().filter(|cell| *cell != key.cell) {
                let row = (cell.row - range.start.row) as usize;
                let column = (cell.column - range.start.column) as usize;
                let value = array
                    .broadcast(row, column)
                    .cloned()
                    .unwrap_or(Value::Error(ErrorKind::Na));
                let part = split(value);
                if old.get(&cell) != Some(&part) {
                    changed.push(CellKey::new(key.sheet, cell));
                }
                let (value, annotation) = part;
                self.put(
                    CellKey::new(key.sheet, cell),
                    Record {
                        content: Content::Spilled(key.cell),
                        value,
                        annotation,
                        state: state.clone(),
                        source: ValueSource::Computed,
                        dirty: false,
                    },
                );
            }
            changed.extend(
                old.keys()
                    .filter(|cell| !range.contains(**cell))
                    .map(|cell| CellKey::new(key.sheet, *cell)),
            );
        } else {
            changed.extend(old.keys().map(|cell| CellKey::new(key.sheet, *cell)));
        }
        if let Some(record) = self.record_mut(key) {
            record.value = anchor;
            record.annotation = annotation;
            record.state = state;
            record.source = ValueSource::Computed;
        }
        // Формулы, читающие изменённые ячейки разлива, нужно посчитать снова.
        changed.retain(|cell| !self.dependents_of(*cell).is_empty());
        changed
    }

    fn spilled_values(&self, owner: CellKey) -> HashMap<Cell, (Value, Option<Arc<Annotation>>)> {
        let (Some(range), Some(sheet)) = (self.spill_range(owner), self.sheet(owner.sheet)) else {
            return HashMap::new();
        };
        sheet
            .records_in(range)
            .filter(|(_, record)| record.content == Content::Spilled(owner.cell))
            .map(|(cell, record)| (cell, (record.value.clone(), record.annotation.clone())))
            .collect()
    }

    /// Определяет значение самой ячейки и область для остального результата.
    fn place(
        &mut self,
        key: CellKey,
        kind: FormulaKind,
        value: Value,
    ) -> (Value, Option<Arc<Array>>, Option<Range>) {
        self.blocked.remove(&key);
        if let FormulaKind::Array { rows, columns } = kind {
            let array = match value {
                Value::Array(array) => array,
                scalar => Arc::new(Array::filled(1, 1, scalar)),
            };
            let anchor = array.get(0, 0).clone();
            let end = Cell::new(key.cell.row + rows - 1, key.cell.column + columns - 1);
            let range = Range::new(key.cell, end);
            return (anchor, Some(array), (!range.is_single()).then_some(range));
        }
        let Value::Array(array) = value else {
            return (value, None, None);
        };
        let anchor = array.get(0, 0).clone();
        if array.len() == 1 || kind == FormulaKind::Legacy {
            return (anchor, None, None);
        }
        let row = key.cell.row as usize + array.rows() - 1;
        let column = key.cell.column as usize + array.columns() - 1;
        if row >= MAX_ROWS as usize || column >= MAX_COLUMNS as usize {
            return (Value::Error(ErrorKind::Spill), None, None);
        }
        let range = Range::new(key.cell, Cell::new(row as u32, column as u32));
        let occupied = self.sheet(key.sheet).is_some_and(|sheet| {
            sheet.records_in(range).any(|(cell, record)| {
                cell != key.cell && record.content != Content::Spilled(key.cell)
            })
        });
        if occupied {
            self.blocked.insert(key, range);
            return (Value::Error(ErrorKind::Spill), None, None);
        }
        (anchor, Some(array), Some(range))
    }
}
