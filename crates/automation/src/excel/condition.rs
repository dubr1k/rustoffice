//! Условное форматирование: `FormatConditions`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::SheetId;
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    Comparison, Condition, ConditionalRule, DataBar, EditError, IconRule, IconSet, Period,
    SheetsTransaction, TextMatch, operand, rule_formula,
};

use super::Excel;
use super::thing::{Thing, Zone};
use crate::color;
use crate::given::{arranged, given as present, needed, nothing, place, whole};

const KIND: Phrase = Phrase::new(
    "такой вид условного форматирования макросам пока недоступен",
    "this kind of conditional formatting is not available to macros yet",
);

const PERIODS: [Period; 10] = [
    Period::Today,
    Period::Yesterday,
    Period::LastSevenDays,
    Period::ThisWeek,
    Period::LastWeek,
    Period::LastMonth,
    Period::Tomorrow,
    Period::NextWeek,
    Period::NextMonth,
    Period::ThisMonth,
];
const MATCHES: [TextMatch; 4] = [
    TextMatch::Contains,
    TextMatch::Lacks,
    TextMatch::Begins,
    TextMatch::Ends,
];
const COMPARISONS: [Comparison; 8] = [
    Comparison::Between,
    Comparison::NotBetween,
    Comparison::Equal,
    Comparison::NotEqual,
    Comparison::Greater,
    Comparison::Less,
    Comparison::GreaterOrEqual,
    Comparison::LessOrEqual,
];

/// Сравнение по номеру `xlBetween`…`xlLessEqual`.
pub(super) fn comparison(number: i64) -> Result<Comparison, Fault> {
    let index = usize::try_from(number - 1).map_err(|_| Fault::ARGUMENT)?;
    COMPARISONS.get(index).copied().ok_or(Fault::ARGUMENT)
}

pub(super) fn comparison_number(own: Comparison) -> i32 {
    let index = COMPARISONS.iter().position(|known| *known == own);
    index.map_or(1, |index| index as i32 + 1)
}

fn listed<T: Copy>(known: &[T], number: i64) -> Result<T, Fault> {
    let index = usize::try_from(number).map_err(|_| Fault::ARGUMENT)?;
    known.get(index).copied().ok_or(Fault::ARGUMENT)
}

/// Номер вида `XlFormatConditionType`.
fn kind(condition: &Condition) -> i32 {
    match condition {
        Condition::Compare { .. } => 1,
        Condition::Formula(_) | Condition::Foreign(_) => 2,
        Condition::Scale(_) => 3,
        Condition::Bar(_) => 4,
        Condition::Top { .. } => 5,
        Condition::Icons(_) => 6,
        Condition::Repeated { .. } => 8,
        Condition::Text { .. } => 9,
        Condition::Blank(true) => 10,
        Condition::Blank(false) => 13,
        Condition::Period(_) => 11,
        Condition::Average { .. } => 12,
        Condition::Error(true) => 16,
        Condition::Error(false) => 17,
    }
}

/// Вид, который макрос потом настраивает свойствами.
fn usual(member: &str) -> Option<Condition> {
    use ro_sheets::{Bound, BoundKind, ScaleStop};

    let stop = |kind, value: &str, color| ScaleStop {
        bound: Bound::new(kind, value),
        color,
    };
    Some(match member {
        "addcolorscale" => Condition::Scale(vec![
            stop(BoundKind::Least, "", [0xF8, 0x69, 0x6B]),
            stop(BoundKind::Percentile, "50", [0xFF, 0xEB, 0x84]),
            stop(BoundKind::Greatest, "", [0x63, 0xBE, 0x7B]),
        ]),
        "adddatabar" => Condition::Bar(DataBar::new([0x63, 0x8E, 0xC6])),
        "addiconsetcondition" => Condition::Icons(IconRule::new(IconSet::Lights3)),
        "addtop10" => Condition::Top {
            count: 10,
            is_percent: false,
            is_bottom: false,
        },
        "addaboveaverage" => Condition::Average {
            is_below: false,
            includes_equal: false,
            deviations: 0,
        },
        "adduniquevalues" => Condition::Repeated { is_unique: true },
        _ => return None,
    })
}

