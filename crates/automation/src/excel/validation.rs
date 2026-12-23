//! Проверка данных: `Range.Validation`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Language;
use ro_sheets::{
    Comparison, Criterion, Message, Quantity, Severity, Validation, list_source, rule_formula,
    validation_limit,
};

use super::Excel;
use super::condition::{comparison, comparison_number};
use super::thing::{Thing, Zone};
use crate::given::{arranged, given as present, needed, nothing, whole};

const QUANTITIES: [(i64, Quantity); 5] = [
    (1, Quantity::Whole),
    (2, Quantity::Decimal),
    (4, Quantity::Date),
    (5, Quantity::Time),
    (6, Quantity::Length),
];

/// Перечень макроса: через запятую, а в русской программе и через точку с
/// запятой.
fn choices(text: &str) -> String {
    if text.trim_start().starts_with('=') {
        return text.to_owned();
    }
    let mark = if text.contains(';') { ';' } else { ',' };
    let own = text.split(mark).map(str::trim);
    own.collect::<Vec<_>>().join("\n") + "\n"
}

fn number(criterion: &Criterion) -> i32 {
    match criterion {
        Criterion::Any => 0,
        Criterion::Limits { quantity, .. } => {
            let own = QUANTITIES.iter().find(|(_, own)| own == quantity);
            own.map_or(0, |(number, _)| *number as i32)
        }
        Criterion::List { .. } => 3,
        Criterion::Formula(_) | Criterion::Foreign(_) => 7,
    }
}

impl Excel {
    fn checked(&self, zone: &Zone) -> Option<&Validation> {
        let mut own = self.book().validations(zone.sheet).iter();
        own.find(|own| own.contains(zone.first().start))
    }

    fn criterion_of(
        &self,
        kind: i64,
        operator: &Value,
        first: &Value,
        second: &Value,
    ) -> Result<Criterion, Fault> {
        let needs = |own| needed(present(own));
        Ok(match kind {
            0 => Criterion::Any,
            3 => {
                let text = choices(&self.text(needs(first)?)?);
                Criterion::List {
                    source: self.tried(|language: Language| list_source(&text, language))?,
                    has_arrow: true,
                }
            }
            7 => {
                let text = self.text(needs(first)?)?;
                Criterion::Formula(self.tried(|language| rule_formula(&text, language))?)
            }
            kind => {
                let known = QUANTITIES.iter().find(|(own, _)| *own == kind);
                let (_, quantity) = *known.ok_or(Fault::ARGUMENT)?;
                let comparison: Comparison = comparison(whole(operator)?.unwrap_or(1))?;
                Criterion::Limits {
                    quantity,
                    comparison,
                    first: self.bound(needs(first)?, validation_limit)?,
                    second: match comparison.is_pair() {
                        true => Some(self.bound(needs(second)?, validation_limit)?),
                        false => None,
                    },
                }
            }
        })
    }

