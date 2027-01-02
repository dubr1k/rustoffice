//! Табличные проверки DAX на модели продаж.
//!
//! Строка `формула => ожидание`. Таблица записывается строками через `;`, а
//! ячейки через `|`. `!` в ожидании означает ошибку с таким текстом.

mod support;

use ro_i18n::Language;
use ro_model::Scalar;

fn shown(value: &Scalar) -> String {
    match value {
        Scalar::Blank => "blank".to_owned(),
        Scalar::Number(number) => {
            let rounded = (number * 1e9).round() / 1e9;
            rounded.to_string()
        }
        Scalar::Text(text) => text.to_string(),
        Scalar::Logical(value) => value.to_string(),
        Scalar::Date(serial) => {
            let date = ro_calc::datetime::from_serial(*serial).expect("дата");
            format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
        }
    }
}

#[test]
fn formulas_give_expected_values() {
    let data = support::load(&support::model()).expect("модель");
    let mut failures = Vec::new();
    let mut count = 0;
    for (number, line) in include_str!("cases.dax").lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let (text, expected) = line.rsplit_once(" => ").expect("ожидание");
        count += 1;
        let found = match data.query(text, &|| false) {
            Ok(answer) => answer
                .rows
                .iter()
                .map(|row| row.iter().map(shown).collect::<Vec<_>>().join("|"))
                .collect::<Vec<_>>()
                .join(";"),
            Err(fault) => format!("!{}", fault.message(Language::English)),
        };
        let fits = match expected.strip_prefix('!') {
            Some(part) => found.starts_with('!') && found.contains(part),
            None => found == expected || (expected == "empty" && found.is_empty()),
        };
        if !fits {
            failures.push(format!(
                "{}: {text}\n   ждали {expected}\n   вышло {found}",
                number + 1
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    assert!(count > 150, "проверок {count}");
}
