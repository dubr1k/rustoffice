//! Оформление ячеек: записывается только то, что изменилось.

use std::collections::BTreeSet;

use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_sheets::{CellBorder, CellFormat, HorizontalAlign, VerticalAlign, Workbook};

use super::super::script::{literal, number, rgb, truth};
use super::areas::{bounds, ranges};
use super::{Scribe, Step, span};
use crate::excel::{areas, line_style};

/// Больше ячеек границы не сравниваются по одной.
const MAX_CELLS: u64 = 200_000;

fn size(range: Range) -> u64 {
    u64::from(range.rows()) * u64::from(range.columns())
}

const LEFT: usize = 0;
const RIGHT: usize = 1;
const TOP: usize = 2;
const BOTTOM: usize = 3;

fn changes(was: &CellFormat, now: &CellFormat) -> Vec<String> {
    let mut output = Vec::new();
    let mut add = |is_changed: bool, line: String| {
        if is_changed {
            output.push(line);
        }
    };
    add(
        was.number != now.number,
        format!(".NumberFormat = {}", literal(now.number.code())),
    );
    add(
        was.font != now.font,
        format!(".Font.Name = {}", literal(&now.font)),
    );
    add(
        was.size != now.size,
        format!(".Font.Size = {}", number(now.size)),
    );
    for (name, old, new) in [
        ("Font.Bold", was.bold, now.bold),
        ("Font.Italic", was.italic, now.italic),
        ("Font.Strikethrough", was.strike, now.strike),
        ("WrapText", was.wrap, now.wrap),
        ("Locked", was.is_locked, now.is_locked),
        ("FormulaHidden", was.hides_formula, now.hides_formula),
    ] {
        add(old != new, format!(".{name} = {}", truth(new)));
    }
    let line = match now.underline {
        true => "xlUnderlineStyleSingle",
        false => "xlUnderlineStyleNone",
    };
    add(
        was.underline != now.underline,
        format!(".Font.Underline = {line}"),
    );
    add(
        was.color != now.color,
        match now.color {
            Some(own) => format!(".Font.Color = {}", rgb(own)),
            None => ".Font.ColorIndex = xlAutomatic".to_owned(),
        },
    );
    add(
        was.fill != now.fill,
        match now.fill {
            Some(own) => format!(".Interior.Color = {}", rgb(own)),
            None => ".Interior.Pattern = xlNone".to_owned(),
        },
    );
    let side = match now.horizontal {
        HorizontalAlign::General => "xlGeneral",
        HorizontalAlign::Left => "xlLeft",
        HorizontalAlign::Center => "xlCenter",
        HorizontalAlign::Right => "xlRight",
    };
    add(
        was.horizontal != now.horizontal,
        format!(".HorizontalAlignment = {side}"),
    );
    let side = match now.vertical {
        VerticalAlign::Top => "xlTop",
        VerticalAlign::Center => "xlCenter",
        VerticalAlign::Bottom => "xlBottom",
    };
    add(
        was.vertical != now.vertical,
        format!(".VerticalAlignment = {side}"),
    );
    output
}

/// Линия с одной стороны ячейки. Общую линию может хранить соседняя.
fn line(book: &Workbook, key: CellKey, side: usize) -> Option<CellBorder> {
    let own = |key| book.format(key).borders;
    own(key)[side].or_else(|| {
        let Cell { row, column } = key.cell;
        let near = match side {
            LEFT => Cell::new(row, column.checked_sub(1)?),
            RIGHT => Cell::new(row, column + 1),
            TOP => Cell::new(row.checked_sub(1)?, column),
            _ => Cell::new(row + 1, column),
        };
        let back = [RIGHT, LEFT, BOTTOM, TOP][side];
        own(CellKey::new(key.sheet, near))[back]
    })
}

/// Свойства линии после `.Borders(…)`.
fn drawn(border: Option<CellBorder>) -> Vec<String> {
    let Some(own) = border else {
        return vec![".LineStyle = xlNone".to_owned()];
    };
    let (style, weight) = line_style(own.line);
    let style = match style {
        -4118 => "xlDot",
        -4115 => "xlDash",
        4 => "xlDashDot",
        5 => "xlDashDotDot",
        13 => "xlSlantDashDot",
        -4119 => "xlDouble",
        _ => "xlContinuous",
    };
    let weight = match weight {
        1 => "xlHairline",
        -4138 => "xlMedium",
        4 => "xlThick",
        _ => "xlThin",
    };
    let mut output = vec![format!(".LineStyle = {style}")];
    // Толщина двойной линии одна.
    if style != "xlDouble" {
        output.push(format!(".Weight = {weight}"));
    }
    if let Some(color) = own.color {
        output.push(format!(".Color = {}", rgb(color)));
    }
    output
}