    pub(super) fn of_validation(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        const NAMES: [&str; 5] = ["type", "alertstyle", "operator", "formula1", "formula2"];
        match member {
            "add" | "modify" => {
                let [kind, style, operator, first, second] = arranged(given, NAMES)?;
                let known = self.checked(zone).cloned();
                if member == "add" && known.is_some() {
                    // Так же отвечает Excel: прежнюю проверку сначала удаляют.
                    return Err(Fault::host(self.language.pick(
                        "у ячеек уже есть проверка данных, сначала удалите её",
                        "the cells already have data validation, delete it first",
                    )));
                }
                let usual = known.as_ref().map(|own| i64::from(number(&own.criterion)));
                let kind = whole(&kind)?.or(usual).ok_or(Fault::OPTIONAL)?;
                let criterion = self.criterion_of(kind, &operator, &first, &second)?;
                let base = match known {
                    Some(own) => own,
                    None => Validation::new(Vec::new(), Criterion::Any),
                };
                let severity = match whole(&style)? {
                    None => base.severity,
                    Some(1) => Severity::Stop,
                    Some(2) => Severity::Warning,
                    Some(3) => Severity::Information,
                    Some(_) => return Err(Fault::ARGUMENT),
                };
                let own = Validation {
                    ranges: zone.ranges.clone(),
                    criterion,
                    severity,
                    ..base
                };
                let edit = self.book().set_validation(zone.sheet, own);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "delete" => {
                nothing(given)?;
                for range in &zone.ranges {
                    let edit = self.book().clear_validations(zone.sheet, *range);
                    self.commit(edit)?;
                }
                Ok(Value::Empty)
            }
            "parent" => Ok(Thing::Range(zone.clone()).value()),
            _ => {
                let own = self.checked(zone).ok_or(Fault::host(""))?;
                self.shown_validation(own, member)
            }
        }
    }

    fn shown_validation(&self, own: &Validation, member: &str) -> Result<Value, Fault> {
        let formula = |text: &str| Value::text(format!("={text}"));
        Ok(match member {
            "type" => Value::Long(number(&own.criterion)),
            "alertstyle" => Value::Long(match own.severity {
                Severity::Stop => 1,
                Severity::Warning => 2,
                Severity::Information => 3,
            }),
            "operator" => match &own.criterion {
                Criterion::Limits { comparison, .. } => Value::Long(comparison_number(*comparison)),
                _ => Value::Long(1),
            },
            "formula1" => match &own.criterion {
                Criterion::List { source, .. } => {
                    let plain = source
                        .strip_prefix('"')
                        .and_then(|own| own.strip_suffix('"'));
                    match plain {
                        Some(plain) => Value::text(plain.replace("\"\"", "\"")),
                        None => formula(source),
                    }
                }
                Criterion::Limits { first, .. } => Value::from(first.as_str()),
                Criterion::Formula(own) | Criterion::Foreign(own) => formula(own),
                Criterion::Any => Value::from(""),
            },
            "formula2" => match &own.criterion {
                Criterion::Limits {
                    second: Some(own), ..
                } => Value::from(own.as_str()),
                _ => Value::from(""),
            },
            "ignoreblank" => Value::Boolean(own.skips_blank),
            "incelldropdown" => Value::Boolean(own.has_arrow()),
            "inputtitle" => Value::from(own.prompt.title.as_str()),
            "inputmessage" => Value::from(own.prompt.text.as_str()),
            "errortitle" => Value::from(own.alert.title.as_str()),
            "errormessage" => Value::from(own.alert.text.as_str()),
            "showinput" => Value::Boolean(own.shows_prompt),
            "showerror" => Value::Boolean(own.shows_alert),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_validation(
        &mut self,
        zone: &Zone,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let known = self.checked(zone).cloned();
        let mut own = known.ok_or_else(|| {
            Fault::host(self.language.pick(
                "у ячеек нет проверки данных",
                "the cells have no data validation",
            ))
        })?;
        let line = |own: &mut Message, is_title: bool, text: String| match is_title {
            true => own.title = text,
            false => own.text = text,
        };
        match member {
            "ignoreblank" => own.skips_blank = self.truth(value)?,
            "incelldropdown" => {
                let is_shown = self.truth(value)?;
                // У других проверок кнопки нет, значение Excel просто хранит.
                if let Criterion::List { has_arrow, .. } = &mut own.criterion {
                    *has_arrow = is_shown;
                }
            }
            "inputtitle" | "inputmessage" => {
                line(&mut own.prompt, member == "inputtitle", self.text(value)?);
            }
            "errortitle" | "errormessage" => {
                line(&mut own.alert, member == "errortitle", self.text(value)?);
            }
            "showinput" => own.shows_prompt = self.truth(value)?,
            "showerror" => own.shows_alert = self.truth(value)?,
            "imemode" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        }
        own.ranges.clone_from(&zone.ranges);
        let edit = self.book().set_validation(zone.sheet, own);
        self.commit(edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_split_by_either_separator() {
        assert_eq!(choices("Да, Нет"), "Да\nНет\n");
        assert_eq!(choices("1,5;2,5"), "1,5\n2,5\n");
        assert_eq!(choices("=A1:A3"), "=A1:A3");
    }
}
