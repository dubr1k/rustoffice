//! Условное форматирование: `conditionalFormatting` и расширение гистограмм.

use ro_calc::Range;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Theme;
use ro_i18n::Phrase;
use ro_opc::ns;
use ro_sheets::{
    Bound, BoundKind, Comparison, Condition, ConditionalRule, DataBar, IconRule, IconSet, Period,
    RuleFormat, ScaleStop, TextMatch,
};

use super::{flag, number};

/// Расширения Excel 2010.
pub(crate) const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

pub(crate) const COMPARISONS: [(&str, Comparison); 8] = [
    ("greaterThan", Comparison::Greater),
    ("lessThan", Comparison::Less),
    ("greaterThanOrEqual", Comparison::GreaterOrEqual),
    ("lessThanOrEqual", Comparison::LessOrEqual),
    ("equal", Comparison::Equal),
    ("notEqual", Comparison::NotEqual),
    ("between", Comparison::Between),
    ("notBetween", Comparison::NotBetween),
];

/// Вид правила и его оператор.
pub(crate) const TEXTS: [(&str, &str, TextMatch); 4] = [
    ("containsText", "containsText", TextMatch::Contains),
    ("notContainsText", "notContains", TextMatch::Lacks),
    ("beginsWith", "beginsWith", TextMatch::Begins),
    ("endsWith", "endsWith", TextMatch::Ends),
];

pub(crate) const PERIODS: [(&str, Period); 10] = [
    ("yesterday", Period::Yesterday),
    ("today", Period::Today),
    ("tomorrow", Period::Tomorrow),
    ("last7Days", Period::LastSevenDays),
    ("lastWeek", Period::LastWeek),
    ("thisWeek", Period::ThisWeek),
    ("nextWeek", Period::NextWeek),
    ("lastMonth", Period::LastMonth),
    ("thisMonth", Period::ThisMonth),
    ("nextMonth", Period::NextMonth),
];

pub(crate) const BOUNDS: [(&str, BoundKind); 6] = [
    ("min", BoundKind::Least),
    ("max", BoundKind::Greatest),
    ("num", BoundKind::Number),
    ("percent", BoundKind::Percent),
    ("percentile", BoundKind::Percentile),
    ("formula", BoundKind::Formula),
];

/// Правило и его запись в файле.
pub(crate) struct Known {
    pub node: NodeId,
    pub rule: ConditionalRule,
    /// Номер продолжения в `extLst` листа.
    pub extension: Option<String>,
}

/// Правила листа по старшинству.
pub(crate) fn read(tree: &XmlTree, theme: &Theme, formats: &[RuleFormat]) -> Vec<Known> {
    let mut output = Vec::new();
    for group in tree.children_named(tree.root(), ns::SHEET, "conditionalFormatting") {
        let area = tree.attribute(group, "sqref").unwrap_or_default();
        let ranges: Vec<Range> = area.split_whitespace().filter_map(Range::parse).collect();
        let is_pivot = flag(tree, group, "pivot") == Some(true);
        for node in tree.children_named(group, ns::SHEET, "cfRule") {
            let extension = extension(tree, node);
            let reader = Reader { tree, theme, node };
            let condition = Some(())
                .filter(|()| !is_pivot && !ranges.is_empty())
                .and_then(|()| reader.condition(&ranges, extension.as_deref()));
            let condition = condition.unwrap_or_else(|| {
                let name = tree.attribute(node, "type").unwrap_or_default();
                Condition::Foreign(name.into_owned())
            });
            let format = number::<usize>(tree, node, "dxfId").and_then(|at| formats.get(at));
            let rule = ConditionalRule {
                format: format
                    .filter(|_| condition.has_format())
                    .cloned()
                    .unwrap_or_default(),
                stops: flag(tree, node, "stopIfTrue") == Some(true),
                ranges: ranges.clone(),
                condition,
            };
            let priority = number(tree, node, "priority").unwrap_or(i64::MAX);
            output.push((
                priority,
                Known {
                    node,
                    rule,
                    extension,
                },
            ));
        }
    }
    output.sort_by_key(|(priority, _)| *priority);
    output.into_iter().map(|(_, known)| known).collect()
}

