//! Отбор групп сводной по условию: элементы `filters`.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_sheets::{PeriodUnit, PivotPeriod, PivotRule, PivotTable, PivotTest, PivotTop};

use crate::read::number;

/// Конец имени условия в файле. У дат сравнения названы по-своему.
const TESTS: [(PivotTest, &str, &str); 14] = [
    (PivotTest::Equal, "Equal", "Equal"),
    (PivotTest::NotEqual, "NotEqual", "NotEqual"),
    (PivotTest::Greater, "GreaterThan", "NewerThan"),
    (
        PivotTest::GreaterEqual,
        "GreaterThanOrEqual",
        "NewerThanOrEqual",
    ),
    (PivotTest::Less, "LessThan", "OlderThan"),
    (PivotTest::LessEqual, "LessThanOrEqual", "OlderThanOrEqual"),
    (PivotTest::Between, "Between", "Between"),
    (PivotTest::NotBetween, "NotBetween", "NotBetween"),
    (PivotTest::Begins, "BeginsWith", ""),
    (PivotTest::NotBegins, "NotBeginsWith", ""),
    (PivotTest::Ends, "EndsWith", ""),
    (PivotTest::NotEnds, "NotEndsWith", ""),
    (PivotTest::Contains, "Contains", ""),
    (PivotTest::NotContains, "NotContains", ""),
];

/// Имя отрезка времени в файле: `thisMonth`, `yearToDate`, `Q1`, `M12`.
fn period_name(period: PivotPeriod) -> String {
    match period {
        PivotPeriod::Near { unit, shift } => {
            let unit = match unit {
                PeriodUnit::Day => {
                    let days = ["yesterday", "today", "tomorrow"];
                    return days[(shift.signum() + 1) as usize].to_owned();
                }
                PeriodUnit::Week => "Week",
                PeriodUnit::Month => "Month",
                PeriodUnit::Quarter => "Quarter",
                PeriodUnit::Year => "Year",
            };
            let side = ["last", "this", "next"][(shift.signum() + 1) as usize];
            format!("{side}{unit}")
        }
        PivotPeriod::YearToDate => "yearToDate".to_owned(),
        PivotPeriod::Quarter(quarter) => format!("Q{quarter}"),
        PivotPeriod::Month(month) => format!("M{month}"),
    }
}

fn test(name: &str, is_date: bool) -> Option<PivotTest> {
    let mut all = TESTS.into_iter();
    let found = all.find(|(_, plain, date)| name == if is_date { *date } else { *plain });
    found.map(|(test, ..)| test)
}

/// Ставит условия полям. `false` — среди них есть незнакомое.
pub(crate) fn read(tree: &XmlTree, output: &mut PivotTable) -> bool {
    let Some(list) = tree.child(tree.root(), ns::SHEET, "filters") else {
        return true;
    };
    let mut is_known = true;
    for node in tree.children_named(list, ns::SHEET, "filter") {
        let field = number::<usize>(tree, node, "fld");
        let values = output.values.len();
        let field = field.and_then(|at| output.fields.get_mut(at));
        let rule = rule(tree, node).filter(|own| own.value().is_none_or(|at| at < values));
        match (field, rule) {
            (Some(field), Some(rule)) if field.rule.is_none() => field.rule = Some(rule),
            _ => is_known = false,
        }
    }
    is_known
}

/// Условия сводной по кубу: поле и условие. `is_live` отбирает поля, условия
/// которых действуют, `measure` находит значение сводной по номеру иерархии
/// меры. `None` — среди условий есть незнакомое.
pub(crate) fn of_cube(
    tree: &XmlTree,
    is_live: impl Fn(usize) -> bool,
    measure: impl Fn(usize) -> Option<usize>,
) -> Option<Vec<(usize, PivotRule)>> {
    let Some(list) = tree.child(tree.root(), ns::SHEET, "filters") else {
        return Some(Vec::new());
    };
    let mut output = Vec::new();
    for node in tree.children_named(list, ns::SHEET, "filter") {
        let field = number::<usize>(tree, node, "fld")?;
        if !is_live(field) {
            continue;
        }
        let mut own = rule(tree, node)?;
        if let PivotRule::Value { value, .. } | PivotRule::Top { value, .. } = &mut own {
            *value = measure(number::<usize>(tree, node, "iMeasureHier")?)?;
        }
        output.push((field, own));
    }
    Some(output)
}

