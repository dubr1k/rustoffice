//! XLS хранит имена «Пакета анализа» в записях EXTERNNAME.
//! Заведомо неверный кэш позволяет отличить чтение от вычисления.

use std::sync::Arc;

use ro_calc::{Cell, CellKey, Environment, Formula, FormulaKind, Value, ValueSource};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_ledger::{Entry, Ledger, Look, Sheet};

const CASES: [(&str, &str, &str); 3] = [
    ("EDATE", "ДАТАМЕС", "(45292,A1)"),
    ("EOMONTH", "КОНМЕСЯЦА", "(45292,A1)"),
    ("DEC2HEX", "ДЕС.В.ШЕСТН", "(A1+14)"),
];

fn fixture() -> Ledger {
    let mut sheet = Sheet {
        name: "Data".into(),
        ..Sheet::default()
    };
    sheet.cells.insert(
        Cell::new(0, 0),
        Entry {
            value: Value::Number(1.0),
            ..Entry::default()
        },
    );
    for (row, (name, _, args)) in CASES.into_iter().enumerate() {
        let cell = Cell::new(row as u32, 1);
        let text = format!("{name}{args}");
        let formula = Formula::parse(&text, Language::English, FormulaKind::Legacy, cell).unwrap();
        sheet.cells.insert(
            cell,
            Entry {
                formula: Some(Arc::new(formula)),
                value: Value::Number(-999.0),
                ..Entry::default()
            },
        );
    }
    Ledger {
        sheets: vec![sheet],
        looks: vec![Look::default()],
        ..Ledger::default()
    }
}

#[test]
fn localized_xls_names_resolve_to_the_same_calculations() {
    let limits = Limits::default();
    for language in [Language::Russian, Language::English] {
        let (bytes, notes) = ro_xls::write(&fixture(), None, language, &limits).unwrap();
        assert_eq!(notes.len(), language.pick(1, 0), "{notes:?}");
        let root = ro_compound::open(&bytes, &limits).unwrap();
        let stream = root.stream("Workbook").unwrap();
        let ledger = ro_xls::read(&root, &[]).unwrap().ledger;
        for (row, (en, ru, args)) in CASES.into_iter().enumerate() {
            let wide: Vec<_> = ru.encode_utf16().flat_map(u16::to_le_bytes).collect();
            for (name, target) in [
                (wide.as_slice(), Language::Russian),
                (en.as_bytes(), Language::English),
            ] {
                assert_eq!(
                    stream.windows(name.len()).any(|part| part == name),
                    target == language,
                    "{en} {language:?}"
                );
            }
            let entry = &ledger.sheets[0].cells[&Cell::new(row as u32, 1)];
            assert_eq!(
                entry.formula.as_ref().unwrap().source,
                format!("{en}{args}")
            );
            assert_eq!(entry.value, Value::Number(-999.0));
        }

        let env = Environment {
            language,
            ..Environment::default()
        };
        let (_, mut model) = ro_ledger::open(&ledger, &limits, env).unwrap();
        let sheet = model.first_sheet().unwrap();
        let book = &mut model.book;
        book.calculate_all();
        for (month, february_or_march, end, hex) in
            [(1, 45323.0, 45351.0, "F"), (2, 45352.0, 45382.0, "10")]
        {
            if month == 2 {
                book.set_value(CellKey::new(sheet, Cell::new(0, 0)), Value::Number(2.0))
                    .unwrap();
                book.recalculate();
            }
            for (row, value) in [
                Value::Number(february_or_march),
                Value::Number(end),
                Value::text(hex),
            ]
            .into_iter()
            .enumerate()
            {
                let view = book.view(CellKey::new(sheet, Cell::new(row as u32, 1)));
                assert_eq!(view.source, ValueSource::Computed);
                assert_eq!(view.value, value, "{language:?} B{} month={month}", row + 1);
            }
        }
    }
}
