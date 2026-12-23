//! Правка правил. Каждая правка записывает полный набор правил листа.

use ro_calc::{MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_i18n::Phrase;

use super::{BoundKind, Condition, ConditionalRule, without};
use crate::references::parse;
use crate::{EditError, LockScope, Operation, SheetsTransaction, Workbook};

const LABEL: Phrase = Phrase::new("Условное форматирование", "Conditional formatting");
const MISSING: Phrase = Phrase::new(
    "на листе нет правила с таким номером",
    "the sheet has no rule with this number",
);
const KEPT: Phrase = Phrase::new(
    "это правило программа не разбирает и сохраняет без изменений",
    "RustOffice does not understand this rule and keeps it unchanged",
);
const PLAIN: Phrase = Phrase::new(
    "выберите, чем выделять ячейки: заливку, цвет или начертание",
    "choose how to highlight the cells: a fill, a color or a font style",
);
const BAD: Phrase = Phrase::new(
    "условие правила заполнено не полностью или с ошибкой",
    "the condition of the rule is incomplete or invalid",
);
const MANY: Phrase = Phrase::new(
    "на листе слишком много правил или областей",
    "the sheet has too many rules or areas",
);

/// Больше правил и областей окно и файл не принимают.
const MAX_RULES: usize = 1000;
const MAX_RANGES: usize = 1024;

impl Workbook {
    /// Правила листа по старшинству.
    pub fn rules(&self, sheet: SheetId) -> &[ConditionalRule] {
        self.layout(sheet).map_or(&[], |layout| &layout.rules)
    }

    /// Новое правило. `place` равно нулю у самого старшего.
    pub fn add_rule(
        &self,
        sheet: SheetId,
        rule: ConditionalRule,
        place: usize,
    ) -> Result<SheetsTransaction, EditError> {
        check(&rule)?;
        let mut rules = self.rules(sheet).to_vec();
        rules.insert(place.min(rules.len()), rule);
        self.set_rules(sheet, rules)
    }

    pub fn replace_rule(
        &self,
        sheet: SheetId,
        index: usize,
        rule: ConditionalRule,
    ) -> Result<SheetsTransaction, EditError> {
        check(&rule)?;
        let mut rules = self.rules(sheet).to_vec();
        *own(&mut rules, index)? = rule;
        self.set_rules(sheet, rules)
    }

    pub fn remove_rule(
        &self,
        sheet: SheetId,
        index: usize,
    ) -> Result<SheetsTransaction, EditError> {
        let mut rules = self.rules(sheet).to_vec();
        own(&mut rules, index)?;
        rules.remove(index);
        self.set_rules(sheet, rules)
    }

    /// Ставит правило на другое место: старшее важнее.
    pub fn move_rule(
        &self,
        sheet: SheetId,
        index: usize,
        to: usize,
    ) -> Result<SheetsTransaction, EditError> {
        let mut rules = self.rules(sheet).to_vec();
        own(&mut rules, index)?;
        let rule = rules.remove(index);
        rules.insert(to.min(rules.len()), rule);
        self.set_rules(sheet, rules)
    }

    /// Снимает правила с области. На остальных ячейках они остаются.
    pub fn clear_rules(&self, sheet: SheetId, area: Range) -> Result<SheetsTransaction, EditError> {
        let rules = self.rules(sheet).iter().cloned();
        let rules = rules.filter_map(|rule| {
            if rule.is_foreign() || !rule.touches(area) {
                return Some(rule);
            }
            let known = rule.ranges.iter();
            let left: Vec<Range> = known.flat_map(|range| without(*range, area)).collect();
            (!left.is_empty()).then(|| rule.on(left))
        });
        self.set_rules(sheet, rules.collect())
    }

    fn set_rules(
        &self,
        sheet: SheetId,
        rules: Vec<ConditionalRule>,
    ) -> Result<SheetsTransaction, EditError> {
        if rules.len() > MAX_RULES || rules.iter().any(|rule| rule.ranges.len() > MAX_RANGES) {
            return Err(EditError::Rule(MANY));
        }
        let mut operations = Vec::new();
        if self.rules(sheet) != rules {
            operations.push(Operation::SetRules { sheet, rules });
        }
        Ok(SheetsTransaction::new(LABEL, operations))
    }

    /// Защита листа и сводная таблица запрещают менять правила и в Excel.
    pub(crate) fn check_rules_lock(&self, sheet: SheetId) -> Result<(), EditError> {
        let mut locks = self.locks.iter();
        let lock = locks.find(|lock| lock.sheet == Some(sheet) && lock.scope == LockScope::Cells);
        lock.map_or(Ok(()), |lock| Err(EditError::Locked(lock.reason)))
    }

    pub(crate) fn apply_rules(
        &mut self,
        sheet: SheetId,
        rules: &[ConditionalRule],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.rules;
        Ok(Operation::SetRules {
            sheet,
            rules: std::mem::replace(known, rules.to_vec()),
        })
    }
}

/// Правило, которое можно менять.
fn own(rules: &mut [ConditionalRule], index: usize) -> Result<&mut ConditionalRule, EditError> {
    match rules.get_mut(index) {
        None => Err(EditError::Rule(MISSING)),
        Some(rule) if rule.is_foreign() => Err(EditError::Rule(KEPT)),
        Some(rule) => Ok(rule),
    }
}

fn check(rule: &ConditionalRule) -> Result<(), EditError> {
    let is_inside = |range: &Range| range.end.row < MAX_ROWS && range.end.column < MAX_COLUMNS;
    if rule.ranges.is_empty() || !rule.ranges.iter().all(is_inside) {
        return Err(EditError::Book(ro_calc::BookError::OutOfSheet));
    }
    let is_valid = match &rule.condition {
        Condition::Compare {
            comparison, second, ..
        } => comparison.is_pair() == second.is_some(),
        Condition::Text { text, .. } => {
            !text.is_empty() && text.len() <= 255 && !text.chars().any(char::is_control)
        }
        Condition::Top {
            count, is_percent, ..
        } => (1..=if *is_percent { 100 } else { 1000 }).contains(count),
        Condition::Average { deviations, .. } => *deviations <= 3,
        // Автоматическая граница есть только у гистограммы.
        Condition::Scale(stops) => {
            let mut stops_kinds = stops.iter().map(|stop| stop.bound.kind);
            matches!(stops.len(), 2 | 3) && stops_kinds.all(|kind| kind != BoundKind::Automatic)
        }
        Condition::Bar(bar) => bar.lengths.0 <= bar.lengths.1 && bar.lengths.1 <= 100,
        Condition::Icons(icons) => {
            let mut bounds = icons.bounds.iter();
            icons.bounds.len() == icons.set.count() && bounds.all(|(bound, _)| bound.has_value())
        }
        Condition::Foreign(_) => return Err(EditError::Rule(KEPT)),
        _ => true,
    };
    let mut formulas = rule.condition.formulas();
    let is_readable = |text: &String| !text.is_empty() && parse(text).is_some();
    let test = rule.condition.test(rule.corner());
    if !is_valid || !formulas.all(is_readable) || test.is_some_and(|text| parse(&text).is_none()) {
        return Err(EditError::Rule(BAD));
    }
    if rule.condition.has_format() && rule.format.is_empty() && !rule.stops {
        return Err(EditError::Rule(PLAIN));
    }
    Ok(())
}