impl Excel {
    /// Формулы условий макросы пишут по-английски, а записанные в другой
    /// программе — на её языке. Подходит то, что удалось разобрать.
    pub(super) fn tried<T>(
        &self,
        read: impl Fn(Language) -> Result<T, EditError>,
    ) -> Result<T, Fault> {
        let own = read(Language::English).or_else(|_| read(self.language));
        own.map_err(|error| {
            let error = ro_commands::CommandError::invalid(&error);
            crate::suite::refused(&error, self.language)
        })
    }

    /// Граница: число, дата или формула.
    pub(super) fn bound(
        &self,
        value: &Value,
        read: fn(&str, Language, f64) -> Result<String, EditError>,
    ) -> Result<String, Fault> {
        let text = match self.plain(value)? {
            Value::Date(own) => ro_calc::general_text(own),
            Value::Text(own) => own.to_string(),
            // Число записывается без разделителей языка.
            own => match own.number() {
                Ok(own) => ro_calc::general_text(own),
                Err(_) => self.text(&own)?,
            },
        };
        let now = self.book().book.environment.now;
        self.tried(|language| read(&text, language, now))
    }

    /// Номера правил листа, которые касаются диапазона.
    fn rules_in(&self, zone: &Zone) -> Vec<usize> {
        let rules = self.book().rules(zone.sheet).iter().enumerate();
        let own = rules.filter(|(_, rule)| zone.ranges.iter().any(|own| rule.touches(*own)));
        own.map(|(index, _)| index).collect()
    }

    fn add_rule(&mut self, zone: &Zone, condition: Condition) -> Result<Value, Fault> {
        let rule = ConditionalRule::new(zone.ranges.clone(), condition);
        // Новое правило в конце: номера прежних не меняются.
        let index = self.book().rules(zone.sheet).len();
        let edit = self.book().add_rule(zone.sheet, rule, index);
        self.commit(edit)?;
        Ok(Thing::Condition(zone.sheet, index).value())
    }

