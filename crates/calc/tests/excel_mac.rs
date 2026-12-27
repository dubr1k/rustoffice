//! Семь книг из сверки с Excel 16.118.1 для Mac, 27 декабря 2026 года.
//! Восстанавливаем входы и зависимости. Сохранённые результаты RustOffice
//! не участвуют ни в расчёте, ни в выборе ожидаемого значения.

use ro_calc::{Book, CalculationState, Cell, CellKey, TextPlatform, Value, ValueSource};
use ro_i18n::Language;

const RESULTS: &str = include_str!("../../../docs/compatibility-results/2026-12-27-excel-mac.tsv");
const BOOKS: [(&str, u32); 7] = [
    ("p1", 3866),
    ("p2", 866),
    ("p3", 1148),
    ("p4", 392),
    ("p5", 306),
    ("p6", 276),
    ("p7", 152),
];

fn matches_excel(value: &Value, kind: &str, text: &str) -> bool {
    match (value, kind) {
        (Value::Number(actual), "n") => {
            let expected: f64 = text.parse().expect("число из Excel");
            assert!(expected.is_finite(), "некорректный эталон {text}");
            let tolerance = 1e-10_f64.max(1e-14 * actual.abs().max(expected.abs()));
            actual.is_finite() && (actual - expected).abs() <= tolerance
        }
        (Value::Text(actual), "str") => actual.as_ref() == text,
        (Value::Bool(true), "b") => text == "1",
        (Value::Bool(false), "b") => text == "0",
        (Value::Error(error), "e") => error.code() == text,
        _ => false,
    }
}

#[test]
fn recalculation_matches_excel_for_mac() {
    let mut lines = RESULTS.lines();
    assert_eq!(
        lines.next(),
        Some(
            "set\trow\tcolumn_A\tformula_C\trust_type\trust_result\texcel_type\texcel_result\tstatus"
        )
    );
    let mut checked = 0;
    let mut exact = 0;
    for (name, count) in BOOKS {
        let mut book = Book::new();
        let sheet = book.add_sheet("Sheet1").unwrap();
        book.environment.language = Language::English;
        let mut checks = Vec::new();
        for row in 1..=count {
            let line = lines
                .next()
                .unwrap_or_else(|| panic!("нет строки {name}!C{row}"));
            let fields: Vec<_> = line.split('\t').collect();
            let [set, number, input, formula, _, _, kind, text, status]: [&str; 9] = fields
                .try_into()
                .unwrap_or_else(|_| panic!("строка {name}!C{row}: {line}"));
            assert_eq!(set, name);
            assert_eq!(number.parse::<u32>().unwrap(), row, "{name}");
            let key = |column| CellKey::new(sheet, Cell::new(row - 1, column));
            if input != "blank" {
                let value = match input {
                    "x" => Value::text("x"),
                    _ => Value::Number(input.parse().expect("число в A")),
                };
                book.set_value(key(0), value).unwrap();
            }
            // В TSV кавычки формул экранированы. Пробелы в результатах значимы.
            let formula = formula.strip_prefix("fx ").unwrap().replace("\\\"", "\"");
            book.enter_formula(key(2), &formula)
                .unwrap_or_else(|error| panic!("{name}!C{row} {formula}: {error}"));
            checks.push((row, key(2), formula, kind, text, status));
        }

        book.environment.language = Language::Russian;
        book.environment.platform = TextPlatform::Mac;
        book.calculate_all();
        for (row, key, formula, kind, text, status) in checks {
            let view = book.view(key);
            assert_eq!(view.source, ValueSource::Computed, "{name}!C{row}");
            assert_eq!(view.state, CalculationState::Current, "{name}!C{row}");
            let matches = matches_excel(&view.value, kind, text);
            // У этих двух коэффициентов Excel округлил результат с ошибкой.
            let integer = match (name, row, formula.as_str()) {
                ("p1", 2049, "=MULTINOMIAL(127,2)") => Some(128 * 129 / 2),
                ("p1", 2069, "=MULTINOMIAL(127,3)") => Some(128 * 129 * 130 / 6),
                _ => None,
            };
            if let Some(expected) = integer {
                assert_eq!((status, kind), ("difference", "n"));
                assert_eq!(view.value, Value::Number(f64::from(expected)), "{formula}");
                assert!(!matches, "{formula}");
                exact += 1;
            } else {
                assert_eq!(status, "ok", "{name}!C{row}");
                assert!(
                    matches,
                    "{name}!C{row} {formula}: {:?}, Excel {kind} {text:?}",
                    view.value
                );
            }
            checked += 1;
        }
    }
    assert!(lines.next().is_none(), "лишние строки в эталоне");
    assert_eq!((checked, exact), (7006, 2));
}
