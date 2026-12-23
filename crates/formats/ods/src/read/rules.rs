//! Условное форматирование: запись LibreOffice и старая, внутри стилей ячеек.

use std::collections::BTreeSet;

use ro_calc::{Cell, Range};
use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_odf::units::color;
use ro_odf::{Props, Scope};
use ro_sheets::{
    Bound, BoundKind, CellBorder, Comparison, Condition, ConditionalRule, DataBar, IconRule,
    IconSet, NumberFormat, RuleFormat, ScaleStop, TextMatch,
};

use super::sheet::Draft;
use super::validation::limits;
use super::{Reader, look};
use crate::condition::{arguments, compared, strings};
use crate::{PERIODS, formula, number};

const RULES: Phrase = Phrase::new(
    "Часть условных форматов не перенесена",
    "Some conditional formats were not carried over",
);

fn corner(ranges: &[Range]) -> Cell {
    let starts = ranges.iter().map(|range| range.start);
    let corner = starts.reduce(|a, b| Cell::new(a.row.min(b.row), a.column.min(b.column)));
    corner.unwrap_or_default()
}

impl Reader<'_> {
    pub(super) fn rules(&mut self, table: NodeId, draft: &mut Draft) {
        let part = self.part;
        let Some(list) = part.child(table, "calcext:conditional-formats") else {
            return self.old_rules(draft);
        };
        for format in part.children(list, "calcext:conditional-format") {
            let ranges = part.attribute(format, "calcext:target-range-address");
            let ranges = formula::address::ranges(ranges.as_deref().unwrap_or_default());
            let ranges: Vec<Range> = ranges.into_iter().map(|(_, range)| range).collect();
            if ranges.is_empty() {
                continue;
            }
            for node in part.elements(format) {
                match self.rule(node, &ranges) {
                    Some(rule) => draft.sheet.extras.rules.push(rule),
                    None => self.notice(RULES),
                }
            }
        }
    }

    fn rule(&self, node: NodeId, ranges: &[Range]) -> Option<ConditionalRule> {
        let part = self.part;
        let get = |name: &str| part.attribute(node, name);
        let home = corner(ranges);
        let mut rule = ConditionalRule::new(ranges.to_vec(), Condition::Blank(true));
        rule.condition = match part.name(node).1 {
            "condition" => {
                let base = get("calcext:base-cell-address");
                let base = base.as_deref().and_then(formula::address::cell);
                let base = base.map_or(home, |(_, cell)| cell);
                rule.format = self.rule_format(&get("calcext:apply-style-name")?);
                // Применяется первое подошедшее условие формата.
                rule.stops = true;
                condition(&get("calcext:value")?, base, home)?
            }
            "date-is" => {
                rule.format = self.rule_format(&get("calcext:style")?);
                rule.stops = true;
                let name = get("calcext:date")?;
                let period = PERIODS.iter().find(|(known, _)| *known == name)?;
                Condition::Period(period.1)
            }
            "color-scale" => {
                let stops = part
                    .children(node, "calcext:color-scale-entry")
                    .map(|node| {
                        Some(ScaleStop {
                            bound: self.bound(node, home)?,
                            color: color(&part.attribute(node, "calcext:color")?)?,
                        })
                    });
                let stops = stops.collect::<Option<Vec<_>>>()?;
                (2..=3).contains(&stops.len()).then_some(())?;
                Condition::Scale(stops)
            }
            "data-bar" => Condition::Bar(self.bar(node, home)?),
            "icon-set" => {
                let set = IconSet::parse(&get("calcext:icon-set-type")?)?;
                let bounds = part.children(node, "calcext:formatting-entry").map(|node| {
                    let is_equal = part.attribute(node, "calcext:greater-equal");
                    Some((
                        self.bound(node, home)?,
                        is_equal.as_deref() != Some("false"),
                    ))
                });
                let bounds = bounds.collect::<Option<Vec<_>>>()?;
                (bounds.len() == set.count()).then_some(())?;
                Condition::Icons(IconRule {
                    set,
                    bounds,
                    is_reversed: false,
                    hides_value: get("calcext:show-value").as_deref() == Some("false"),
                })
            }
            _ => return None,
        };
        Some(rule)
    }

    fn bar(&self, node: NodeId, home: Cell) -> Option<DataBar> {
        let part = self.part;
        let get = |name: &str| part.attribute(node, name);
        let shade = |name: &str| get(name).as_deref().and_then(color);
        let bounds = part.children(node, "calcext:formatting-entry");
        let bounds = bounds.map(|node| self.bound(node, home));
        let mut bounds = bounds.collect::<Option<Vec<_>>>()?.into_iter();
        let mut bar = DataBar::new(shade("calcext:positive-color")?);
        bar.low = bounds.next()?;
        bar.high = bounds.next()?;
        bar.negative = shade("calcext:negative-color");
        bar.is_solid = get("calcext:gradient").as_deref() == Some("false");
        bar.hides_value = get("calcext:show-value").as_deref() == Some("false");
        let share = |name: &str, usual: u32| {
            let own = part
                .number(node, name)
                .and_then(|own| u32::try_from(own).ok());
            own.unwrap_or(usual).min(100)
        };
        bar.lengths = (
            share("calcext:min-length", 0),
            share("calcext:max-length", 100),
        );
        Some(bar)
    }

    fn bound(&self, node: NodeId, home: Cell) -> Option<Bound> {
        let value = self
            .part
            .attribute(node, "calcext:value")
            .unwrap_or_default();
        let kind = match self.part.attribute(node, "calcext:type")?.as_str() {
            "minimum" => BoundKind::Least,
            "maximum" => BoundKind::Greatest,
            "auto-minimum" | "auto-maximum" => BoundKind::Automatic,
            "percent" => BoundKind::Percent,
            "percentile" => BoundKind::Percentile,
            "number" => BoundKind::Number,
            "formula" => {
                let text = formula::condition(&value, home, home)?;
                return Some(Bound::new(BoundKind::Formula, text));
            }
            _ => return None,
        };
        let bound = Bound::of(kind);
        Some(match bound.has_value() {
            true => Bound::new(kind, value.trim()),
            false => bound,
        })
    }

    /// Свойства, которые стиль задаёт сам. Общий предок всех ячеек не в счёт.
    fn rule_format(&self, name: &str) -> RuleFormat {
        let styles = &self.file.styles;
        let scope = Scope::Content;
        let mut format = RuleFormat::default();
        let mut lineage: Vec<_> = styles
            .lineage(scope, "table-cell", name)
            .take_while(|style| style.name != "Default")
            .collect();
        lineage.reverse();
        for style in lineage {
            let empty = Props::new();
            let group = |name: &str| style.groups.get(name).unwrap_or(&empty);
            let (text, cell) = (group("text"), group("table-cell"));
            let mut font = ro_ledger::Font::default();
            look::font(styles, text, &mut font);
            let has = |name: &str| text.contains_key(name);
            if has("fo:font-weight") {
                format.bold = Some(font.bold);
            }
            if has("fo:font-style") {
                format.italic = Some(font.italic);
            }
            if has("style:text-underline-style") {
                format.underline = Some(font.underline != ro_ledger::Underline::None);
            }
            if has("style:text-line-through-style") {
                format.strike = Some(font.strike);
            }
            if let Some(own) = text.get("fo:color").and_then(|own| color(own)) {
                format.color = Some(own);
            }
            if let Some(own) = cell.get("fo:background-color").and_then(|own| color(own)) {
                format.fill = Some(own);
            }
            let sides = look::sides(|name| cell.get(name).cloned());
            for (known, own) in format.borders.iter_mut().zip(sides) {
                *known = own
                    .map(|own| CellBorder {
                        line: own.line,
                        color: own.color,
                    })
                    .or(*known);
            }
            let code = style.own("style:data-style-name");
            if let Some(code) = code.and_then(|name| number::code(styles, scope, name)) {
                format.number = Some(NumberFormat::new(&code));
            }
        }
        format
    }

    /// Условия, записанные в самих стилях ячеек, как их понимает Excel.
    fn old_rules(&mut self, draft: &mut Draft) {
        let styles = &self.file.styles;
        let mut is_whole = true;
        for (name, ranges) in draft.places.styles.take().unwrap_or_default() {
            let mut lineage = styles.lineage(Scope::Content, "table-cell", &name);
            let maps = lineage.find_map(|style| {
                let part = styles.part(style.scope);
                let maps: Vec<NodeId> = part.children(style.node, "style:map").collect();
                (!maps.is_empty()).then_some((part, maps))
            });
            let Some((part, maps)) = maps else {
                continue;
            };
            let ranges = joined(ranges);
            let home = corner(&ranges);
            for node in maps {
                let get = |name: &str| part.attribute(node, name);
                let base = get("style:base-cell-address");
                let base = base.as_deref().and_then(formula::address::cell);
                let base = base.map_or(home, |(_, cell)| cell);
                let found = get("style:condition")
                    .and_then(|source| old_condition(&source, base, home))
                    .zip(get("style:apply-style-name"));
                match found {
                    Some((condition, style)) => {
                        let mut rule = ConditionalRule::new(ranges.clone(), condition);
                        rule.format = self.rule_format(&style);
                        rule.stops = true;
                        draft.sheet.extras.rules.push(rule);
                    }
                    None => is_whole = false,
                }
            }
        }
        if !is_whole {
            self.notice(RULES);
        }
    }
}

