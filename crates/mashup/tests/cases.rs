//! Табличные проверки языка M.
//!
//! Строка `выражение => ожидание` сравнивает значение с записью
//! `Expression.Constant`. `!` в ожидании означает ошибку с таким текстом.

use ro_i18n::Language;
use ro_mashup::{Closed, Document, Value};

fn evaluate(text: &str) -> Result<Value, ro_mashup::Failure> {
    let mut document = Document::new(Language::English);
    document.add("Test", text);
    document.evaluate("Test", &Closed, &|| false)
}

fn constant(text: &str) -> String {
    match evaluate(&format!("Expression.Constant({text})")) {
        Ok(Value::Text(text)) => text.to_string(),
        Ok(other) => format!("{other:?}"),
        Err(failure) => format!("!{}", failure.fault.message(Language::English)),
    }
}

#[test]
fn expressions_give_expected_values() {
    let mut failures = Vec::new();
    let mut count = 0;
    for (number, line) in include_str!("cases.m").lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let (text, expected) = line.split_once(" => ").unwrap_or((line, "true"));
        // Функции внутри примера тоже содержат стрелку: граница — последняя.
        let (text, expected) = line.rsplit_once(" => ").unwrap_or((text, expected));
        count += 1;
        let found = constant(text);
        let fits = match expected.strip_prefix('!') {
            Some(part) => found.starts_with('!') && found.contains(part),
            None => found == expected,
        };
        if !fits {
            failures.push(format!(
                "{}: {text}\n   ждали {expected}\n   вышло {found}",
                number + 1
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    assert!(count > 200, "проверок {count}");
}