fn rule(tree: &XmlTree, node: NodeId) -> Option<PivotRule> {
    let kind = tree.attribute(node, "type")?;
    if let Some(period) = PivotPeriod::all().find(|own| period_name(*own) == *kind) {
        return Some(PivotRule::Period(period));
    }
    let column = tree.path(node, ns::SHEET, &["autoFilter", "filterColumn"])?;
    let value = number::<usize>(tree, node, "iMeasureFld").unwrap_or(0);
    let unit = match &*kind {
        "count" => Some(PivotTop::Items),
        "percent" => Some(PivotTop::Percent),
        "sum" => Some(PivotTop::Sum),
        _ => None,
    };
    if let Some(unit) = unit {
        let top = tree.child(column, ns::SHEET, "top10")?;
        return Some(PivotRule::Top {
            value,
            count: number(tree, top, "val")?,
            unit,
            is_bottom: crate::read::flag(tree, top, "top") == Some(false),
        });
    }
    let bounds: Vec<String> = tree
        .child(column, ns::SHEET, "customFilters")
        .into_iter()
        .flat_map(|list| tree.elements(list))
        .filter_map(|own| tree.attribute(own, "val").map(|own| own.into_owned()))
        .collect();
    if let Some(name) = kind.strip_prefix("caption") {
        let test = test(name, false)?;
        let text = |name: &str, at: usize| {
            let own = tree.attribute(node, name);
            let own = own.map(|own| crate::text::decode(&own).into_owned());
            own.or_else(|| Some(bounds.get(at)?.trim_matches('*').to_owned()))
        };
        return Some(PivotRule::Label {
            test,
            first: text("stringValue1", 0)?,
            second: match test.has_second() {
                true => text("stringValue2", 1)?,
                false => String::new(),
            },
        });
    }
    let bound = |at: usize| bounds.get(at)?.trim().parse::<f64>().ok();
    let pair = |test: PivotTest| {
        let second = if test.has_second() { bound(1)? } else { 0.0 };
        Some((bound(0)?, second))
    };
    if let Some(name) = kind.strip_prefix("value") {
        let test = test(name, false).filter(|own| !own.is_textual())?;
        let (first, second) = pair(test)?;
        return Some(PivotRule::Value {
            value,
            test,
            first,
            second,
        });
    }
    let test = test(kind.strip_prefix("date")?, true)?;
    let (first, second) = pair(test)?;
    Some(PivotRule::Date {
        test,
        first,
        second,
    })
}

/// Условия всех полей. Без них строка пустая.
pub(crate) fn write(own: &PivotTable, p: &str) -> String {
    let rules = own.fields.iter().enumerate();
    let rules = rules.filter_map(|(at, field)| Some((at, field.rule.as_ref()?)));
    let rules: Vec<String> = (1..)
        .zip(rules)
        .map(|(id, (field, rule))| filter(p, id, field, rule))
        .collect();
    match rules.len() {
        0 => String::new(),
        count => format!(
            "<{p}filters count=\"{count}\">{}</{p}filters>",
            rules.concat()
        ),
    }
}

