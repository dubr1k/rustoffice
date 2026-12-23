//! Проверка данных.

use ro_calc::Cell;
use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_sheets::{Comparison, Criterion, Message, Quantity, Severity, Validation};

use super::Reader;
use super::sheet::Draft;
use super::text::plain;
use crate::condition::{arguments, compared, strings};
use crate::formula;

impl Reader<'_> {
    pub(super) fn checks(&mut self, draft: &mut Draft) {
        for (name, ranges) in std::mem::take(&mut draft.places.validations) {
            let Some(node) = self.validations.get(&name).copied() else {
                continue;
            };
            let home = ranges.iter().map(|range| range.start);
            let home = home.reduce(|a, b| Cell::new(a.row.min(b.row), a.column.min(b.column)));
            let home = home.unwrap_or_default();
            let base = self.part.attribute(node, "table:base-cell-address");
            let base = base.as_deref().and_then(formula::address::cell);
            let base = base.map_or(home, |(_, cell)| cell);
            let source = self.part.attribute(node, "table:condition");
            let criterion = match source.as_deref() {
                None => Some(Criterion::Any),
                Some(source) => criterion(source, base, home),
            };
            let Some(mut criterion) = criterion else {
                self.notice(Phrase::new(
                    "Часть проверок данных не перенесена",
                    "Some data validation rules were not carried over",
                ));
                continue;
            };
            let part = self.part;
            if let Criterion::List { has_arrow, .. } = &mut criterion {
                let list = part.attribute(node, "table:display-list");
                *has_arrow = list.as_deref() != Some("none");
            }
            let mut rule = Validation::new(ranges, criterion);
            let blank = part.attribute(node, "table:allow-empty-cell");
            rule.skips_blank = blank.as_deref() != Some("false");
            let message = |name: &str| -> Option<(Message, bool, NodeId)> {
                let node = part.child(node, name)?;
                let message = Message {
                    title: part.attribute(node, "table:title").unwrap_or_default(),
                    text: plain(part, node),
                };
                Some((message, part.flag(node, "table:display"), node))
            };
            if let Some((prompt, is_shown, _)) = message("table:help-message") {
                (rule.prompt, rule.shows_prompt) = (prompt, is_shown);
            }
            if let Some((alert, is_shown, node)) = message("table:error-message") {
                (rule.alert, rule.shows_alert) = (alert, is_shown);
                let kind = part.attribute(node, "table:message-type");
                rule.severity = match kind.as_deref() {
                    Some("warning") => Severity::Warning,
                    Some("information") => Severity::Information,
                    _ => Severity::Stop,
                };
            }
            draft.sheet.extras.validations.push(rule);
        }
    }
}

fn criterion(source: &str, base: Cell, home: Cell) -> Option<Criterion> {
    let source = source.trim();
    let source = source.strip_prefix("of:").unwrap_or(source);
    let read = |text: &str| formula::condition(text, base, home);
    if let Some(list) = arguments(source, "cell-content-is-in-list") {
        // Значения разделены точкой с запятой, поэтому аргумент один.
        let inner = list.join(",");
        let source = match strings(&inner) {
            // В списке Excel запятая — разделитель, внутри значения её не бывает.
            Some(words) if words.iter().any(|word| word.contains(',')) => return None,
            Some(words) => format!("\"{}\"", words.join(",").replace('"', "\"\"")),
            None => read(&inner)?,
        };
        return Some(Criterion::List {
            source,
            has_arrow: true,
        });
    }
    if let Some(own) = arguments(source, "is-true-formula") {
        return read(&own.join(",")).map(Criterion::Formula);
    }
    let limits = |quantity: Quantity, rest: &str, prefix: &str| {
        let (comparison, first, second) = limits(rest, prefix)?;
        let second = match second {
            Some(second) => Some(read(second)?),
            None => None,
        };
        Some(Criterion::Limits {
            quantity,
            comparison,
            first: read(first)?,
            second,
        })
    };
    if source.starts_with("cell-content-text-length") {
        return limits(Quantity::Length, source, "cell-content-text-length");
    }
    const KINDS: [(&str, Quantity); 4] = [
        ("cell-content-is-whole-number()", Quantity::Whole),
        ("cell-content-is-decimal-number()", Quantity::Decimal),
        ("cell-content-is-date()", Quantity::Date),
        ("cell-content-is-time()", Quantity::Time),
    ];
    let mut kinds = KINDS.iter();
    let (quantity, rest) =
        kinds.find_map(|(name, kind)| Some((*kind, source.strip_prefix(name)?)))?;
    let rest = rest.trim().strip_prefix("and")?;
    limits(quantity, rest.trim(), "cell-content")
}

/// Сравнение после имени: `cell-content()>5` или `cell-content-is-between(1,5)`.
pub(super) fn limits<'a>(
    text: &'a str,
    name: &str,
) -> Option<(Comparison, &'a str, Option<&'a str>)> {
    let rest = text.trim().strip_prefix(name)?;
    let pairs = [
        ("-is-between", Comparison::Between),
        ("-is-not-between", Comparison::NotBetween),
    ];
    for (tail, comparison) in pairs {
        if let Some(own) = arguments(rest, tail) {
            let [first, second] = own[..] else {
                return None;
            };
            return Some((comparison, first, Some(second)));
        }
    }
    let (comparison, first) = compared(rest.trim_start().strip_prefix("()")?)?;
    Some((comparison, first, None))
}