/// Склеивает соседние куски одного стиля: строки читаются по одной.
fn joined(ranges: Vec<Range>) -> Vec<Range> {
    let known: BTreeSet<(u32, u32, u32, u32)> = ranges
        .into_iter()
        .map(|own| (own.start.column, own.end.column, own.start.row, own.end.row))
        .collect();
    let mut output: Vec<Range> = Vec::new();
    for (left, right, top, bottom) in known {
        if let Some(last) = output.last_mut()
            && (last.start.column, last.end.column) == (left, right)
            && last.end.row + 1 == top
        {
            last.end.row = bottom;
            continue;
        }
        output.push(Range::new(Cell::new(top, left), Cell::new(bottom, right)));
    }
    output
}

fn old_condition(source: &str, base: Cell, home: Cell) -> Option<Condition> {
    let source = source.trim();
    let source = source.strip_prefix("of:").unwrap_or(source);
    if let Some(own) = arguments(source, "is-true-formula") {
        return formula::condition(&own.join(","), base, home).map(Condition::Formula);
    }
    let (comparison, first, second) = limits(source, "cell-content")?;
    compare(comparison, first, second, base, home)
}

fn compare(
    comparison: Comparison,
    first: &str,
    second: Option<&str>,
    base: Cell,
    home: Cell,
) -> Option<Condition> {
    let second = match second {
        Some(second) => Some(formula::condition(second, base, home)?),
        None => None,
    };
    Some(Condition::Compare {
        comparison,
        first: formula::condition(first, base, home)?,
        second,
    })
}

