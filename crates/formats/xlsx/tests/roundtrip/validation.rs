use ro_calc::{Cell, CellKey, Range, Value};
use ro_i18n::Language;
use ro_sheets::{Comparison, Criterion, Quantity, Severity, Validation, list_source};

use crate::support::{Parts, open, original, part};

const RU: Language = Language::Russian;

fn area(text: &str) -> Vec<Range> {
    vec![Range::parse(text).unwrap()]
}

/// Лист со списком в основной записи и в расширении Excel 2010.
fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.first.push_str(
        "<dataValidations count=\"1\" xWindow=\"5\"><dataValidation type=\"whole\" imeMode=\"off\" allowBlank=\"1\" showErrorMessage=\"1\" error=\"Строка_x000a_вторая\" sqref=\"A2:A4\"><formula1>1</formula1><formula2>10</formula2></dataValidation></dataValidations>\
         <extLst><ext uri=\"{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\"><x14:dataValidations count=\"1\" xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\"><x14:dataValidation type=\"list\" showErrorMessage=\"1\"><x14:formula1><xm:f>Итоги!$A$1:$B$1</xm:f></x14:formula1><xm:sqref>C1:C3</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst>",
    );
    parts
}

#[test]
fn file_validations_limit_input() {
    let opened = open(parts());
    let model = opened.session.model();
    let sheet = model.first_sheet().unwrap();
    let known = model.validations(sheet);
    assert_eq!(known.len(), 2);
    assert_eq!(known[0].alert.text, "Строка\nвторая");
    assert_eq!(known[0].ime_mode.as_deref(), Some("off"));
    let refuses = |row, column, text: &str| {
        let key = CellKey::new(sheet, Cell::new(row, column));
        let typed = model.enter(key, text, RU).unwrap();
        model.refuses(key, &typed, RU).is_some()
    };
    assert!(!refuses(1, 0, "10"));
    assert!(!refuses(1, 0, "=2+3"));
    assert!(refuses(1, 0, "11"));
    assert!(refuses(1, 0, "2,5"));
    assert!(refuses(1, 0, "да"));
    // Список из ячеек не различает регистр.
    assert!(!refuses(0, 2, "итог"));
    assert!(refuses(0, 2, "другое"));
    let choices = model.choices(CellKey::new(sheet, Cell::new(0, 2)), RU);
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[1].value, Value::Number(37.5));
}

#[test]
fn every_kind_survives_saving() {
    let mut opened = open(parts());
    let sheet = opened.session.model().first_sheet().unwrap();
    let kinds = [
        ("D1:D3", Criterion::Any),
        (
            "E1",
            Criterion::List {
                source: list_source("Да; \"Нет\"", RU).unwrap(),
                has_arrow: false,
            },
        ),
        (
            "F2:F9",
            Criterion::Formula("COUNTIF($F$2:$F$9,F2)=1".into()),
        ),
        (
            "G1",
            Criterion::Limits {
                quantity: Quantity::Length,
                comparison: Comparison::LessOrEqual,
                first: "5".into(),
                second: None,
            },
        ),
        // Вырезает середину правила из файла и правило из расширения.
        ("A3:C3", Criterion::Any),
    ];
    for (place, criterion) in kinds {
        let mut own = Validation::new(area(place), criterion);
        own.prompt.text = "a \"<b>\"\nc".into();
        own.severity = Severity::Warning;
        let edit = opened.session.model().set_validation(sheet, own).unwrap();
        opened.session.commit(edit).unwrap();
    }
    let (package, saved) = opened.save();
    let id = saved.session.model().first_sheet().unwrap();
    let actual = saved.session.model().validations(id);
    let expected = opened.session.model().validations(sheet);
    assert_eq!(actual.len(), expected.len());
    assert!(expected.iter().all(|own| actual.contains(own)));
    let name = "xl/worksheets/sheet1.xml";
    assert!(part(&package, name).contains("xWindow=\"5\""));
    // Без правок лист возвращается к исходному виду.
    while opened.session.undo() {}
    let (package, _) = opened.save();
    assert_eq!(part(&package, name), original(&opened, name));
}
