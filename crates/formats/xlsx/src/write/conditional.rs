//! Запись правил условного форматирования изменившегося листа. Нетронутые
//! правила переносятся своей исходной записью.

use ro_calc::Range;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::{OpcError, ns};
use ro_sheets::{
    Bound, BoundKind, Condition, ConditionalRule, DataBar, IconRule, RuleFormat, ScaleStop,
};

use super::after;
use super::styles::hex;
use crate::XlsxError;
use crate::read::conditional::{BOUNDS, COMPARISONS, Known, PERIODS, TEXTS, X14};

const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";
/// Расширение листа с новыми гистограммами и ссылка на него из правила.
const SHEET_EXTENSION: &str = "{78C0D931-6437-407d-A8EE-F0AAD7539E65}";
const RULE_EXTENSION: &str = "{B025F937-C7B1-47D3-B67F-A62EFF666E3E}";

/// Номера отличительных форматов, которых требуют новые правила.
pub(super) type Formats = Vec<(RuleFormat, u32)>;

/// Правила одного адреса в общем элементе.
struct Group {
    ranges: Vec<Range>,
    /// Прочие атрибуты исходного элемента.
    attributes: String,
    rules: String,
}

struct Writer<'a> {
    tree: &'a XmlTree,
    prefix: &'a str,
    formats: &'a Formats,
}

pub(super) fn write(
    tree: &XmlTree,
    known: &[Known],
    rules: &[ConditionalRule],
    formats: &Formats,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let root = tree.root();
    let writer = Writer {
        tree,
        prefix: tree.prefix(root),
        formats,
    };
    let sources = sources(known, rules);
    let mut groups: Vec<Group> = Vec::new();
    let mut bars = Vec::new();
    let mut used: Vec<&str> = known
        .iter()
        .filter_map(|known| known.extension.as_deref())
        .collect();
    let ids: Vec<String> = (1..)
        .map(|number| format!("{{DA7ABA25-0000-4000-8000-{number:012X}}}"))
        .filter(|id| !used.contains(&id.as_str()))
        .take(rules.len())
        .collect();
    let mut free = ids.iter();
    for (index, (rule, source)) in rules.iter().zip(&sources).enumerate() {
        let priority = index + 1;
        let (attributes, xml) = match source {
            Some(at) => {
                let known = &known[*at];
                used.retain(|id| known.extension.as_deref() != Some(id));
                (writer.attributes(known.node), writer.raw(known, priority)?)
            }
            None => {
                let id = match &rule.condition {
                    Condition::Bar(bar) => free.next().map(|id| {
                        bars.push((id.as_str(), bar, rule));
                        id.as_str()
                    }),
                    _ => None,
                };
                (String::new(), writer.rule(rule, priority, id))
            }
        };
        let same =
            |group: &&mut Group| group.ranges == rule.ranges && group.attributes == attributes;
        match groups.iter_mut().find(same) {
            Some(group) => group.rules.push_str(&xml),
            None => groups.push(Group {
                ranges: rule.ranges.clone(),
                attributes,
                rules: xml,
            }),
        }
    }
    writer.place(&groups, patch);
    // Остались номера правил, которые удалены или записаны заново.
    writer.extensions(&used, &bars, patch)
}

/// Какая исходная запись годится каждому правилу.
fn sources(known: &[Known], rules: &[ConditionalRule]) -> Vec<Option<usize>> {
    let mut free: Vec<bool> = vec![true; known.len()];
    let mut take = |matches: &dyn Fn(&ConditionalRule) -> bool| {
        let mut places = known.iter().zip(&free).enumerate();
        let found = places.find(|(_, (known, free))| **free && matches(&known.rule));
        let at = found.map(|(at, _)| at)?;
        free[at] = false;
        Some(at)
    };
    let exact: Vec<Option<usize>> = rules
        .iter()
        .map(|rule| match rule.is_foreign() {
            // Такие правила не меняют и не переставляют между собой.
            true => take(&|known| known.is_foreign()),
            false => take(&|known| known == rule),
        })
        .collect();
    let pairs = rules.iter().zip(exact);
    pairs
        .map(|(rule, exact)| {
            // Другая область с той же первой ячейкой формул не меняет, но у
            // гистограммы она записана ещё и в расширении.
            let is_same = |known: &ConditionalRule| {
                known.corner() == rule.corner()
                    && known.condition == rule.condition
                    && known.format == rule.format
                    && known.stops == rule.stops
            };
            let is_bar = matches!(rule.condition, Condition::Bar(_));
            exact.or_else(|| (!is_bar).then(|| take(&is_same)).flatten())
        })
        .collect()
}

