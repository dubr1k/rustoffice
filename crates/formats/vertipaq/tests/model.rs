//! Модель, которую записал сам Excel.
//!
//! Таблица `TheTable` построена запросом Power Query. В строке `k` от 1 до 500:
//! `A = k`, `N = k · 3`, но пусто на каждой седьмой, `C = k / 100`, но пусто на
//! каждой пятой, `S = "s" & k mod 40`, но пусто на каждой одиннадцатой,
//! `K = k · 2`.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_vertipaq::{Fault, Kind, PowerPivot, Value};

const DATA: &[u8] = include_bytes!("data/nulls.data");

fn open(data: &[u8]) -> Result<PowerPivot, Fault> {
    PowerPivot::open(data.into(), Limits::default())
}

#[test]
fn a_model_written_by_excel_is_read_exactly() {
    let own = open(DATA).expect("модель");
    assert_eq!(own.tables.len(), 1);
    let table = &own.tables[0];
    assert_eq!(table.name, "TheTable");
    let names: Vec<(&str, Kind)> = table
        .columns
        .iter()
        .map(|own| (&*own.name, own.kind))
        .collect();
    assert_eq!(
        names[1..],
        [
            ("A", Kind::Whole),
            ("N", Kind::Whole),
            ("C", Kind::Currency),
            ("S", Kind::Text),
            ("K", Kind::Whole)
        ]
    );
    let columns = own.read("TheTable").expect("данные");
    assert_eq!(columns[0].len(), 500);
    let mut seen = [false; 501];
    for (row, own) in columns[1].iter().enumerate() {
        let Value::Number(key) = *own else {
            panic!("{own:?}");
        };
        let number = key as usize;
        assert!(!std::mem::replace(&mut seen[number], true));
        let given = |step: usize, value: Value| match number.is_multiple_of(step) {
            true => Value::Blank,
            false => value,
        };
        assert_eq!(columns[2][row], given(7, Value::Number(key * 3.0)), "{key}");
        assert_eq!(
            columns[3][row],
            given(5, Value::Number(key / 100.0)),
            "{key}"
        );
        let text = format!("s{}", number % 40);
        assert_eq!(
            columns[4][row],
            given(11, Value::Text(text.into())),
            "{key}"
        );
        assert_eq!(columns[5][row], Value::Number(key * 2.0));
    }
    assert_eq!(own.read("Nope"), Err(Fault::Unknown("Nope".to_owned())));
}

#[test]
fn damaged_models_are_refused_without_a_panic() {
    assert!(open(b"").is_err());
    assert!(open(&[0; 5_000]).is_err());
    // Простой генератор: прогон повторяется с теми же повреждениями.
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) as usize % limit
    };
    let mut read = 0;
    for round in 0..300 {
        let mut data = DATA.to_vec();
        if round % 3 == 0 {
            data.truncate(next(DATA.len()));
        }
        for _ in 0..=round % 9 {
            if data.is_empty() {
                break;
            }
            let at = next(data.len());
            data[at] = next(256) as u8;
        }
        if let Ok(own) = open(&data) {
            for table in &own.tables {
                read += usize::from(own.read(&table.name).is_ok());
            }
        }
    }
    // Часть повреждений приходится на пустое место и ничего не портит.
    assert!(read > 0);
}

/// Образец Microsoft «Supplier Quality Analysis» в проект не входит: его
/// лицензия распространения не разрешает. Путь к части `item.data` задаёт
/// `RUSTOFFICE_TEST_POWER_PIVOT`.
#[test]
#[ignore = "нужен образец Microsoft"]
fn the_microsoft_sample_has_relations_measures_and_kpis() {
    let path = std::env::var("RUSTOFFICE_TEST_POWER_PIVOT").expect("путь к образцу");
    let data: Arc<[u8]> = std::fs::read(path).expect("файл").into();
    let own = PowerPivot::open(data, Limits::default()).expect("модель");
    assert_eq!(
        (own.tables.len(), own.relations.len(), own.measures.len()),
        (8, 7, 11)
    );
    assert_eq!(own.kpis.len(), 2);
    assert!(own.relations.iter().all(|own| own.is_active));
    let metrics = own.tables.iter().find(|own| own.name == "Metrics");
    let metrics = metrics.expect("таблица");
    let at = metrics
        .columns
        .iter()
        .position(|own| own.name == "Defect Qty");
    let values = &own.read("Metrics").expect("данные")[at.expect("столбец")];
    let total: f64 = values
        .iter()
        .map(|own| match own {
            Value::Number(number) => *number,
            _ => 0.0,
        })
        .sum();
    assert_eq!((values.len(), total), (6_145, 56_010_955.0));
}
