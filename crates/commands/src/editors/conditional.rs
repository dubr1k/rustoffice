//! Условное форматирование XLSX для CLI и MCP.

use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, DataBar, Highlights, IconRule,
    IconSet, Look, Period, RuleFormat, ScaleStop, TextMatch, Workbook, operand, operand_text,
    rule_formula,
};
use serde_json::{Map, Value, json};

use super::message;
use super::sheets::resolve;
use crate::formatting::parse_color;
use crate::rule::{DatePeriod, RuleEdit, When};
use crate::scratch::Scratch;
use crate::{Change, CommandError};

const LOW: [u8; 3] = [0xF8, 0x69, 0x6B];
const HIGH: [u8; 3] = [0x63, 0xBE, 0x7B];
const BAR: [u8; 3] = [0x63, 0x8E, 0xC6];

fn invalid(russian: &'static str, english: &'static str) -> CommandError {
    CommandError::invalid(&Phrase::new(russian, english))
}

/// Номер правила из запроса считается с единицы.
fn place(number: usize) -> Result<usize, CommandError> {
    let wrong = || invalid("номера правил начинаются с 1", "rule numbers start at 1");
    number.checked_sub(1).ok_or_else(wrong)
}

pub(super) fn set(
    scratch: &mut Scratch<Workbook>,
    edit: &RuleEdit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, &edit.at)?;
    let priority = edit.priority.map(place).transpose()?;
    let known = match edit.rule {
        Some(number) => {
            let index = place(number)?;
            let rule = book.rules(sheet).get(index).ok_or_else(|| {
                invalid(
                    "на листе нет правила с таким номером",
                    "the sheet has no rule with this number",
                )
            })?;
            Some((index, rule.clone()))
        }
        None => None,
    };
    let mut rule = match &known {
        // Одно имя листа указывает на правило, а не меняет его область.
        Some((_, rule)) if is_sheet(book, &edit.at) => rule.clone(),
        Some((_, rule)) => rule.clone().on(vec![range]),
        None => ConditionalRule::new(vec![range], Condition::Repeated { is_unique: false }),
    };
    match (edit.when, &known) {
        (Some(when), _) => rule.condition = condition(when, edit, book, language)?,
        (None, None) => {
            return Err(invalid(
                "для нового правила укажите when",
                "a new rule needs when",
            ));
        }
        (None, Some(_)) if has_condition(edit) => {
            return Err(invalid(
                "чтобы изменить условие, повторите when",
                "repeat when to change the condition",
            ));
        }
        (None, Some(_)) => {}
    }
    let has_format = rule.condition.has_format();
    if !has_format && (sets_format(edit) || edit.stop == Some(true)) {
        return Err(invalid(
            "шкала, гистограмма и значки не сочетаются с оформлением и stop",
            "scales, data bars and icons take neither formatting nor stop",
        ));
    }
    match has_format {
        true => restyle(&mut rule.format, edit)?,
        false => (rule.format, rule.stops) = (RuleFormat::default(), false),
    }
    if let Some(stop) = edit.stop {
        rule.stops = stop;
    }
    let before = known
        .as_ref()
        .map(|(_, rule)| summary(rule, language))
        .unwrap_or_default();
    let after = summary(&rule, language);
    let at = book.address(CellKey::new(sheet, rule.corner()));
    let action = match &known {
        Some((index, _)) => book.replace_rule(sheet, *index, rule),
        None => book.add_rule(sheet, rule, priority.unwrap_or(0)),
    };
    scratch.commit(action.map_err(|error| message(&error))?)?;
    if let (Some((index, _)), Some(to)) = (&known, priority) {
        let action = scratch.model().move_rule(sheet, *index, to);
        scratch.commit(action.map_err(|error| message(&error))?)?;
    }
    Ok(vec![Change {
        at,
        before,
        after,
        ..Change::default()
    }])
}