/// Исправленная запись элемента.
pub(super) fn within(tree: &XmlTree, node: NodeId, patch: Patch) -> Result<String, XlsxError> {
    let result = patch.apply_within(tree.source(), tree.span(node));
    result.map_err(|error| {
        let part = tree.local_name(tree.root()).to_owned();
        OpcError::Patch { part, error }.into()
    })
}

fn flag_attribute(name: &str, value: bool) -> String {
    let value = u8::from(value);
    format!(" {name}=\"{value}\"")
}

pub(super) fn area(ranges: &[Range]) -> String {
    let parts: Vec<String> = ranges.iter().map(Range::to_string).collect();
    parts.join(" ")
}

impl Writer<'_> {
    /// Атрибуты группы, кроме области.
    fn attributes(&self, rule: NodeId) -> String {
        let Some(group) = self.tree.parent(rule) else {
            return String::new();
        };
        let known = self.tree.attributes(group).into_iter();
        known
            .filter(|attribute| attribute.local != "sqref")
            .map(|attribute| &self.tree.source()[attribute.full_range])
            .collect()
    }

    fn raw(&self, known: &Known, priority: usize) -> Result<String, XlsxError> {
        let (tree, node) = (self.tree, known.node);
        let mut patch = Patch::new();
        patch.set_attribute(tree, node, "priority", Some(&priority.to_string()));
        within(tree, node, patch)
    }

    fn place(&self, groups: &[Group], patch: &mut Patch) {
        let (tree, p) = (self.tree, self.prefix);
        let xml: String = groups
            .iter()
            .map(|group| {
                let area = area(&group.ranges);
                let Group {
                    attributes, rules, ..
                } = group;
                format!(
                    "<{p}conditionalFormatting{attributes} sqref=\"{area}\">{rules}</{p}conditionalFormatting>"
                )
            })
            .collect();
        let mut old = tree.children_named(tree.root(), ns::SHEET, "conditionalFormatting");
        match old.next() {
            Some(first) => {
                patch.replace(tree.span(first), xml);
                old.for_each(|node| patch.delete(tree.span(node)));
            }
            None => {
                let before = [
                    "sheetData",
                    "sheetCalcPr",
                    "sheetProtection",
                    "protectedRanges",
                    "scenarios",
                    "autoFilter",
                    "sortState",
                    "dataConsolidate",
                    "customSheetViews",
                    "mergeCells",
                    "phoneticPr",
                ];
                patch.insert(after(tree, &before), xml);
            }
        }
    }

    fn rule(&self, rule: &ConditionalRule, priority: usize, id: Option<&str>) -> String {
        let p = self.prefix;
        let mut attributes = String::new();
        let mut body = String::new();
        let mut formula = |text: &str| {
            let text = escape_text(text);
            body.push_str(&format!("<{p}formula>{text}</{p}formula>"));
        };
        let kind = match &rule.condition {
            Condition::Compare {
                comparison,
                first,
                second,
            } => {
                let mut known = COMPARISONS.iter();
                let name = known.find(|(_, known)| known == comparison);
                let name = name.map_or("equal", |(name, _)| *name);
                attributes.push_str(&format!(" operator=\"{name}\""));
                [first]
                    .into_iter()
                    .chain(second)
                    .for_each(|text| formula(text));
                "cellIs"
            }
            Condition::Text { kind, text } => {
                let mut known = TEXTS.iter();
                let known = known.find(|(_, _, known)| known == kind);
                let (name, operator, _) = known.unwrap_or(&TEXTS[0]);
                let text = escape_attribute(text);
                attributes.push_str(&format!(" operator=\"{operator}\" text=\"{text}\""));
                name
            }
            Condition::Period(period) => {
                let name = PERIODS.iter().find(|(_, known)| known == period);
                let name = name.map_or("today", |(name, _)| *name);
                attributes.push_str(&format!(" timePeriod=\"{name}\""));
                "timePeriod"
            }
            Condition::Top {
                count,
                is_percent,
                is_bottom,
            } => {
                if *is_percent {
                    attributes.push_str(" percent=\"1\"");
                }
                if *is_bottom {
                    attributes.push_str(" bottom=\"1\"");
                }
                attributes.push_str(&format!(" rank=\"{count}\""));
                "top10"
            }
            Condition::Average {
                is_below,
                includes_equal,
                deviations,
            } => {
                if *is_below {
                    attributes.push_str(" aboveAverage=\"0\"");
                }
                if *includes_equal {
                    attributes.push_str(" equalAverage=\"1\"");
                }
                if *deviations > 0 {
                    attributes.push_str(&format!(" stdDev=\"{deviations}\""));
                }
                "aboveAverage"
            }
            Condition::Formula(_) => "expression",
            Condition::Blank(true) => "containsBlanks",
            Condition::Blank(false) => "notContainsBlanks",
            Condition::Error(true) => "containsErrors",
            Condition::Error(false) => "notContainsErrors",
            Condition::Repeated { is_unique: false } => "duplicateValues",
            Condition::Repeated { is_unique: true } => "uniqueValues",
            Condition::Scale(stops) => {
                body = self.scale(stops);
                "colorScale"
            }
            Condition::Bar(bar) => {
                body = self.bar(bar, id);
                "dataBar"
            }
            Condition::Icons(icons) => {
                body = self.icons(icons);
                "iconSet"
            }
            // Записи без источника такие правила не получают.
            Condition::Foreign(_) => return String::new(),
        };
        if let Some(text) = rule.condition.file_formula(rule.corner()) {
            let text = escape_text(&text);
            body.push_str(&format!("<{p}formula>{text}</{p}formula>"));
        }
        if let Some((_, format)) = self.formats.iter().find(|(known, _)| *known == rule.format) {
            attributes.push_str(&format!(" dxfId=\"{format}\""));
        }
        if rule.stops {
            attributes.push_str(" stopIfTrue=\"1\"");
        }
        format!("<{p}cfRule type=\"{kind}\" priority=\"{priority}\"{attributes}>{body}</{p}cfRule>")
    }

    fn bound(&self, bound: &Bound, extra: &str, is_high: bool) -> String {
        let p = self.prefix;
        let mut known = BOUNDS.iter();
        let name = known.find(|(_, kind)| *kind == bound.kind);
        // Старая запись не знает автоматической границы.
        let name = name.map_or(if is_high { "max" } else { "min" }, |(name, _)| *name);
        let value = match bound.has_value() {
            true => format!(" val=\"{}\"", escape_attribute(&bound.value)),
            false => String::new(),
        };
        format!("<{p}cfvo type=\"{name}\"{value}{extra}/>")
    }

    fn color(&self, color: [u8; 3]) -> String {
        let p = self.prefix;
        format!("<{p}color rgb=\"{}\"/>", hex(color))
    }

    fn scale(&self, stops: &[ScaleStop]) -> String {
        let p = self.prefix;
        let bounds = stops.iter().map(|stop| self.bound(&stop.bound, "", false));
        let colors = stops.iter().map(|stop| self.color(stop.color));
        let inner: String = bounds.chain(colors).collect();
        format!("<{p}colorScale>{inner}</{p}colorScale>")
    }

    fn icons(&self, icons: &IconRule) -> String {
        let p = self.prefix;
        let name = icons.set.name();
        let mut attributes = format!(" iconSet=\"{name}\"");
        if icons.hides_value {
            attributes.push_str(&flag_attribute("showValue", false));
        }
        if icons.is_reversed {
            attributes.push_str(&flag_attribute("reverse", true));
        }
        let bounds = icons.bounds.iter().map(|(bound, includes)| {
            let extra = match includes {
                true => String::new(),
                false => flag_attribute("gte", false),
            };
            self.bound(bound, &extra, false)
        });
        let bounds: String = bounds.collect();
        format!("<{p}iconSet{attributes}>{bounds}</{p}iconSet>")
    }

    fn bar(&self, bar: &DataBar, id: Option<&str>) -> String {
        let p = self.prefix;
        let (low, high) = bar.lengths;
        let mut attributes = format!(" minLength=\"{low}\" maxLength=\"{high}\"");
        if bar.hides_value {
            attributes.push_str(&flag_attribute("showValue", false));
        }
        let bounds = self.bound(&bar.low, "", false) + &self.bound(&bar.high, "", true);
        let color = self.color(bar.color);
        let link = id.map(|id| {
            format!(
                "<{p}extLst><{p}ext xmlns:x14=\"{X14}\" uri=\"{RULE_EXTENSION}\"><x14:id>{id}</x14:id></{p}ext></{p}extLst>"
            )
        });
        let link = link.unwrap_or_default();
        format!("<{p}dataBar{attributes}>{bounds}{color}</{p}dataBar>{link}")
    }

    /// Продолжения гистограмм в расширении листа: `gone` убираются, `bars`
    /// добавляются.
    fn extensions(
        &self,
        gone: &[&str],
        bars: &[(&str, &DataBar, &ConditionalRule)],
        patch: &mut Patch,
    ) -> Result<(), XlsxError> {
        let (tree, p, root) = (self.tree, self.prefix, self.tree.root());
        if gone.is_empty() && bars.is_empty() {
            return Ok(());
        }
        let mut lists = tree.descendants_named(root, X14, "conditionalFormattings");
        if let Some(list) = lists.next() {
            let mut body = String::new();
            for group in tree.elements(list) {
                let rules = || tree.children_named(group, X14, "cfRule");
                let is_gone = |rule: &NodeId| {
                    let id = tree.attribute(*rule, "id");
                    id.is_some_and(|id| gone.contains(&id.as_ref()))
                };
                let count = rules().count();
                let removed: Vec<NodeId> = rules().filter(is_gone).collect();
                if count > 0 && removed.len() == count {
                    continue;
                }
                let mut own = Patch::new();
                removed.iter().for_each(|rule| own.delete(tree.span(*rule)));
                body.push_str(&within(tree, group, own)?);
            }
            let x = tree.prefix(list);
            body.extend(
                bars.iter()
                    .map(|(id, bar, rule)| extended(x, id, bar, rule)),
            );
            if !body.is_empty() {
                let open = &tree.source()[tree.open_tag(list)];
                let open = open.trim_end_matches("/>").trim_end_matches('>');
                let name = tree.qualified_name(list);
                patch.replace(tree.span(list), format!("{open}>{body}</{name}>"));
                return Ok(());
            }
            // Пустые оболочки Excel не оставляет.
            let holder = tree.parent(list).unwrap_or(list);
            let outer = tree.parent(holder).filter(|outer| {
                tree.local_name(*outer) == "extLst" && tree.elements(*outer).nth(1).is_none()
            });
            patch.delete(tree.span(outer.unwrap_or(holder)));
            return Ok(());
        }
        if bars.is_empty() {
            return Ok(());
        }
        let body: String = bars
            .iter()
            .map(|(id, bar, rule)| extended("x14:", id, bar, rule))
            .collect();
        let xml = format!(
            "<{p}ext xmlns:x14=\"{X14}\" uri=\"{SHEET_EXTENSION}\"><x14:conditionalFormattings>{body}</x14:conditionalFormattings></{p}ext>"
        );
        let wrapped = || format!("<{p}extLst>{xml}</{p}extLst>");
        match tree.child(root, ns::SHEET, "extLst") {
            Some(list) => match tree.inner(list) {
                Some(inner) => patch.insert(inner.end, xml),
                None => patch.replace(tree.span(list), wrapped()),
            },
            None => {
                if let Some(inner) = tree.inner(root) {
                    patch.insert(inner.end, wrapped());
                }
            }
        }
        Ok(())
    }
}

