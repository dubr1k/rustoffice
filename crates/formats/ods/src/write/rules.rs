//! Условное форматирование в записи LibreOffice.

use ro_calc::Cell;
use ro_i18n::Phrase;
use ro_ledger::{Edge, Sheet};
use ro_odf::attribute;
use ro_odf::units::hex;
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, IconRule, RuleFormat, TextMatch,
};

use super::Writer;
use super::look::edge;
use super::validation::base;
use crate::condition::{quoted, sign};
use crate::formula::address::range_text;
use crate::formula::write_condition;
use crate::{PERIODS, number};

impl Writer<'_> {
    pub(super) fn rules(&mut self, sheet: &Sheet) -> String {
        let mut output = String::new();
        for rule in &sheet.extras.rules {
            let Some(inner) = self.rule(sheet, rule) else {
                self.notice(Phrase::new(
                    "Часть условных форматов не перенесена",
                    "Some conditional formats were not carried over",
                ));
                continue;
            };
            let ranges = rule
                .ranges
                .iter()
                .map(|range| range_text(&sheet.name, *range));
            let ranges: Vec<String> = ranges.collect();
            output += &format!(
                "<calcext:conditional-format{}>{inner}</calcext:conditional-format>",
                attribute("calcext:target-range-address", &ranges.join(" "))
            );
        }
        match output.is_empty() {
            true => output,
            false => {
                format!("<calcext:conditional-formats>{output}</calcext:conditional-formats>")
            }
        }
    }

    fn rule(&mut self, sheet: &Sheet, rule: &ConditionalRule) -> Option<String> {
        let home = rule.corner();
        match &rule.condition {
            Condition::Scale(stops) => {
                let stops = stops.iter().map(|stop| {
                    let color = attribute("calcext:color", &hex(stop.color));
                    let bound = bound(&stop.bound, true)?;
                    Some(format!("<calcext:color-scale-entry{bound}{color}/>"))
                });
                let stops = stops.collect::<Option<String>>()?;
                Some(format!(
                    "<calcext:color-scale>{stops}</calcext:color-scale>"
                ))
            }
            Condition::Bar(bar) => {
                let mut look = attribute("calcext:positive-color", &hex(bar.color));
                look += &attribute(
                    "calcext:negative-color",
                    &hex(bar.negative.unwrap_or(bar.color)),
                );
                if bar.is_solid {
                    look += " calcext:gradient=\"false\"";
                }
                if bar.hides_value {
                    look += " calcext:show-value=\"false\"";
                }
                look += &format!(
                    " calcext:min-length=\"{}\" calcext:max-length=\"{}\" calcext:axis-color=\"#000000\"",
                    bar.lengths.0, bar.lengths.1
                );
                Some(format!(
                    "<calcext:data-bar{look}><calcext:formatting-entry{}/><calcext:formatting-entry{}/></calcext:data-bar>",
                    bound(&bar.low, true)?,
                    bound(&bar.high, false)?
                ))
            }
            Condition::Icons(icons) => icon_set(icons),
            Condition::Period(period) => {
                let (name, _) = PERIODS.iter().find(|(_, own)| own == period)?;
                let style = self.rule_style(&rule.format);
                Some(format!(
                    "<calcext:date-is calcext:style=\"{style}\" calcext:date=\"{name}\"/>"
                ))
            }
            other => {
                let value = condition(other, home)?;
                let style = self.rule_style(&rule.format);
                Some(format!(
                    "<calcext:condition calcext:apply-style-name=\"{style}\"{}{}/>",
                    attribute("calcext:value", &value),
                    attribute("calcext:base-cell-address", &base(&sheet.name, home))
                ))
            }
        }
    }

    /// Общий стиль с одними заданными свойствами.
    fn rule_style(&mut self, format: &RuleFormat) -> String {
        let mut cell = String::new();
        if let Some(color) = format.fill {
            cell += &attribute("fo:background-color", &hex(color));
        }
        for (name, side) in ["left", "right", "top", "bottom"]
            .iter()
            .zip(&format.borders)
        {
            if let Some(side) = side {
                let line = edge(&Edge {
                    line: side.line,
                    color: side.color,
                });
                cell += &format!(" fo:border-{name}=\"{line}\"");
            }
        }
        let mut text = String::new();
        let mut flag = |own: Option<bool>, name: &str, on: &str, off: &str| {
            if let Some(own) = own {
                text += &format!(" {name}=\"{}\"", if own { on } else { off });
            }
        };
        flag(format.bold, "fo:font-weight", "bold", "normal");
        flag(format.italic, "fo:font-style", "italic", "normal");
        flag(
            format.underline,
            "style:text-underline-style",
            "solid",
            "none",
        );
        flag(
            format.strike,
            "style:text-line-through-style",
            "solid",
            "none",
        );
        if let Some(color) = format.color {
            text += &attribute("fo:color", &hex(color));
        }
        let code = format.number.as_ref().map(|own| own.code());
        let key = format!("rule{code:?}{cell}{text}");
        if let Some(name) = self.known.get(&key) {
            return name.clone();
        }
        let number = self.known.len() + 1;
        let name = format!("Rule{number}");
        let mut data = String::new();
        let format = format!("NR{number}");
        if let Some(styles) = code.and_then(|code| number::styles(&format, code)) {
            self.common += &styles;
            data = format!(" style:data-style-name=\"{format}\"");
        }
        self.common += &format!(
            "<style:style style:name=\"{name}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"{data}>\
             <style:table-cell-properties{cell}/><style:text-properties{text}/></style:style>"
        );
        self.known.insert(key, name.clone());
        name
    }
}

