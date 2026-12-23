//! Содержимое ячеек.

use std::collections::BTreeSet;

use ro_calc::syntax::{PrintStyle, RefStyle, print};
use ro_calc::{Cell, CellKey, Formula, FormulaKind, SheetId, Value};
use ro_i18n::Language;
use ro_sheets::{Entry, Workbook, parse_entry};

use super::super::script::{MAX_LITERAL, literal, number, truth};
use super::areas::ranges;
use super::{Scribe, Step, span};
use crate::excel::{areas, error_number};

/// Больше разных значений за один шаг записывать построчно незачем.
const MAX_GROUPS: usize = 500;

/// Что записать в ячейку.
#[derive(Debug, Clone, PartialEq)]
enum Entered {
    Nothing,
    Value(String),
    /// Формула в относительной записи: у соседних ячеек она одна.
    Formula(String, &'static str),
}

fn numbered(formula: &Formula, home: Cell) -> String {
    let style = PrintStyle {
        origin: home,
        references: RefStyle::R1C1,
        ..PrintStyle::display(Language::English)
    };
    print(&formula.expr, style)
}

/// Свойство, которое вернёт формуле её вид.
fn member(book: &Workbook, key: CellKey, formula: &Formula) -> &'static str {
    if formula.kind == FormulaKind::Legacy {
        return "FormulaArray";
    }
    let Cell { row, column } = key.cell;
    let near = [Cell::new(row + 1, column), Cell::new(row, column + 1)];
    let spills = near.into_iter().any(|cell| {
        let view = book.book.view(CellKey::new(key.sheet, cell));
        view.spilled_from == Some(key.cell)
    });
    if spills { "Formula2" } else { "Formula" }
}

/// `None` — такого значения код не выразит.
fn entered(book: &Workbook, key: CellKey) -> Option<Entered> {
    if let Some(formula) = book.book.formula(key) {
        let member = member(book, key, formula);
        return Some(Entered::Formula(numbered(formula, key.cell), member));
    }
    Some(Entered::Value(match book.book.value(key) {
        Value::Blank => return Some(Entered::Nothing),
        Value::Number(own) => number(own),
        Value::Bool(own) => truth(own).to_owned(),
        Value::Error(own) => format!("CVErr({})", error_number(own)),
        Value::Text(own) if own.chars().count() < MAX_LITERAL => {
            let is_text = book.format(key).number.code() == "@";
            let is_kept = is_text || Language::ALL.iter().all(|language| stays(&own, *language));
            match is_kept {
                true => literal(&own),
                // Апостроф не даёт программе принять текст за число или дату.
                false => literal(&format!("'{own}")),
            }
        }
        _ => return None,
    }))
}

/// Останется ли текст текстом, если его ввести в ячейку.
fn stays(text: &str, language: Language) -> bool {
    match parse_entry(text, language, 0.0) {
        Entry::Value {
            value: Value::Text(own),
            ..
        } => *own == *text,
        _ => false,
    }
}

impl Scribe {
    pub(super) fn contents(
        &mut self,
        step: &Step<'_>,
        sheet: SheetId,
        cells: &BTreeSet<Cell>,
    ) -> bool {
        let book = step.now;
        if book.layout(sheet).is_none() {
            return true;
        }
        let mut groups: Vec<(Entered, BTreeSet<Cell>)> = Vec::new();
        let mut is_done = true;
        for cell in cells {
            let Some(own) = entered(book, CellKey::new(sheet, *cell)) else {
                is_done = false;
                continue;
            };
            // Соседние ячейки чаще всего похожи, поэтому поиск идёт с конца.
            match groups.iter().rposition(|(known, _)| *known == own) {
                Some(at) => {
                    groups[at].1.insert(*cell);
                }
                None if groups.len() >= MAX_GROUPS => return false,
                None => groups.push((own, BTreeSet::from([*cell]))),
            }
        }
        self.go(book, sheet);
        for (own, cells) in &groups {
            let areas = areas(cells);
            match own {
                Entered::Nothing => {
                    for range in ranges(&areas) {
                        self.script.code(format!("{range}.ClearContents"));
                    }
                }
                Entered::Value(value) => {
                    for range in ranges(&areas) {
                        self.script.code(format!("{range}.Value = {value}"));
                    }
                }
                // Адреса в формуле отсчитываются от первой ячейки области.
                Entered::Formula(_, member) => {
                    for area in areas {
                        let key = CellKey::new(sheet, area.start);
                        let text = book.book.formula_text(key, Language::English);
                        let text = text.unwrap_or_default();
                        let text = text.trim_start_matches('{').trim_end_matches('}');
                        if text.chars().count() > MAX_LITERAL {
                            is_done = false;
                            continue;
                        }
                        self.script
                            .code(format!("{}.{member} = {}", span(area), literal(text)));
                    }
                }
            }
        }
        is_done
    }
}
