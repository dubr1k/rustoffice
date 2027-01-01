//! Внешние функции не должны запускать код или выдавать кэш за свежий ответ.
use ro_calc::{
    Book, CalculationState, Cell, CellKey, Formula, FormulaKind, Value, ValueSource, catalog,
};
use ro_i18n::Language;

const EXTERNAL: &[(&str, usize, usize)] = &[
    ("CALL", 1, 255),
    ("REGISTER.ID", 2, 3),
    ("RTD", 3, 255),
    ("CUBEKPIMEMBER", 3, 4),
    ("CUBEMEMBER", 2, 3),
    ("CUBEMEMBERPROPERTY", 3, 3),
    ("CUBERANKEDMEMBER", 3, 4),
    ("CUBESET", 2, 5),
    ("CUBESETCOUNT", 1, 1),
    ("CUBEVALUE", 1, 255),
    ("DETECTLANGUAGE", 1, 1),
    ("IMAGE", 1, 5),
    ("STOCKHISTORY", 2, 255),
    ("TRANSLATE", 1, 3),
    ("WEBSERVICE", 1, 1),
];

fn call(name: &str, count: usize) -> String {
    format!("={name}({})", vec!["A1"; count].join(","))
}

#[test]
fn check_external_signatures_at_entry() {
    for &(name, min, max) in EXTERNAL {
        for count in [min - 1, min, max, max + 1] {
            let formula = call(name, count);
            let parsed = Formula::parse(
                &formula,
                Language::English,
                FormulaKind::Dynamic,
                Cell::new(0, 1),
            );
            assert_eq!(parsed.is_ok(), (min..=max).contains(&count), "{formula}");
        }
    }
}

#[test]
fn a_saved_result_never_confirms_an_external_call() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").unwrap();
    let key = |col| CellKey::new(sheet, Cell::new(0, col));
    let input = key(0);
    let output = key(1);
    let dependent = key(2);
    book.enter_formula(dependent, "=B1+1").unwrap();
    let old = Value::Number(99.);
    for &(name, min, _) in EXTERNAL {
        let entry = catalog::find(name).unwrap();
        let expression = call(name, min);
        let parsed = Formula::parse(
            &expression,
            Language::English,
            FormulaKind::Dynamic,
            output.cell,
        )
        .unwrap();
        assert!(parsed.for_file().starts_with(entry.file_name));
        let ru = parsed.display(Language::Russian);
        assert!(ru.contains(entry.russian));
        let loaded =
            Formula::parse(&ru, Language::Russian, FormulaKind::Dynamic, output.cell).unwrap();
        assert_eq!(loaded.for_file(), parsed.for_file());
        book.load_formula(output, loaded.into(), Some(old.clone()))
            .unwrap();
        book.calculate_all();
        for n in [1., 2.] {
            book.set_value(input, Value::Number(n)).unwrap();
            let report = book.recalculate();
            assert!(report.unsupported.contains(&output), "{name}");
            let cell = book.view(output);
            assert_eq!(cell.state, CalculationState::Unsupported(name.into()));
            assert_eq!(cell.source, ValueSource::Cached);
            assert_eq!(cell.value, old);
            assert_eq!(
                book.view(dependent).state,
                CalculationState::Stale,
                "{name}"
            );
        }
    }
}

#[test]
fn webservice_uses_only_explicit_responses_and_recomputes_dependents() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").unwrap();
    let key = |col| CellKey::new(sheet, Cell::new(0, col));
    let url = "https://example.invalid/a";
    book.set_value(key(0), Value::text(url)).unwrap();
    book.enter_formula(key(1), "=WEBSERVICE(A1)").unwrap();
    book.enter_formula(key(2), r#"=FILTERXML(B1,"/root/n")+1"#)
        .unwrap();
    book.calculate_all();
    let unavailable = CalculationState::Unsupported("WEBSERVICE".into());
    assert_eq!(book.view(key(1)).state, unavailable);
    for n in [12, 45] {
        let reply = format!("<root><n>{n}</n></root>");
        book.set_web_response(url, Some(&reply)).unwrap();
        assert_eq!(book.view(key(1)).value, Value::text(&reply));
        assert_eq!(book.view(key(2)).value, Value::Number(f64::from(n + 1)));
        assert_eq!(book.view(key(2)).state, CalculationState::Current);
    }
    for path in [
        "file:///tmp/test",
        "https://example.invalid/b",
        "https://example.invalid/a?x",
    ] {
        book.set_value(key(0), Value::text(path)).unwrap();
        book.recalculate();
        assert_eq!(book.view(key(1)).state, unavailable);
        assert_ne!(book.view(key(2)).state, CalculationState::Current);
    }
    book.set_value(key(0), Value::text(url)).unwrap();
    book.recalculate();
    assert_eq!(book.view(key(2)).value, Value::Number(46.));
    assert!(
        book.set_web_response(url, Some(&"🙂".repeat(16384)))
            .is_err()
    );
    assert!(
        book.set_web_response("file:///tmp/test", Some("data"))
            .is_err()
    );
    book.set_web_response(url, None).unwrap();
    assert_eq!(book.view(key(1)).state, unavailable);
    assert_ne!(book.view(key(2)).state, CalculationState::Current);
}