pub(crate) fn notices(tree: &XmlTree, known: &[Known], notices: &mut Vec<Phrase>) {
    let is_known = |node: NodeId| {
        let id = tree.attribute(node, "id");
        let mut extensions = known.iter().map(|known| known.extension.as_deref());
        id.is_some_and(|id| extensions.any(|own| own == Some(id.as_ref())))
    };
    let mut newer = tree.descendants_named(tree.root(), X14, "cfRule");
    if known.iter().any(|known| known.rule.is_foreign()) || newer.any(|node| !is_known(node)) {
        notices.push(Phrase::new(
            "Часть правил условного форматирования сохраняется, но не показывается",
            "Some conditional formatting rules are preserved but not shown",
        ));
    }
}

fn extension(tree: &XmlTree, rule: NodeId) -> Option<String> {
    let mut ids = tree.descendants_named(rule, X14, "id");
    ids.next().map(|node| tree.text(node).trim().to_owned())
}

struct Reader<'a> {
    tree: &'a XmlTree,
    theme: &'a Theme,
    node: NodeId,
}

impl Reader<'_> {
    fn condition(&self, ranges: &[Range], extension: Option<&str>) -> Option<Condition> {
        let (tree, node) = (self.tree, self.node);
        let kind = tree.attribute(node, "type")?;
        let on = |name: &str| flag(tree, node, name);
        let mut formulas = tree
            .children_named(node, ns::SHEET, "formula")
            .map(|node| tree.text(node))
            .filter(|text| !text.is_empty());
        Some(match kind.as_ref() {
            "cellIs" => {
                let name = tree.attribute(node, "operator")?;
                let mut known = COMPARISONS.iter();
                let (_, comparison) = known.find(|(known, _)| *known == name)?;
                Condition::Compare {
                    comparison: *comparison,
                    first: formulas.next()?,
                    second: match comparison.is_pair() {
                        true => Some(formulas.next()?),
                        false => None,
                    },
                }
            }
            "expression" => Condition::Formula(formulas.next()?),
            "containsBlanks" => Condition::Blank(true),
            "notContainsBlanks" => Condition::Blank(false),
            "containsErrors" => Condition::Error(true),
            "notContainsErrors" => Condition::Error(false),
            "duplicateValues" => Condition::Repeated { is_unique: false },
            "uniqueValues" => Condition::Repeated { is_unique: true },
            "top10" => Condition::Top {
                count: number(tree, node, "rank")?,
                is_percent: on("percent") == Some(true),
                is_bottom: on("bottom") == Some(true),
            },
            "aboveAverage" => Condition::Average {
                is_below: on("aboveAverage") == Some(false),
                includes_equal: on("equalAverage") == Some(true),
                deviations: number(tree, node, "stdDev").unwrap_or(0),
            },
            "timePeriod" => {
                let name = tree.attribute(node, "timePeriod")?;
                let mut known = PERIODS.iter();
                Condition::Period(known.find(|(known, _)| *known == name)?.1)
            }
            "colorScale" => self.scale(tree.child(node, ns::SHEET, "colorScale")?)?,
            "dataBar" => self.bar(tree.child(node, ns::SHEET, "dataBar")?, extension)?,
            "iconSet" => self.icons(tree.child(node, ns::SHEET, "iconSet")?)?,
            name => {
                let (_, _, kind) = TEXTS.iter().find(|(known, _, _)| *known == name)?;
                self.text(*kind, ranges, formulas.next()?)
            }
        })
    }

    /// Excel проверяет формулу, а не атрибут `text`. Непривычная формула
    /// показывается как есть.
    fn text(&self, kind: TextMatch, ranges: &[Range], formula: String) -> Condition {
        let Some(text) = self.tree.attribute(self.node, "text") else {
            return Condition::Formula(formula);
        };
        let condition = Condition::Text {
            kind,
            text: text.into_owned(),
        };
        let probe = ConditionalRule::new(ranges.to_vec(), condition);
        let usual = probe.condition.file_formula(probe.corner());
        let usual = usual.unwrap_or_default();
        let Condition::Text { text, .. } = &probe.condition else {
            return Condition::Formula(formula);
        };
        // Excel 2007 записывал длину числом.
        let quoted = text.replace('"', "\"\"");
        let length = text.encode_utf16().count().to_string();
        let older = usual.replacen(&format!("LEN(\"{quoted}\")"), &length, 1);
        match formula == usual || formula == older {
            true => probe.condition,
            false => Condition::Formula(formula),
        }
    }

    fn bound(&self, node: NodeId) -> Option<Bound> {
        let name = self.tree.attribute(node, "type")?;
        let (_, kind) = BOUNDS.iter().find(|(known, _)| *known == name)?;
        let bound = Bound::of(*kind);
        if !bound.has_value() {
            return Some(bound);
        }
        let value = self.tree.attribute(node, "val")?;
        (!value.is_empty()).then(|| Bound::new(*kind, value))
    }

    fn scale(&self, node: NodeId) -> Option<Condition> {
        let tree = self.tree;
        let bounds = tree.children_named(node, ns::SHEET, "cfvo");
        let colors = tree.children_named(node, ns::SHEET, "color");
        let stops: Option<Vec<ScaleStop>> = bounds
            .zip(colors)
            .map(|(bound, color)| {
                Some(ScaleStop {
                    bound: self.bound(bound)?,
                    color: self.theme.color(tree, color)?,
                })
            })
            .collect();
        let stops = stops.filter(|stops| matches!(stops.len(), 2 | 3))?;
        Some(Condition::Scale(stops))
    }

    fn icons(&self, node: NodeId) -> Option<Condition> {
        let tree = self.tree;
        let set = match tree.attribute(node, "iconSet") {
            Some(name) => IconSet::parse(&name)?,
            None => IconSet::Lights3,
        };
        let bounds: Option<Vec<(Bound, bool)>> = tree
            .children_named(node, ns::SHEET, "cfvo")
            .map(|node| {
                let bound = self.bound(node).filter(Bound::has_value)?;
                Some((bound, flag(tree, node, "gte").unwrap_or(true)))
            })
            .collect();
        Some(Condition::Icons(IconRule {
            set,
            bounds: bounds.filter(|bounds| bounds.len() == set.count())?,
            is_reversed: flag(tree, node, "reverse") == Some(true),
            hides_value: flag(tree, node, "showValue") == Some(false),
        }))
    }

    fn bar(&self, node: NodeId, extension: Option<&str>) -> Option<Condition> {
        let tree = self.tree;
        let mut bounds = tree.children_named(node, ns::SHEET, "cfvo");
        let (low, high) = (self.bound(bounds.next()?)?, self.bound(bounds.next()?)?);
        let color = tree.child(node, ns::SHEET, "color")?;
        let bar = DataBar {
            low,
            high,
            color: self.theme.color(tree, color)?,
            negative: None,
            is_solid: false,
            hides_value: flag(tree, node, "showValue") == Some(false),
            lengths: self.lengths(node),
        };
        let extended = extension.and_then(|id| self.extended(id, &bar));
        Some(Condition::Bar(extended.unwrap_or(bar)))
    }

    fn lengths(&self, node: NodeId) -> (u32, u32) {
        let length = |name, usual: u32| number(self.tree, node, name).unwrap_or(usual).min(100);
        let (low, high) = (length("minLength", 10), length("maxLength", 90));
        (low.min(high), high)
    }

    /// Гистограмма Excel 2010 уточняет границы, длину и цвет отрицательных.
    fn extended(&self, id: &str, base: &DataBar) -> Option<DataBar> {
        let tree = self.tree;
        let mut rules = tree.descendants_named(tree.root(), X14, "cfRule");
        let rule = rules.find(|node| tree.attribute(*node, "id").as_deref() == Some(id))?;
        let node = tree.child(rule, X14, "dataBar")?;
        let bound = |node: NodeId| {
            let name = tree.attribute(node, "type")?;
            let kind = match name.as_ref() {
                "autoMin" | "autoMax" => BoundKind::Automatic,
                name => BOUNDS.iter().find(|(known, _)| *known == name)?.1,
            };
            let bound = Bound::of(kind);
            if !bound.has_value() {
                return Some(bound);
            }
            let value = tree.text(tree.elements(node).next()?);
            (!value.is_empty()).then(|| Bound::new(kind, value))
        };
        let mut bounds = tree.children_named(node, X14, "cfvo");
        let is_same = flag(tree, node, "negativeBarColorSameAsPositive") == Some(true);
        let negative = tree.child(node, X14, "negativeFillColor");
        Some(DataBar {
            low: bound(bounds.next()?)?,
            high: bound(bounds.next()?)?,
            negative: negative
                .filter(|_| !is_same)
                .and_then(|node| self.theme.color(tree, node)),
            is_solid: flag(tree, node, "gradient") == Some(false),
            hides_value: flag(tree, node, "showValue") == Some(false) || base.hides_value,
            lengths: self.lengths(node),
            ..base.clone()
        })
    }
}