fn condition(source: &str, base: Cell, home: Cell) -> Option<Condition> {
    let source = source.trim();
    let average = |is_below: bool, includes_equal: bool| Condition::Average {
        is_below,
        includes_equal,
        deviations: 0,
    };
    match source {
        "duplicate" => return Some(Condition::Repeated { is_unique: false }),
        "unique" => return Some(Condition::Repeated { is_unique: true }),
        "above-average" => return Some(average(false, false)),
        "below-average" => return Some(average(true, false)),
        "above-equal-average" => return Some(average(false, true)),
        "below-equal-average" => return Some(average(true, true)),
        "is-error" => return Some(Condition::Error(true)),
        "is-no-error" => return Some(Condition::Error(false)),
        _ => {}
    }
    let pairs = [
        ("between", Comparison::Between),
        ("not-between", Comparison::NotBetween),
    ];
    for (name, comparison) in pairs {
        if let Some(own) = arguments(source, name) {
            let [first, second] = own[..] else {
                return None;
            };
            return compare(comparison, first, Some(second), base, home);
        }
    }
    if let Some(own) = arguments(source, "formula-is") {
        return formula::condition(&own.join(","), base, home).map(Condition::Formula);
    }
    let tops = [
        ("top-elements", false, false),
        ("bottom-elements", false, true),
        ("top-percent", true, false),
        ("bottom-percent", true, true),
    ];
    for (name, is_percent, is_bottom) in tops {
        if let Some(own) = arguments(source, name) {
            return Some(Condition::Top {
                count: own.first()?.parse::<f64>().ok()?.clamp(1.0, 1000.0) as u32,
                is_percent,
                is_bottom,
            });
        }
    }
    let texts = [
        ("begins-with", TextMatch::Begins),
        ("ends-with", TextMatch::Ends),
        ("contains-text", TextMatch::Contains),
        ("not-contains-text", TextMatch::Lacks),
    ];
    for (name, kind) in texts {
        if let Some(own) = arguments(source, name) {
            let [text] = &strings(&own.join(","))?[..] else {
                return None;
            };
            return Some(Condition::Text {
                kind,
                text: text.clone(),
            });
        }
    }
    let (comparison, first) = compared(source)?;
    compare(comparison, first, None, base, home)
}
