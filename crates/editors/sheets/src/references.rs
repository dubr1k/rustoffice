//! Ссылки вне ячеек: источники диаграмм, имена, условное форматирование и
//! проверка данных.

use ro_calc::syntax::{
    self, Expr, PrintStyle, RefStyle, StructureEdit, restructure, wrap_references,
};
use ro_calc::{Cell, Range, SheetId};
use ro_i18n::Language;

use crate::StructureChange;

/// Обновляет ссылки формулы. `home` — лист, к которому относятся ссылки без
/// имени листа. `None` означает, что формула не разобрана.
pub fn rewrite_formula(
    text: &str,
    home: Option<(SheetId, &str)>,
    changes: &[StructureChange],
) -> Option<String> {
    follow_changes(text, home, changes, StructureChange::rewrite)
}

/// То же для определённого имени книги или листа `home`.
pub fn rewrite_name(
    text: &str,
    home: Option<(SheetId, &str)>,
    changes: &[StructureChange],
) -> Option<String> {
    let follow = |text: &str| follow_changes(text, home, changes, StructureChange::rewrite_name);
    follow(text).or_else(|| {
        // Несколько областей печати имя перечисляет без скобок, а в формуле
        // запятая вне скобок ничего не значит.
        let updated = follow(&format!("({text})"))?;
        let inner = updated.strip_prefix('(')?.strip_suffix(')')?;
        Some(inner.to_owned())
    })
}

fn follow_changes(
    text: &str,
    home: Option<(SheetId, &str)>,
    changes: &[StructureChange],
    rewrite: fn(&StructureChange, Expr, &str) -> Expr,
) -> Option<String> {
    let mut expr = parse(text)?;
    let mut home = Home::new(home);
    let mut is_changed = false;
    for change in changes {
        let updated = rewrite(change, expr.clone(), &home.name);
        is_changed |= updated != expr;
        expr = updated;
        home.follow(change);
    }
    Some(finish(text, &expr, is_changed))
}

/// Правило листа: его области и формулы. Относительные ссылки в формулах
/// отсчитываются от первой ячейки области, поэтому её удаление их не ломает.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetRule {
    pub ranges: Vec<Range>,
    pub formulas: Vec<String>,
}

impl SheetRule {
    /// Правило после всех изменений. Если области не осталось, правило
    /// исчезло вместе с ячейками. `None` означает, что формула не разобрана.
    pub fn rewrite(&self, home: (SheetId, &str), changes: &[StructureChange]) -> Option<Self> {
        let parsed: Option<Vec<Expr>> = self.formulas.iter().map(|text| parse(text)).collect();
        let mut formulas: Vec<(Expr, bool)> =
            parsed?.into_iter().map(|expr| (expr, false)).collect();
        let mut ranges = self.ranges.clone();
        let mut sheet = Home::new(Some(home));
        for change in changes {
            let edit = match change {
                StructureChange::Cells { sheet, edit, .. } if *sheet == home.0 => Some(*edit),
                _ => None,
            };
            let moved: Vec<Range> = match edit {
                Some(edit) => ranges
                    .iter()
                    .filter_map(|known| edit.range(*known))
                    .collect(),
                None => ranges.clone(),
            };
            if moved.is_empty() {
                return Some(Self {
                    ranges: moved,
                    formulas: self.formulas.clone(),
                });
            }
            for (expr, is_changed) in &mut formulas {
                let updated = match edit {
                    Some(edit) => follow(expr, &ranges, &moved, edit, &sheet.name),
                    None => change.rewrite(expr.clone(), &sheet.name),
                };
                *is_changed |= updated != *expr;
                *expr = updated;
            }
            ranges = moved;
            sheet.follow(change);
        }
        let texts = self.formulas.iter().zip(&formulas);
        Some(Self {
            ranges,
            formulas: texts
                .map(|(text, (expr, is_changed))| finish(text, expr, *is_changed))
                .collect(),
        })
    }
}