pub(super) fn remove(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    rule: Option<usize>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    let list = |book: &Workbook| {
        let rules = book.rules(sheet).iter();
        let lines: Vec<String> = rules.map(|rule| summary(rule, language)).collect();
        lines.join("; ")
    };
    let before = list(book);
    let action = match rule {
        Some(number) => book.remove_rule(sheet, place(number)?),
        // Имя листа снимает правила и с пустых ячеек.
        None => book.clear_rules(sheet, area(book, at, range)),
    };
    scratch.commit(action.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: list(scratch.model()),
        ..Change::default()
    }])
}

pub(super) fn area(book: &Workbook, at: &str, range: Range) -> Range {
    match is_sheet(book, at) {
        true => Range::new(
            Cell::default(),
            Cell::new(ro_calc::MAX_ROWS - 1, ro_calc::MAX_COLUMNS - 1),
        ),
        false => range,
    }
}

/// Назван ли лист целиком, без ячеек.
fn is_sheet(book: &Workbook, at: &str) -> bool {
    let first = book.first_sheet();
    first.is_some_and(|first| book.parse_range(at, first).is_none()) && {
        let name = at.trim_end_matches('!').trim_matches('\'');
        book.book.sheet_by_name(&name.replace("''", "'")).is_some()
    }
}

fn has_condition(edit: &RuleEdit) -> bool {
    edit.value.is_some()
        || edit.value2.is_some()
        || edit.count.is_some()
        || edit.period.is_some()
        || edit.low_color.is_some()
        || edit.middle_color.is_some()
        || edit.high_color.is_some()
        || edit.icons.is_some()
        || edit.reverse.is_some()
        || edit.hide_value.is_some()
}

fn sets_format(edit: &RuleEdit) -> bool {
    let toggles = [edit.bold, edit.italic, edit.underline, edit.strike];
    edit.fill.is_some() || edit.color.is_some() || toggles.iter().any(Option::is_some)
}

