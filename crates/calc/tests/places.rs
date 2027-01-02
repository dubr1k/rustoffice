//! Поиск по указателю столбца даёт те же ответы, что полный просмотр.

use std::sync::Arc;

use ro_calc::{Book, Cell, CellKey, SheetId, Value};

const ROWS: u32 = 700;

fn key(sheet: SheetId, row: u32, column: u32) -> CellKey {
    CellKey::new(sheet, Cell::new(row, column))
}

/// Столбцы A и B с повторами: числа, такой же текст, разный регистр, ошибки,
/// пустые ячейки. В C суммы.
fn book() -> (Book, SheetId) {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").expect("лист");
    for row in 0..ROWS {
        let value = match row % 11 {
            0 => Value::Number(f64::from(row % 40)),
            1 => Value::text((row % 40).to_string()),
            2 => Value::text(["Omsk", "OMSK", "omsk", "Тверь", "ёж", "ЁЖ"][row as usize % 6]),
            3 => Value::Bool(row % 2 == 0),
            4 => Value::text("ΑΣ"),
            5 => Value::Number(0.1 + 0.2),
            6 => Value::text("что?"),
            7 if row % 3 == 0 => Value::Error(ro_calc::ErrorKind::Na),
            7 => continue,
            8 => Value::text("1,000"),
            9 => Value::text(""),
            _ => Value::Number(-0.0),
        };
        let date = Value::Number(f64::from(43_556 + row % 3));
        for (column, value) in [value, date, Value::Number(f64::from(row))]
            .into_iter()
            .enumerate()
        {
            book.set_value(key(sheet, row, column as u32), value)
                .expect("ячейка");
        }
    }
    (book, sheet)
}

const WANTED: [&str; 18] = [
    "5",
    "\"5\"",
    "\"omsk\"",
    "\"ОМСК\"",
    "\"Ёж\"",
    "TRUE",
    "\"TRUE\"",
    "0.3",
    "0",
    "\"ας\"",
    "\"что?\"",
    "\"=5\"",
    "\"#N/A\"",
    "1000",
    "\"om*\"",
    "\">5\"",
    "\"<>5\"",
    "\"\"",
];

#[test]
fn indexed_answers_match_a_full_scan() {
    let (mut book, sheet) = book();
    let mut places = Vec::new();
    for (row, wanted) in WANTED.iter().cycle().take(WANTED.len() * 4).enumerate() {
        let row = row as u32;
        let texts = [
            format!("=COUNTIF($A$1:$A$700,{wanted})"),
            format!("=SUMIF($A$1:$A$700,{wanted},$C$1:$C$700)"),
            format!("=SUMIFS(C:C,A:A,{wanted},B:B,43557)"),
            format!("=COUNTIFS($A$1:$A$700,{wanted},$B$1:$B$700,\">43556\")"),
            format!("=MATCH({wanted},$A$1:$A$700,0)"),
            format!("=VLOOKUP({wanted},$A$1:$C$700,3,FALSE)"),
            format!("=MATCH({wanted},A:A,0)"),
            format!("=XLOOKUP({wanted},$A$1:$A$700,$C$1:$C$700,-1)"),
            format!("=XMATCH({wanted},$A$1:$A$700)"),
        ];
        for (column, text) in (4..).zip(&texts) {
            let key = key(sheet, row, column);
            book.enter_formula(key, text).expect("формула");
            places.push((key, text.clone()));
        }
    }
    let _ = book.calculate_all();
    for (key, text) in places {
        // Вне пересчёта указателей нет: столбец просматривается целиком.
        let formula = Arc::clone(book.formula(key).expect("формула"));
        let scanned = book.calculate(&formula, key);
        assert_eq!(book.value(key), scanned, "{text}");
    }
}

/// Указатель не отдаёт прежние значения столбца, который считается сам.
#[test]
fn a_computed_column_is_searched_when_it_is_ready() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").expect("лист");
    book.set_value(key(sheet, 0, 0), Value::Number(1.0))
        .expect("ячейка");
    // Каждая строка зависит от того, сколько раз встретилось число выше.
    for row in 1..ROWS {
        let text = format!("=MOD(COUNTIF($A$1:$A${row},{})+{row},7)", row % 7);
        book.enter_formula(key(sheet, row, 0), &text)
            .expect("формула");
        let text = format!("=COUNTIF($A$1:$A$700,{})", row % 9);
        book.enter_formula(key(sheet, row, 1), &text)
            .expect("формула");
    }
    for start in [1.0, 4.0] {
        book.set_value(key(sheet, 0, 0), Value::Number(start))
            .expect("ячейка");
        let _ = book.recalculate();
        let mut column = vec![start];
        for row in 1..ROWS {
            let wanted = f64::from(row % 7);
            let count = column.iter().filter(|own| **own == wanted).count();
            column.push(((count + row as usize) % 7) as f64);
        }
        for row in 1..ROWS {
            let at = row as usize;
            assert_eq!(
                book.value(key(sheet, row, 0)),
                Value::Number(column[at]),
                "A{at}"
            );
            let wanted = f64::from(row % 9);
            let count = column.iter().filter(|own| **own == wanted).count();
            assert_eq!(
                book.value(key(sheet, row, 1)),
                Value::Number(count as f64),
                "B{at}"
            );
        }
    }
}

/// Длинный чужой лист не удлиняет столбцы, а свои области их не укорачивают.
#[test]
fn whole_columns_follow_the_named_sheets() {
    let mut book = Book::new();
    let long = book.add_sheet("Long").expect("лист");
    let short = book.add_sheet("Short").expect("лист");
    book.set_value(key(long, 39_999, 0), Value::Number(1.0))
        .expect("ячейка");
    for row in 0..50 {
        for column in 0..2 {
            let value = Value::Number(f64::from(row * 2 + column));
            book.set_value(key(short, row, column), value)
                .expect("ячейка");
        }
    }
    let formulas = [
        ("=MATCH(\"8485\",A:A&B:B,0)", 43.0),
        ("=ROWS(A:A&\"\")", 16_385.0),
        ("=ROWS(A:A&Long!A:A)", 40_000.0),
        ("=SUMPRODUCT((Long!A1:A40000=1)*(A1:A40000=\"\"))", 1.0),
        ("=SUM(IFERROR(A:A+Long!$A$1:$A$30000,0))", 2_450.0),
        ("=ROWS(INDIRECT(\"Long!A:A\")&A:A)", 40_000.0),
    ];
    for (row, (text, _)) in (0..).zip(formulas) {
        book.enter_formula(key(short, row, 5), text)
            .expect("формула");
    }
    let _ = book.calculate_all();
    for (row, (text, wanted)) in (0..).zip(formulas) {
        assert_eq!(
            book.value(key(short, row, 5)),
            Value::Number(wanted),
            "{text}"
        );
    }
}