/// Формула правила после правки его листа. Одна запись служит всем ячейкам
/// области, а правка может разделить ячейку и её ссылку. Поэтому выбирается
/// запись, верная для большинства: для начала, середины и конца области.
fn follow(
    expr: &Expr,
    ranges: &[Range],
    moved: &[Range],
    edit: StructureEdit,
    sheet: &str,
) -> Expr {
    let (old, new) = (corner(ranges), corner(moved));
    let distance = |from: Cell, to: Cell| {
        (
            i64::from(to.row) - i64::from(from.row),
            i64::from(to.column) - i64::from(from.column),
        )
    };
    let mut variants: Vec<(usize, Expr)> = Vec::new();
    for line in bases(ranges, edit) {
        let base = match edit.is_rows() {
            true => Cell::new(line, old.column),
            false => Cell::new(old.row, line),
        };
        let image = match (edit.index(line), edit.is_rows()) {
            (Some(line), true) => Cell::new(line, base.column),
            (Some(line), false) => Cell::new(base.row, line),
            (None, _) => continue,
        };
        let (rows, columns) = distance(old, base);
        let own = wrap_references(expr.clone(), rows, columns);
        let own = restructure(own, sheet, sheet, edit);
        let (rows, columns) = distance(image, new);
        let own = wrap_references(own, rows, columns);
        match variants.iter_mut().find(|(_, known)| *known == own) {
            Some((count, _)) => *count += 1,
            None => variants.push((1, own)),
        }
    }
    let best = variants.iter().map(|(count, _)| *count).max();
    let found = variants.into_iter().find(|(count, _)| Some(*count) == best);
    found.map_or_else(|| expr.clone(), |(_, expr)| expr)
}

/// Уцелевшие строки или столбцы области, по которым выбирается запись.
fn bases(ranges: &[Range], edit: StructureEdit) -> Vec<u32> {
    let (at, count) = edit.span();
    let spans = || {
        ranges.iter().map(|range| match edit.is_rows() {
            true => (range.start.row, range.end.row),
            false => (range.start.column, range.end.column),
        })
    };
    let survives = |line: &u32| edit.index(*line).is_some();
    let mut lines: Vec<u32> = spans()
        .flat_map(|(low, high)| [low, low + (high - low) / 2, high])
        .filter(survives)
        .collect();
    if lines.is_empty() {
        let beside = [at.checked_sub(1), at.checked_add(count)];
        lines = spans()
            .flat_map(|(low, high)| {
                let inside = move |line: &u32| (low..=high).contains(line);
                beside.into_iter().flatten().filter(inside)
            })
            .filter(survives)
            .collect();
    }
    lines.sort_unstable();
    lines
}

/// Сдвигает относительные ссылки формул вместе с первой ячейкой их области.
/// Оставшиеся ячейки проверяются так же, как раньше.
pub(crate) fn shift_formulas(formulas: Vec<&mut String>, old: Cell, new: Cell) {
    let rows = i64::from(new.row) - i64::from(old.row);
    let columns = i64::from(new.column) - i64::from(old.column);
    if (rows, columns) == (0, 0) {
        return;
    }
    for text in formulas {
        if let Some(expr) = parse(text) {
            let moved = wrap_references(expr.clone(), rows, columns);
            *text = finish(text, &moved, moved != expr);
        }
    }
}

/// Переносит области и формулы правила вслед за структурой книги. `false`
/// означает, что областей не осталось.
pub(crate) fn follow_rule(
    ranges: &mut Vec<Range>,
    formulas: Vec<&mut String>,
    home: (SheetId, &str),
    change: &StructureChange,
) -> bool {
    let known = SheetRule {
        ranges: ranges.clone(),
        formulas: formulas.iter().map(|text| (*text).clone()).collect(),
    };
    let Some(updated) = known.rewrite(home, std::slice::from_ref(change)) else {
        return true;
    };
    if updated.ranges.is_empty() {
        return false;
    }
    *ranges = updated.ranges;
    for (text, updated) in formulas.into_iter().zip(updated.formulas) {
        *text = updated;
    }
    true
}

/// Левый верхний угол всех областей.
pub(crate) fn corner(ranges: &[Range]) -> Cell {
    let row = ranges.iter().map(|range| range.start.row).min();
    let column = ranges.iter().map(|range| range.start.column).min();
    Cell::new(row.unwrap_or(0), column.unwrap_or(0))
}

/// Имя листа, на котором стоит формула, по ходу переименований.
struct Home {
    sheet: Option<SheetId>,
    name: String,
}

impl Home {
    fn new(home: Option<(SheetId, &str)>) -> Self {
        Self {
            sheet: home.map(|(sheet, _)| sheet),
            name: home.map_or("", |(_, name)| name).to_owned(),
        }
    }

    fn follow(&mut self, change: &StructureChange) {
        if let StructureChange::Rename { sheet, to, .. } = change
            && self.sheet == Some(*sheet)
        {
            self.name.clone_from(to);
        }
    }
}

pub(crate) fn parse(text: &str) -> Option<Expr> {
    let text = format!("={text}");
    syntax::parse(&text, Language::English, RefStyle::A1, Cell::default()).ok()
}

/// Запись формулы без изменений остаётся прежней до последнего знака.
pub(crate) fn finish(text: &str, expr: &Expr, is_changed: bool) -> String {
    if is_changed {
        syntax::print(expr, PrintStyle::file())
    } else {
        text.to_owned()
    }
}