fn condition(
    when: When,
    edit: &RuleEdit,
    book: &Workbook,
    language: Language,
) -> Result<Condition, CommandError> {
    let today = book.book.environment.now;
    let missing = || {
        invalid(
            "для этого when не хватает value, value2 или period",
            "this when needs value, value2 or period",
        )
    };
    let read = |text: &str| operand(text, language, today).map_err(|error| message(&error));
    let value = || edit.value.as_deref().ok_or_else(missing);
    let compare = |comparison: Comparison| {
        Ok(Condition::Compare {
            comparison,
            first: read(value()?)?,
            second: match comparison.is_pair() {
                true => Some(read(edit.value2.as_deref().ok_or_else(missing)?)?),
                false => None,
            },
        })
    };
    let text = |kind: TextMatch| {
        let text = value()?.to_owned();
        Ok(Condition::Text { kind, text })
    };
    // Без отказа правило молча взяло бы обычные десять.
    let counted = || match edit.value.is_some() || edit.value2.is_some() {
        true => Err(invalid(
            "для этого when число задаёт count, а не value",
            "this when takes its number from count, not value",
        )),
        false => Ok(()),
    };
    let top = |is_bottom: bool, is_percent: bool| {
        counted()?;
        Ok(Condition::Top {
            count: edit.count.unwrap_or(10),
            is_percent,
            is_bottom,
        })
    };
    let average = |is_below: bool| {
        counted()?;
        Ok(Condition::Average {
            is_below,
            includes_equal: false,
            deviations: edit.count.unwrap_or(0),
        })
    };
    let color = |text: &Option<String>, usual: [u8; 3]| match text {
        Some(text) => parse_color(text),
        None => Ok(usual),
    };
    match when {
        When::Greater => compare(Comparison::Greater),
        When::Less => compare(Comparison::Less),
        When::GreaterOrEqual => compare(Comparison::GreaterOrEqual),
        When::LessOrEqual => compare(Comparison::LessOrEqual),
        When::Equal => compare(Comparison::Equal),
        When::NotEqual => compare(Comparison::NotEqual),
        When::Between => compare(Comparison::Between),
        When::NotBetween => compare(Comparison::NotBetween),
        When::Contains => text(TextMatch::Contains),
        When::NotContains => text(TextMatch::Lacks),
        When::Begins => text(TextMatch::Begins),
        When::Ends => text(TextMatch::Ends),
        When::Blank => Ok(Condition::Blank(true)),
        When::NotBlank => Ok(Condition::Blank(false)),
        When::Error => Ok(Condition::Error(true)),
        When::NotError => Ok(Condition::Error(false)),
        When::Duplicate => Ok(Condition::Repeated { is_unique: false }),
        When::Unique => Ok(Condition::Repeated { is_unique: true }),
        When::Top => top(false, false),
        When::Bottom => top(true, false),
        When::TopPercent => top(false, true),
        When::BottomPercent => top(true, true),
        When::AboveAverage => average(false),
        When::BelowAverage => average(true),
        When::Date => Ok(Condition::Period(period(edit.period.ok_or_else(missing)?))),
        When::Formula => {
            let formula = rule_formula(value()?, language);
            formula
                .map(Condition::Formula)
                .map_err(|error| message(&error))
        }
        When::ColorScale => {
            let stop = |kind: BoundKind, value: &str, color: [u8; 3]| ScaleStop {
                bound: Bound::new(kind, value),
                color,
            };
            let mut stops = vec![
                stop(BoundKind::Least, "", color(&edit.low_color, LOW)?),
                stop(BoundKind::Greatest, "", color(&edit.high_color, HIGH)?),
            ];
            if let Some(middle) = &edit.middle_color {
                let middle = parse_color(middle)?;
                stops.insert(1, stop(BoundKind::Percentile, "50", middle));
            }
            Ok(Condition::Scale(stops))
        }
        When::DataBar => {
            let mut bar = DataBar::new(color(&edit.high_color, BAR)?);
            if let Some(color) = &edit.low_color {
                bar.negative = Some(parse_color(color)?);
            }
            for (text, bound) in [(&edit.value, &mut bar.low), (&edit.value2, &mut bar.high)] {
                if let Some(text) = text {
                    *bound = Bound::new(BoundKind::Number, read(text)?);
                }
            }
            bar.hides_value = edit.hide_value.unwrap_or(false);
            Ok(Condition::Bar(bar))
        }
        When::Icons => {
            let set = match &edit.icons {
                Some(name) => IconSet::parse(name).ok_or_else(|| {
                    invalid(
                        "неизвестный набор значков, например 3Arrows или 5Rating",
                        "unknown icon set, for example 3Arrows or 5Rating",
                    )
                })?,
                None => IconSet::Lights3,
            };
            Ok(Condition::Icons(IconRule {
                is_reversed: edit.reverse.unwrap_or(false),
                hides_value: edit.hide_value.unwrap_or(false),
                ..IconRule::new(set)
            }))
        }
    }
}

fn period(period: DatePeriod) -> Period {
    match period {
        DatePeriod::Yesterday => Period::Yesterday,
        DatePeriod::Today => Period::Today,
        DatePeriod::Tomorrow => Period::Tomorrow,
        DatePeriod::LastSevenDays => Period::LastSevenDays,
        DatePeriod::LastWeek => Period::LastWeek,
        DatePeriod::ThisWeek => Period::ThisWeek,
        DatePeriod::NextWeek => Period::NextWeek,
        DatePeriod::LastMonth => Period::LastMonth,
        DatePeriod::ThisMonth => Period::ThisMonth,
        DatePeriod::NextMonth => Period::NextMonth,
    }
}

fn restyle(format: &mut RuleFormat, edit: &RuleEdit) -> Result<(), CommandError> {
    let color = |text: &str| match text {
        "none" => Ok(None),
        text => parse_color(text).map(Some),
    };
    if let Some(fill) = &edit.fill {
        format.fill = color(fill)?;
    }
    if let Some(text) = &edit.color {
        format.color = color(text)?;
    }
    for (known, wanted) in [
        (&mut format.bold, edit.bold),
        (&mut format.italic, edit.italic),
        (&mut format.underline, edit.underline),
        (&mut format.strike, edit.strike),
    ] {
        *known = wanted.or(*known);
    }
    Ok(())
}

fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02X}{green:02X}{blue:02X}")
}

fn format_details(format: &RuleFormat) -> Map<String, Value> {
    let mut output = Map::new();
    for (name, color) in [("fill", format.fill), ("color", format.color)] {
        if let Some(color) = color {
            output.insert(name.into(), hex(color).into());
        }
    }
    for (name, value) in [
        ("bold", format.bold),
        ("italic", format.italic),
        ("underline", format.underline),
        ("strike", format.strike),
    ] {
        if let Some(value) = value {
            output.insert(name.into(), value.into());
        }
    }
    if let Some(number) = &format.number {
        output.insert("number_format".into(), number.code().into());
    }
    if format.borders.iter().any(Option::is_some) {
        output.insert("borders".into(), true.into());
    }
    output
}

fn summary(rule: &ConditionalRule, language: Language) -> String {
    let format = &rule.format;
    let mut text = format!("{}: {}", rule.area(), rule.describe(language));
    for color in [format.fill, format.color].into_iter().flatten() {
        text.push(' ');
        text.push_str(&hex(color));
    }
    text
}

/// Правила листа для сводки книги.
pub(super) fn details(book: &Workbook, sheet: SheetId, language: Language) -> Option<Value> {
    let rules = book.rules(sheet);
    let list = rules.iter().enumerate().map(|(index, rule)| {
        let mut item = json!({
            "rule": index + 1,
            "at": rule.area(),
            "condition": rule.describe(language),
        });
        let format = format_details(&rule.format);
        if !format.is_empty() {
            item["format"] = format.into();
        }
        if rule.stops {
            item["stop"] = true.into();
        }
        let bounds: Vec<Value> = rule
            .condition
            .bounds()
            .iter()
            .map(|bound| bound_details(bound, language))
            .collect();
        if !bounds.is_empty() {
            item["bounds"] = bounds.into();
        }
        item
    });
    let list: Vec<Value> = list.collect();
    (!list.is_empty()).then(|| list.into())
}

fn bound_details(bound: &Bound, language: Language) -> Value {
    let name = match bound.kind {
        BoundKind::Automatic => "automatic",
        BoundKind::Least => "min",
        BoundKind::Greatest => "max",
        BoundKind::Number => "number",
        BoundKind::Percent => "percent",
        BoundKind::Percentile => "percentile",
        BoundKind::Formula => "formula",
    };
    match bound.has_value() {
        true => json!({name: operand_text(&bound.value, language)}),
        false => name.into(),
    }
}

/// Чем условное форматирование выделило ячейки, в том же порядке.
pub(super) fn highlights(book: &Workbook, keys: &[CellKey]) -> Vec<Option<Value>> {
    let mut output = vec![None; keys.len()];
    let Some(sheet) = keys.first().map(|key| key.sheet) else {
        return output;
    };
    if book.rules(sheet).is_empty() {
        return output;
    }
    let cells: Vec<Cell> = keys.iter().map(|key| key.cell).collect();
    let looks = Highlights::new(book, sheet).looks(book, &cells);
    for (slot, look) in output.iter_mut().zip(looks) {
        *slot = look_details(&look);
    }
    output
}

fn look_details(look: &Look) -> Option<Value> {
    let mut output = format_details(&look.format);
    if let Some(bar) = &look.bar {
        let share = ((bar.to - bar.from) * 100.0).round();
        output.insert("bar_percent".into(), share.into());
    }
    if let Some(icon) = look.icon {
        let number = icon.index + 1;
        let name = format!("{} {number}", icon.set.name());
        output.insert("icon".into(), name.into());
    }
    (!output.is_empty()).then(|| output.into())
}