    pub(super) fn of_conditions(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(self.rules_in(zone).len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let known = self.rules_in(zone);
                let own = known[place(needed(present(&index))?, known.len())?];
                Ok(Thing::Condition(zone.sheet, own).value())
            }
            "add" => {
                let condition = self.described(given)?;
                self.add_rule(zone, condition)
            }
            "delete" => {
                nothing(given)?;
                for range in &zone.ranges {
                    let edit = self.book().clear_rules(zone.sheet, *range);
                    self.commit(edit)?;
                }
                Ok(Value::Empty)
            }
            _ => {
                let mut condition = usual(member).ok_or(Fault::MEMBER.about(member))?;
                if let Condition::Scale(stops) = &mut condition {
                    let [count] = arranged(given, ["colorscaletype"])?;
                    if whole(&count)? == Some(2) {
                        stops.remove(1);
                    }
                }
                self.add_rule(zone, condition)
            }
        }
    }

    fn described(&self, given: &[Given]) -> Result<Condition, Fault> {
        const NAMES: [&str; 8] = [
            "type",
            "operator",
            "formula1",
            "formula2",
            "string",
            "textoperator",
            "dateoperator",
            "scopetype",
        ];
        let [kind, operator, first, second, text, matched, period, _] = arranged(given, NAMES)?;
        let first = || needed(present(&first));
        Ok(match whole(&kind)?.ok_or(Fault::OPTIONAL)? {
            1 => {
                let comparison = comparison(whole(&operator)?.unwrap_or(1))?;
                Condition::Compare {
                    comparison,
                    first: self.bound(first()?, operand)?,
                    second: match comparison.is_pair() {
                        true => Some(self.bound(needed(present(&second))?, operand)?),
                        false => None,
                    },
                }
            }
            2 => {
                let text = self.text(first()?)?;
                Condition::Formula(self.tried(|language| rule_formula(&text, language))?)
            }
            8 => Condition::Repeated { is_unique: false },
            9 => Condition::Text {
                kind: listed(&MATCHES, whole(&matched)?.unwrap_or(0))?,
                text: self.text(needed(present(&text))?)?,
            },
            10 => Condition::Blank(true),
            13 => Condition::Blank(false),
            11 => Condition::Period(listed(&PERIODS, whole(&period)?.unwrap_or(0))?),
            16 => Condition::Error(true),
            17 => Condition::Error(false),
            3 => usual("addcolorscale").ok_or(Fault::ARGUMENT)?,
            4 => usual("adddatabar").ok_or(Fault::ARGUMENT)?,
            5 => usual("addtop10").ok_or(Fault::ARGUMENT)?,
            6 => usual("addiconsetcondition").ok_or(Fault::ARGUMENT)?,
            12 => usual("addaboveaverage").ok_or(Fault::ARGUMENT)?,
            _ => return Err(Fault::ARGUMENT),
        })
    }

    fn rule(&self, sheet: SheetId, index: usize) -> Result<&ConditionalRule, Fault> {
        self.book().rules(sheet).get(index).ok_or(Fault::OBJECT)
    }

    fn change_rule(
        &mut self,
        (sheet, index): (SheetId, usize),
        change: impl FnOnce(&mut ConditionalRule),
    ) -> Result<(), Fault> {
        let mut rule = self.rule(sheet, index)?.clone();
        change(&mut rule);
        let edit: Result<SheetsTransaction, EditError> =
            self.book().replace_rule(sheet, index, rule);
        self.commit(edit)
    }

    pub(super) fn of_condition(
        &mut self,
        sheet: SheetId,
        index: usize,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let rule = self.rule(sheet, index)?;
        let formula = |own: &str| Value::text(format!("={own}"));
        match member {
            "type" => Ok(Value::Long(kind(&rule.condition))),
            "operator" => match &rule.condition {
                Condition::Compare { comparison, .. } => {
                    Ok(Value::Long(comparison_number(*comparison)))
                }
                _ => Err(Fault::MEMBER.about(member)),
            },
            "formula1" => match &rule.condition {
                Condition::Compare { first, .. } => Ok(formula(first)),
                Condition::Formula(own) => Ok(formula(own)),
                _ => Err(Fault::MEMBER.about(member)),
            },
            "formula2" => match &rule.condition {
                Condition::Compare {
                    second: Some(own), ..
                } => Ok(formula(own)),
                _ => Err(Fault::MEMBER.about(member)),
            },
            "text" => match &rule.condition {
                Condition::Text { text, .. } => Ok(Value::from(text.as_str())),
                _ => Err(Fault::MEMBER.about(member)),
            },
            "stopiftrue" => Ok(Value::Boolean(rule.stops)),
            "priority" => Ok(Value::count(index + 1)),
            "appliesto" => {
                let first = *rule.ranges.first().ok_or(Fault::OBJECT)?;
                let ranges = rule.ranges.clone();
                let zone = self.zone(sheet, first);
                let unit = zone.unit;
                Ok(Thing::Range(zone.with(ranges, unit)).value())
            }
            "font" => Ok(Thing::ConditionLook(sheet, index, false).value()),
            "interior" => Ok(Thing::ConditionLook(sheet, index, true).value()),
            "delete" => {
                nothing(given)?;
                let edit = self.book().remove_rule(sheet, index);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "modify" => {
                let condition = self.described(given)?;
                self.change_rule((sheet, index), |rule| rule.condition = condition)?;
                Ok(Value::Empty)
            }
            "setfirstpriority" | "setlastpriority" => {
                let last = self.book().rules(sheet).len() - 1;
                let to = if member == "setfirstpriority" {
                    0
                } else {
                    last
                };
                let edit = self.book().move_rule(sheet, index, to);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "borders" | "colorscalecriteria" | "iconcriteria" | "barcolor" | "minpoint"
            | "maxpoint" => Err(self.unsupported(KIND)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_condition(
        &mut self,
        sheet: SheetId,
        index: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let mut condition = self.rule(sheet, index)?.condition.clone();
        match (member, &mut condition) {
            ("stopiftrue", _) => {
                let own = self.truth(value)?;
                return self.change_rule((sheet, index), |rule| {
                    // Шкалы и значки остальные правила не останавливают.
                    rule.stops = own && rule.condition.has_format();
                });
            }
            ("priority", _) => {
                let last = self.book().rules(sheet).len();
                let to = place(&self.plain(value)?, last)?;
                let edit = self.book().move_rule(sheet, index, to);
                return self.commit(edit);
            }
            ("numberformat", _) => {
                let code = self.text(value)?;
                return self.change_rule((sheet, index), |rule| {
                    rule.format.number = Some(ro_sheets::NumberFormat::new(&code));
                });
            }
            ("dupeunique", Condition::Repeated { is_unique }) => {
                *is_unique = self.whole(value)? == 0;
            }
            (
                "abovebelow",
                Condition::Average {
                    is_below,
                    includes_equal,
                    ..
                },
            ) => {
                (*is_below, *includes_equal) = match self.whole(value)? {
                    0 => (false, false),
                    1 => (true, false),
                    2 => (false, true),
                    3 => (true, true),
                    _ => return Err(self.unsupported(KIND)),
                };
            }
            ("topbottom", Condition::Top { is_bottom, .. }) => {
                *is_bottom = self.whole(value)? == 0;
            }
            ("percent", Condition::Top { is_percent, .. }) => *is_percent = self.truth(value)?,
            ("rank", Condition::Top { count, .. }) => {
                *count = u32::try_from(self.whole(value)?).map_err(|_| Fault::ARGUMENT)?;
            }
            ("reverseorder", Condition::Icons(own)) => own.is_reversed = self.truth(value)?,
            ("showicononly", Condition::Icons(own)) => own.hides_value = self.truth(value)?,
            ("showvalue", Condition::Bar(own)) => own.hides_value = !self.truth(value)?,
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.change_rule((sheet, index), |rule| rule.condition = condition)
    }

    pub(super) fn of_condition_look(
        &mut self,
        sheet: SheetId,
        index: usize,
        is_fill: bool,
        member: &str,
    ) -> Result<Value, Fault> {
        let own = &self.rule(sheet, index)?.format;
        let flag = |own: Option<bool>| own.map_or(Value::Null, Value::Boolean);
        let color = if is_fill { own.fill } else { own.color };
        Ok(match member {
            "color" => color.map_or(Value::Null, color::to_value),
            "colorindex" => color.map_or(Value::Null, |own| Value::Long(color::index(own))),
            "bold" if !is_fill => flag(own.bold),
            "italic" if !is_fill => flag(own.italic),
            "strikethrough" if !is_fill => flag(own.strike),
            "underline" if !is_fill => own
                .underline
                .map_or(Value::Null, |own| Value::Long(if own { 2 } else { -4142 })),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_condition_look(
        &mut self,
        place: (SheetId, usize),
        is_fill: bool,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let value = self.plain(value)?;
        let mut format = self.rule(place.0, place.1)?.format.clone();
        let truth = |own: &Value| match own {
            Value::Null => Ok(None),
            own => own.truth(self.locale()).map(Some),
        };
        match member {
            "color" | "colorindex" => {
                let color = match member {
                    "color" => Some(color::from_value(&value)?),
                    _ => color::indexed(&value)?,
                };
                match is_fill {
                    true => format.fill = color,
                    false => format.color = color,
                }
            }
            "bold" if !is_fill => format.bold = truth(&value)?,
            "italic" if !is_fill => format.italic = truth(&value)?,
            "strikethrough" if !is_fill => format.strike = truth(&value)?,
            "underline" if !is_fill => {
                format.underline = Some(match &value {
                    Value::Boolean(own) => *own,
                    own => own.whole()? != -4142,
                });
            }
            "fontstyle" if !is_fill => {
                let own = self.text(&value)?.to_lowercase();
                format.bold = Some(own.contains("bold") || own.contains("полужирный"));
                format.italic = Some(own.contains("italic") || own.contains("курсив"));
            }
            // Узор без цвета и оттенки темы записывает макрорекордер.
            "pattern" | "patterncolorindex" | "tintandshade" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.change_rule(place, |rule| rule.format = format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons_follow_the_numbers_of_excel() {
        assert_eq!(comparison(5).unwrap(), Comparison::Greater);
        assert_eq!(comparison_number(Comparison::LessOrEqual), 8);
        assert!(comparison(0).is_err());
        assert!(comparison(9).is_err());
    }
}
