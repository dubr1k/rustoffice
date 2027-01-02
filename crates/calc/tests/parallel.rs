//! Пересчёт в нескольких потоках даёт те же значения и тот же порядок.

use ro_calc::{Book, Cell, CellKey, SheetId, Value};

const ROWS: u32 = 400;

fn key(sheet: SheetId, row: u32, column: u32) -> CellKey {
    CellKey::new(sheet, Cell::new(row, column))
}

/// Три уровня тяжёлых формул: вместе они считаются дольше порога.
#[test]
fn heavy_levels_keep_their_answers() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").expect("лист");
    for row in 0..ROWS {
        let value = Value::Number(f64::from(row * 7 % 101));
        book.set_value(key(sheet, row, 0), value).expect("ячейка");
        for (column, text) in [
            (
                1,
                format!("=SUMPRODUCT(($A$1:$A$400<=A{0})*($A$1:$A$400))", row + 1),
            ),
            (2, format!("=SUMPRODUCT(--($B$1:$B$400<B{}))", row + 1)),
            (3, format!("=INDIRECT(\"C\"&{})+RAND()*0", ROWS - row)),
            (4, format!("=SUM($D$1:$D${})", row + 1)),
        ] {
            book.enter_formula(key(sheet, row, column), &text)
                .expect("формула");
        }
    }
    let first = book.calculate_all();
    let (mut ranks, mut total) = (Vec::new(), 0.0);
    let source: Vec<f64> = (0..ROWS).map(|row| f64::from(row * 7 % 101)).collect();
    let sums: Vec<f64> = source
        .iter()
        .map(|own| source.iter().filter(|other| *other <= own).sum())
        .collect();
    for own in &sums {
        ranks.push(sums.iter().filter(|other| *other < own).count() as f64);
    }
    for row in 0..ROWS as usize {
        let at = |column| key(sheet, row as u32, column);
        assert_eq!(book.value(at(1)), Value::Number(sums[row]), "B{row}");
        assert_eq!(book.value(at(2)), Value::Number(ranks[row]), "C{row}");
        total += ranks[ROWS as usize - 1 - row];
        assert_eq!(book.value(at(4)), Value::Number(total), "E{row}");
    }
    assert_eq!(book.calculate_all().evaluated, first.evaluated);
}

/// Разлив меняет ячейки, которые формулы того же уровня уже прочитали.
#[test]
fn spills_reach_formulas_of_the_same_level() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").expect("лист");
    for row in 0..ROWS {
        let value = Value::Number(f64::from(row % 13));
        book.set_value(key(sheet, row, 0), value).expect("ячейка");
        let text = format!("=SUMPRODUCT(($A$1:$A$400=A{})*1)+SUM($H$1:$H$400)", row + 1);
        book.enter_formula(key(sheet, row, 2), &text)
            .expect("формула");
    }
    book.enter_formula(key(sheet, 0, 7), "=SEQUENCE(20)")
        .expect("формула");
    let _ = book.calculate_all();
    for row in 0..ROWS {
        let count = (0..ROWS).filter(|other| other % 13 == row % 13).count();
        let wanted = Value::Number(count as f64 + 210.0);
        assert_eq!(book.value(key(sheet, row, 2)), wanted, "C{row}");
    }
}
