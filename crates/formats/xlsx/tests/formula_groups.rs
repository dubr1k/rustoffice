//! Сценарии пересчёта по группам. Сверка в Excel для Mac описана в docs/excel-formulas.md.

use std::collections::BTreeSet;

use ro_calc::{Book, Cell, CellKey, Environment, ErrorKind, Value, ValueSource};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_xlsx::XlsxFile;

const CASES: &str = include_str!("../../../calc/catalog/scenarios.tsv");

fn expected(text: &str) -> Value {
    match text {
        "#VALUE!" => Value::Error(ErrorKind::Value),
        "#NUM!" => Value::Error(ErrorKind::Num),
        "#REF!" => Value::Error(ErrorKind::Ref),
        "#DIV/0!" => Value::Error(ErrorKind::Div0),
        _ => match text.strip_prefix("text:") {
            Some(value) => Value::text(value),
            None => Value::Number(text.parse().unwrap()),
        },
    }
}

fn check(book: &Book, key: CellKey, en: &str, ru: &str, value: &str, case: &str) {
    let cell = book.view(key);
    let formula = cell.formula.unwrap();
    assert_eq!(formula.display(Language::English), en, "{case}");
    assert_eq!(formula.display(Language::Russian), ru, "{case}");
    assert_eq!(cell.source, ValueSource::Computed, "{case}");
    assert_eq!(cell.value, expected(value), "{case}");
}

#[test]
fn localized_groups_recalculate_and_reopen() {
    let mut seen = BTreeSet::new();
    for row in CASES.lines().skip(1) {
        let [group, case, en, ru, start, before, change, after]: [&str; 8] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        assert!(seen.insert((group, case)), "{row}");
        for (language, text) in [(Language::English, en), (Language::Russian, ru)] {
            let env = Environment {
                language,
                ..Environment::default()
            };
            let (file, mut model) = XlsxFile::blank(env.clone()).unwrap();
            let sheet = model.first_sheet().unwrap();
            let key = |addr| CellKey::new(sheet, Cell::parse(addr).unwrap());
            let book = &mut model.book;
            book.set_value(key("B1"), Value::Number(12.0)).unwrap();
            book.set_value(key("B2"), Value::Number(24.0)).unwrap();
            match start {
                "blank" => (),
                "x" => book.set_value(key("A1"), Value::text("x")).unwrap(),
                _ => book.set_value(key("A1"), expected(start)).unwrap(),
            }
            book.enter_formula(key("C1"), text).unwrap();
            book.calculate_all();
            check(book, key("C1"), en, ru, before, row);
            book.set_value(key("A1"), expected(change)).unwrap();
            let done = book.recalculate();
            assert!(done.evaluated.contains(&key("C1")), "{row}");
            check(book, key("C1"), en, ru, after, row);

            let bytes = file.write(&model).unwrap();
            let (_, mut saved) = XlsxFile::open(bytes, Limits::default(), env).unwrap();
            let result = CellKey::new(saved.first_sheet().unwrap(), Cell::new(0, 2));
            saved.book.calculate_all();
            check(&saved.book, result, en, ru, after, row);
        }
    }
    for group in [
        "lookup",
        "conditional",
        "date",
        "errors",
        "combinatorics",
        "text",
        "spread",
        "regression",
        "nested",
    ] {
        for case in ["blank", "type", "bounds", "change"] {
            assert!(seen.contains(&(group, case)), "{group}/{case}");
        }
    }
}

#[test]
fn explicit_web_input_is_not_a_live_source_after_reopening() {
    use ro_calc::CalculationState;
    let (file, mut model) = XlsxFile::blank(Default::default()).unwrap();
    let sheet = model.first_sheet().unwrap();
    let key = |col| CellKey::new(sheet, Cell::new(0, col));
    let url = "https://example.invalid/rates";
    model.book.set_value(key(0), Value::text(url)).unwrap();
    model.book.enter_formula(key(1), "=WEBSERVICE(A1)").unwrap();
    model.book.set_web_response(url, Some("Курс 42")).unwrap();
    assert_eq!(model.book.view(key(1)).source, ValueSource::Computed);
    let bytes = file.write(&model).unwrap();
    let (_, mut reopened) = XlsxFile::open(bytes, Limits::default(), Default::default()).unwrap();
    let key = CellKey::new(reopened.first_sheet().unwrap(), Cell::new(0, 1));
    reopened.book.calculate_all();
    let cell = reopened.book.view(key);
    assert_eq!(cell.formula.unwrap().for_file(), "_xlfn.WEBSERVICE(A1)");
    assert_eq!(
        cell.state,
        CalculationState::Unsupported("WEBSERVICE".into())
    );
    assert_eq!(cell.source, ValueSource::Cached);
    assert_eq!(cell.value, Value::text("Курс 42"));
}