/// Значки. Обратный порядок и «больше» вместо «не меньше» задаются отдельно.
fn icon_set(icons: &IconRule) -> Option<String> {
    // Обратного порядка в записи LibreOffice нет.
    if icons.is_reversed {
        return None;
    }
    let entries = icons.bounds.iter().map(|(own, is_equal)| {
        let more = match is_equal {
            true => "",
            false => " calcext:greater-equal=\"false\"",
        };
        Some(format!(
            "<calcext:formatting-entry{}{more}/>",
            bound(own, true)?
        ))
    });
    let entries = entries.collect::<Option<String>>()?;
    let shown = match icons.hides_value {
        true => " calcext:show-value=\"false\"",
        false => "",
    };
    Some(format!(
        "<calcext:icon-set calcext:icon-set-type=\"{}\"{shown}>{entries}</calcext:icon-set>",
        icons.set.name()
    ))
}

fn bound(bound: &Bound, is_low: bool) -> Option<String> {
    let kind = match bound.kind {
        BoundKind::Automatic if is_low => "auto-minimum",
        BoundKind::Automatic => "auto-maximum",
        BoundKind::Least => "minimum",
        BoundKind::Greatest => "maximum",
        BoundKind::Number => "number",
        BoundKind::Percent => "percent",
        BoundKind::Percentile => "percentile",
        BoundKind::Formula => "formula",
    };
    let value = match bound.kind {
        BoundKind::Formula => write_condition(&bound.value)?,
        _ if bound.has_value() => bound.value.clone(),
        _ => "0".to_owned(),
    };
    Some(attribute("calcext:value", &value) + &format!(" calcext:type=\"{kind}\""))
}

fn condition(condition: &Condition, home: Cell) -> Option<String> {
    Some(match condition {
        Condition::Compare {
            comparison,
            first,
            second,
        } => {
            let first = write_condition(first)?;
            match (comparison, second) {
                (Comparison::Between, Some(second)) => {
                    format!("between({first},{})", write_condition(second)?)
                }
                (Comparison::NotBetween, Some(second)) => {
                    format!("not-between({first},{})", write_condition(second)?)
                }
                (comparison, _) => format!("{}{first}", sign(*comparison)?),
            }
        }
        Condition::Formula(own) => format!("formula-is({})", write_condition(own)?),
        Condition::Text { kind, text } => {
            let name = match kind {
                TextMatch::Contains => "contains-text",
                TextMatch::Lacks => "not-contains-text",
                TextMatch::Begins => "begins-with",
                TextMatch::Ends => "ends-with",
            };
            format!("{name}({})", quoted(text))
        }
        Condition::Blank(is_blank) => {
            let sign = if *is_blank { "=" } else { ">" };
            format!("formula-is(LEN(TRIM([.{home}])){sign}0)")
        }
        Condition::Error(true) => "is-error".to_owned(),
        Condition::Error(false) => "is-no-error".to_owned(),
        Condition::Repeated { is_unique: true } => "unique".to_owned(),
        Condition::Repeated { is_unique: false } => "duplicate".to_owned(),
        Condition::Top {
            count,
            is_percent,
            is_bottom,
        } => {
            let side = if *is_bottom { "bottom" } else { "top" };
            let kind = if *is_percent { "percent" } else { "elements" };
            format!("{side}-{kind}({count})")
        }
        Condition::Average {
            is_below,
            includes_equal,
            deviations: 0,
        } => {
            let side = if *is_below { "below" } else { "above" };
            let equal = if *includes_equal { "-equal" } else { "" };
            format!("{side}{equal}-average")
        }
        _ => return None,
    })
}
