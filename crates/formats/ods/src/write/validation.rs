//! Проверка данных.

use ro_calc::{Cell, Range};
use ro_i18n::Phrase;
use ro_odf::attribute;
use ro_sheets::{Comparison, Criterion, Message, Quantity, Severity};

use super::Writer;
use super::cell::paragraphs;
use crate::condition::{quoted, sign};
use crate::formula::address::sheet_text;
use crate::formula::write_condition;

impl Writer<'_> {
    /// Записывает правила листа и возвращает их имена с областями.
    pub(super) fn checks(&mut self, index: usize) -> Vec<(String, Vec<Range>)> {
        let sheet = &self.ledger.sheets[index];
        let mut output = Vec::new();
        for rule in &sheet.extras.validations {
            let Some(condition) = condition(&rule.criterion) else {
                self.notice(Phrase::new(
                    "Часть проверок данных не перенесена",
                    "Some data validation rules were not carried over",
                ));
                continue;
            };
            self.validation_count += 1;
            let name = format!("val{}", self.validation_count);
            let mut text = format!(
                "<table:content-validation table:name=\"{name}\"{condition} table:allow-empty-cell=\"{}\"{}",
                rule.skips_blank,
                attribute("table:base-cell-address", &base(&sheet.name, rule.corner()))
            );
            if let Criterion::List { has_arrow, .. } = &rule.criterion {
                let shown = if *has_arrow { "unsorted" } else { "none" };
                text += &format!(" table:display-list=\"{shown}\"");
            }
            text.push('>');
            text += &message("help-message", &rule.prompt, rule.shows_prompt, "");
            let severity = match rule.severity {
                Severity::Stop => "stop",
                Severity::Warning => "warning",
                Severity::Information => "information",
            };
            text += &message(
                "error-message",
                &rule.alert,
                rule.shows_alert,
                &format!(" table:message-type=\"{severity}\""),
            );
            self.validations += &(text + "</table:content-validation>");
            output.push((name, rule.ranges.clone()));
        }
        output
    }
}

pub(super) fn base(sheet: &str, cell: Cell) -> String {
    format!("{}.{cell}", sheet_text(sheet))
}

fn message(name: &str, message: &Message, is_shown: bool, more: &str) -> String {
    let title = match message.title.is_empty() {
        true => String::new(),
        false => attribute("table:title", &message.title),
    };
    let text = match message.text.is_empty() {
        true => String::new(),
        false => paragraphs(&message.text),
    };
    format!("<table:{name}{title} table:display=\"{is_shown}\"{more}>{text}</table:{name}>")
}

/// Атрибут с условием. Пусто — годится любое значение.
fn condition(criterion: &Criterion) -> Option<String> {
    let text = match criterion {
        Criterion::Any => return Some(String::new()),
        Criterion::Formula(own) => format!("is-true-formula({})", write_condition(own)?),
        Criterion::List { source, .. } => {
            let inner = source
                .strip_prefix('"')
                .and_then(|own| own.strip_suffix('"'));
            let list = match inner {
                Some(words) => {
                    let words = words.replace("\"\"", "\"");
                    let words: Vec<String> =
                        words.split(',').map(|own| quoted(own.trim())).collect();
                    words.join(";")
                }
                None => write_condition(source)?,
            };
            format!("cell-content-is-in-list({list})")
        }
        Criterion::Limits {
            quantity,
            comparison,
            first,
            second,
        } => {
            let first = write_condition(first)?;
            let second = match second {
                Some(second) => Some(write_condition(second)?),
                None => None,
            };
            let (start, name) = match quantity {
                Quantity::Whole => ("cell-content-is-whole-number() and ", "cell-content"),
                Quantity::Decimal => ("cell-content-is-decimal-number() and ", "cell-content"),
                Quantity::Date => ("cell-content-is-date() and ", "cell-content"),
                Quantity::Time => ("cell-content-is-time() and ", "cell-content"),
                Quantity::Length => ("", "cell-content-text-length"),
            };
            let rest = match (comparison, second) {
                (Comparison::Between, Some(second)) => format!("-is-between({first},{second})"),
                (Comparison::NotBetween, Some(second)) => {
                    format!("-is-not-between({first},{second})")
                }
                (comparison, _) => format!("(){}{first}", sign(*comparison)?),
            };
            format!("{start}{name}{rest}")
        }
        Criterion::Foreign(_) => return None,
    };
    Some(attribute("table:condition", &format!("of:{text}")))
}