fn filter(p: &str, id: usize, field: usize, rule: &PivotRule) -> String {
    let find = |wanted: PivotTest| {
        let mut all = TESTS.iter();
        let found = all.find(|(own, ..)| *own == wanted);
        found.map_or(("", ""), |(_, plain, date)| (*plain, *date))
    };
    let mut attributes = String::new();
    let (kind, inner) = match rule {
        PivotRule::Label {
            test,
            first,
            second,
        } => {
            let texts = [Some(first), test.has_second().then_some(second)];
            for (at, text) in (1..).zip(texts.into_iter().flatten()) {
                let text = escape_attribute(&crate::text::escape_marks(text));
                attributes.push_str(&format!(" stringValue{at}=\"{text}\""));
            }
            let bound = |text: &String| match test {
                PivotTest::Begins | PivotTest::NotBegins => format!("{text}*"),
                PivotTest::Ends | PivotTest::NotEnds => format!("*{text}"),
                PivotTest::Contains | PivotTest::NotContains => format!("*{text}*"),
                _ => text.clone(),
            };
            let name = format!("caption{}", find(*test).0);
            (name, compared(p, *test, &bound(first), &bound(second)))
        }
        PivotRule::Date {
            test,
            first,
            second,
        } => {
            let name = format!("date{}", find(*test).1);
            let bounds = (first.to_string(), second.to_string());
            (name, compared(p, *test, &bounds.0, &bounds.1))
        }
        PivotRule::Period(period) => {
            let name = period_name(*period);
            let inner = format!("<{p}dynamicFilter type=\"{name}\"/>");
            (name, inner)
        }
        PivotRule::Value {
            value,
            test,
            first,
            second,
        } => {
            attributes = format!(" iMeasureFld=\"{value}\"");
            let name = format!("value{}", find(*test).0);
            let bounds = (first.to_string(), second.to_string());
            (name, compared(p, *test, &bounds.0, &bounds.1))
        }
        PivotRule::Top {
            value,
            count,
            unit,
            is_bottom,
        } => {
            attributes = format!(" iMeasureFld=\"{value}\"");
            let (name, percent) = match unit {
                PivotTop::Items => ("count", ""),
                PivotTop::Percent => ("percent", " percent=\"1\""),
                PivotTop::Sum => ("sum", ""),
            };
            let top = if *is_bottom { " top=\"0\"" } else { "" };
            (
                name.to_owned(),
                format!("<{p}top10{top}{percent} val=\"{count}\"/>"),
            )
        }
    };
    format!(
        "<{p}filter fld=\"{field}\" type=\"{kind}\" evalOrder=\"-1\" id=\"{id}\"{attributes}><{p}autoFilter ref=\"A1\"><{p}filterColumn colId=\"0\">{inner}</{p}filterColumn></{p}autoFilter></{p}filter>"
    )
}

/// Сравнения в записи обычного фильтра листа.
fn compared(p: &str, test: PivotTest, first: &str, second: &str) -> String {
    let one = |operator: &str, value: &str| {
        let operator = match operator {
            "" => String::new(),
            own => format!(" operator=\"{own}\""),
        };
        let value = escape_attribute(value);
        format!("<{p}customFilter{operator} val=\"{value}\"/>")
    };
    let (link, inner) = match test {
        PivotTest::Equal | PivotTest::Begins | PivotTest::Ends | PivotTest::Contains => {
            ("", one("", first))
        }
        PivotTest::NotEqual
        | PivotTest::NotBegins
        | PivotTest::NotEnds
        | PivotTest::NotContains => ("", one("notEqual", first)),
        PivotTest::Greater => ("", one("greaterThan", first)),
        PivotTest::GreaterEqual => ("", one("greaterThanOrEqual", first)),
        PivotTest::Less => ("", one("lessThan", first)),
        PivotTest::LessEqual => ("", one("lessThanOrEqual", first)),
        PivotTest::Between => (
            " and=\"1\"",
            one("greaterThanOrEqual", first) + &one("lessThanOrEqual", second),
        ),
        PivotTest::NotBetween => ("", one("lessThan", first) + &one("greaterThan", second)),
    };
    format!("<{p}customFilters{link}>{inner}</{p}customFilters>")
}
