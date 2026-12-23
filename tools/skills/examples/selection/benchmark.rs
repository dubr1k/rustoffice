//! Каждый вопрос задаётся независимо на двух языках с прямым и обратным
//! порядком описаний. Правильный ответ остаётся внутри проверки.

use crate::catalog::{entries, skills};
use crate::protocol::{Mode, correct, request};
use ro_ai_transport::{Address, Service};
use ro_tasks::Cancel;
use std::num::NonZeroU16;

pub const CASES: &str = include_str!("questions.tsv");
pub const EXTRA: &str = include_str!("extra.tsv");

#[derive(Default)]
struct Score {
    matches: usize,
    total: usize,
}

impl Score {
    fn record(&mut self, matched: bool) {
        self.total += 1;
        self.matches += usize::from(matched);
    }
    fn report(&self, label: &str) -> bool {
        println!("{label}: {} из {}", self.matches, self.total);
        self.total > 0 && self.matches == self.total
    }
}

pub fn run(port: NonZeroU16, model: &str, mode: Mode, cases: &str) -> Result<bool, String> {
    let url = format!("http://127.0.0.1:{port}/v1");
    let address = Address::parse(&url).map_err(|e| e.to_string())?;
    let service = Service::new(address);
    let cancel = Cancel::new();
    let skills = skills()?;
    let mut list = entries(&skills)?;
    let mut docs = Score::default();
    let mut other = Score::default();
    for order in ["прямой", "обратный"] {
        for (lang, col) in [("ru", 1), ("en", 2)] {
            for (index, line) in cases.lines().enumerate() {
                let row = index + 1;
                let cells: Vec<_> = line.split('\t').collect();
                if cells.len() != 3 {
                    return Err(format!("Строка {row} должна содержать три поля"));
                }
                let expected = cells[0];
                let body = request(&list, model, cells[col], mode);
                let result = service
                    .post("/chat/completions", &body, &cancel)
                    .map_err(|e| format!("{lang}, строка {row}, запрос не выполнен: {e}"))?;
                let matched = correct(&result, expected, mode);
                if !matched {
                    eprintln!("{lang}, {order} порядок, строка {row}, ожидалось {expected}");
                }
                let score = if expected == "none" {
                    &mut other
                } else {
                    &mut docs
                };
                score.record(matched);
            }
        }
        list.reverse();
    }
    let documents = docs.report("Запросы по документам");
    let negatives = other.report("Посторонние вопросы");
    Ok(documents && negatives)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn distinct_questions_for_every_skill_and_language_in_both_sets() {
        let mut questions = BTreeSet::new();
        check_cases(CASES, 3, &mut questions);
        check_cases(EXTRA, 2, &mut questions);
    }

    fn check_cases(cases: &'static str, each: usize, questions: &mut BTreeSet<&'static str>) {
        let skills = skills().unwrap();
        let mut counts = BTreeMap::new();
        for line in cases.lines() {
            let cells: Vec<_> = line.split('\t').collect();
            assert_eq!(cells.len(), 3);
            *counts.entry(cells[0]).or_insert(0) += 1;
            for question in &cells[1..] {
                assert!(!question.trim().is_empty() && !question.contains("rustoffice-"));
                assert!(questions.insert(*question));
            }
        }
        for (name, _) in entries(&skills).unwrap() {
            assert_eq!(counts.remove(name), Some(each), "{name}");
        }
        assert_eq!(counts, BTreeMap::from([("none", each)]));
    }
}