/// Гистограмма Excel 2010 с осью и цветом отрицательных чисел.
fn extended(x: &str, id: &str, bar: &DataBar, rule: &ConditionalRule) -> String {
    let (low, high) = bar.lengths;
    let mut attributes = format!(" minLength=\"{low}\" maxLength=\"{high}\"");
    if bar.hides_value {
        attributes.push_str(&flag_attribute("showValue", false));
    }
    if bar.is_solid {
        attributes.push_str(&flag_attribute("gradient", false));
    }
    if bar.negative.is_none() {
        attributes.push_str(&flag_attribute("negativeBarColorSameAsPositive", true));
    }
    let bound = |bound: &Bound, automatic: &str| {
        let mut known = BOUNDS.iter();
        let name = match bound.kind {
            BoundKind::Automatic => automatic,
            kind => known
                .find(|(_, known)| *known == kind)
                .map_or(automatic, |(name, _)| *name),
        };
        match bound.has_value() {
            true => {
                let value = escape_text(&bound.value);
                format!("<{x}cfvo type=\"{name}\"><xm:f>{value}</xm:f></{x}cfvo>")
            }
            false => format!("<{x}cfvo type=\"{name}\"/>"),
        }
    };
    let bounds = bound(&bar.low, "autoMin") + &bound(&bar.high, "autoMax");
    let negative = bar.negative.map(|color| {
        let color = hex(color);
        format!("<{x}negativeFillColor rgb=\"{color}\"/>")
    });
    let negative = negative.unwrap_or_default();
    let area = area(&rule.ranges);
    format!(
        "<{x}conditionalFormatting xmlns:xm=\"{XM}\"><{x}cfRule type=\"dataBar\" id=\"{id}\">\
         <{x}dataBar{attributes}>{bounds}{negative}<{x}axisColor rgb=\"FF000000\"/></{x}dataBar></{x}cfRule>\
         <xm:sqref>{area}</xm:sqref></{x}conditionalFormatting>"
    )
}