impl Scribe {
    pub(super) fn look(&mut self, step: &Step<'_>, sheet: SheetId, cells: &BTreeSet<Cell>) -> bool {
        if step.now.layout(sheet).is_none() {
            return true;
        }
        let mut groups: Vec<(Vec<String>, BTreeSet<Cell>)> = Vec::new();
        let mut framed: BTreeSet<Cell> = BTreeSet::new();
        for cell in cells {
            let key = CellKey::new(sheet, *cell);
            let (was, now) = (step.was.format(key), step.now.format(key));
            if was.borders != now.borders {
                framed.insert(*cell);
            }
            let own = changes(was, now);
            if own.is_empty() {
                continue;
            }
            match groups.iter_mut().rev().find(|(known, _)| *known == own) {
                Some((_, cells)) => {
                    cells.insert(*cell);
                }
                None => groups.push((own, BTreeSet::from([*cell]))),
            }
        }
        for (lines, cells) in &groups {
            self.go(step.now, sheet);
            for range in ranges(&areas(cells)) {
                self.script.with(&range, lines);
            }
        }
        framed.is_empty() || self.borders(step, sheet, &framed)
    }

    fn borders(&mut self, step: &Step<'_>, sheet: SheetId, framed: &BTreeSet<Cell>) -> bool {
        let Some(around) = bounds(framed) else {
            return true;
        };
        // Рамку рисуют вокруг выделения, а соседние ячейки меняются с ней.
        let chosen = step.before.range();
        let is_chosen = step.before.sheet == sheet
            && size(chosen) <= MAX_CELLS
            && chosen.intersection(&around).is_some();
        let range = if is_chosen { chosen } else { around };
        if size(range) > MAX_CELLS {
            return false;
        }
        let Some(own) = sides(step, sheet, range) else {
            return false;
        };
        self.go(step.now, sheet);
        let known: Vec<Kind> = own.iter().filter_map(|(_, own)| *own).collect();
        if let [first, _, ..] = known[..]
            && known
                .iter()
                .all(|own| own.is_same && own.line == first.line)
        {
            let target = format!("{}.Borders", span(range));
            self.script.with(&target, &drawn(first.line));
            return true;
        }
        for (edge, own) in own {
            if let Some(own) = own.filter(|own| own.is_new) {
                let target = format!("{}.Borders({edge})", span(range));
                self.script.with(&target, &drawn(own.line));
            }
        }
        true
    }
}

/// Линии одного вида: например, все внутренние вертикальные.
#[derive(Clone, Copy)]
struct Kind {
    line: Option<CellBorder>,
    is_new: bool,
    is_same: bool,
}

/// `None` — таких линий в диапазоне нет.
type Side = (&'static str, Option<Kind>);

/// Линии диапазона по видам. `None` — линии одного вида изменились по-разному,
/// и одной строкой их не описать.
fn sides(step: &Step<'_>, sheet: SheetId, range: Range) -> Option<[Side; 6]> {
    let Range { start, end } = range;
    let part = |first: (u32, u32), last: (u32, u32), side: usize| {
        if first.0 > last.0 || first.1 > last.1 {
            return Some(None);
        }
        let cells = Range::new(Cell::new(first.0, first.1), Cell::new(last.0, last.1));
        let mut own: Option<Option<CellBorder>> = None;
        let (mut is_new, mut is_same) = (false, true);
        for cell in cells.cells() {
            let key = CellKey::new(sheet, cell);
            let now = line(step.now, key, side);
            is_new |= line(&step.was, key, side) != now;
            is_same &= *own.get_or_insert(now) == now;
        }
        let kind = |line| Kind {
            line,
            is_new,
            is_same,
        };
        (is_same || !is_new).then(|| own.map(kind))
    };
    let (first, last) = ((start.row, start.column), (end.row, end.column));
    let inner = |own: u32| own.checked_sub(1);
    let vertical = match inner(last.1) {
        Some(column) => part(first, (last.0, column), RIGHT)?,
        None => None,
    };
    let horizontal = match inner(last.0) {
        Some(row) => part(first, (row, last.1), BOTTOM)?,
        None => None,
    };
    Some([
        ("xlEdgeLeft", part(first, (last.0, first.1), LEFT)?),
        ("xlEdgeTop", part(first, (first.0, last.1), TOP)?),
        ("xlEdgeBottom", part((last.0, first.1), last, BOTTOM)?),
        ("xlEdgeRight", part((first.0, last.1), last, RIGHT)?),
        ("xlInsideVertical", vertical),
        ("xlInsideHorizontal", horizontal),
    ])
}
