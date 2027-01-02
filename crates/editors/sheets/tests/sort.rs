//! Сортировка строк: порядок, формулы, форматы, отмена и отказы.

use ro_calc::{Cell, CellKey, Range, SheetId, Table, TableColumn, Value};
use ro_i18n::{Language, Localize};
use ro_sheets::{
    EditError, Selection, SheetsSession, SortArea, SortKey, StructureChange, StyleId, Workbook,
};

const EN: Language = Language::English;

struct Desk {
    session: SheetsSession,
    sheet: SheetId,
}

impl Desk {
    /// Лист «Данные», заполненный как с клавиатуры, начиная с A1.
    fn new(rows: &[&[&str]]) -> Self {
        let mut workbook = Workbook::with_sheet("Данные").unwrap();
        for bold in [true, false] {
            let mut format = workbook.formats[0].clone();
            (format.bold, format.italic) = (bold, !bold);
            workbook.formats.push(format);
        }
        let sheet = workbook.first_sheet().unwrap();
        let mut desk = Self {
            session: SheetsSession::new(workbook),
            sheet,
        };
        for (row, cells) in rows.iter().enumerate() {
            for (column, text) in cells.iter().enumerate() {
                desk.enter(&Cell::new(row as u32, column as u32).to_string(), text);
            }
        }
        desk
    }

    fn key(&self, cell: &str) -> CellKey {
        CellKey::new(self.sheet, Cell::parse(cell).unwrap())
    }

    fn enter(&mut self, cell: &str, text: &str) {
        let edit = self.session.model().enter(self.key(cell), text, EN);
        self.session.commit(edit.unwrap()).unwrap();
    }

    /// Правит книгу напрямую, как это делает чтение файла.
    fn change(&mut self, change: impl FnOnce(&mut Workbook)) {
        let mut workbook = self.session.model().clone();
        change(&mut workbook);
        self.session = SheetsSession::new(workbook);
    }

    fn sort(&mut self, range: &str, has_header: bool, keys: &str) -> Result<(), EditError> {
        let area = SortArea {
            range: Range::parse(range).unwrap(),
            has_header,
        };
        let edit = self
            .session
            .model()
            .sort(self.sheet, area, &sort_keys(keys))?;
        self.session.commit(edit)
    }

    fn refusal(&mut self, range: &str) -> String {
        let before = self.snapshot();
        let depth = self.session.undo_depth();
        let error = self.sort(range, false, "A").unwrap_err();
        assert_eq!(self.snapshot(), before);
        assert_eq!(self.session.undo_depth(), depth);
        error.localize(Language::Russian)
    }

    fn column(&self, range: &str) -> Vec<String> {
        let cells = Range::parse(range).unwrap().cells();
        cells
            .map(|cell| {
                let key = CellKey::new(self.sheet, cell);
                self.session.model().shown(key, EN).text
            })
            .collect()
    }

    fn formulas(&self, range: &str) -> Vec<String> {
        let cells = Range::parse(range).unwrap().cells();
        cells
            .map(|cell| {
                let key = CellKey::new(self.sheet, cell);
                self.session.model().edit_text(key, EN)
            })
            .collect()
    }

    /// Значение, формула и формат каждой ячейки.
    fn snapshot(&self) -> Vec<(String, Value, StyleId)> {
        let model = self.session.model();
        let cells = Range::parse("A1:H12").unwrap().cells();
        cells
            .map(|cell| {
                let key = CellKey::new(self.sheet, cell);
                (
                    model.edit_text(key, EN),
                    model.book.value(key),
                    model.style(key),
                )
            })
            .collect()
    }

    fn area(&mut self, selection: &str) -> Result<(String, bool), EditError> {
        let range = Range::parse(selection).unwrap();
        let selection = Selection {
            sheet: self.sheet,
            active: range.start,
            anchor: range.end,
        };
        let area = self.session.model().sort_area(&selection)?;
        Ok((area.range.to_string(), area.has_header))
    }
}

/// `B-` означает столбец B по убыванию.
fn sort_keys(text: &str) -> Vec<SortKey> {
    text.split_whitespace()
        .map(|key| SortKey {
            column: ro_calc::parse_column(key.trim_end_matches('-')).unwrap(),
            descending: key.ends_with('-'),
        })
        .collect()
}

#[test]
fn types_follow_the_order_of_excel() {
    let column = [
        "TRUE",
        "",
        "груша",
        "#N/A",
        "Ель",
        "10",
        "12/19/2026",
        "FALSE",
        "ёлка",
        "-2",
        "#DIV/0!",
        "'5",
        "Арбуз",
    ];
    let rows: Vec<Vec<&str>> = column.iter().map(|text| vec![*text]).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let mut desk = Desk::new(&rows);
    desk.sort("A1:A13", false, "A").unwrap();
    let up = [
        "-2",
        "10",
        "12/19/2026",
        "5",
        "Арбуз",
        "груша",
        "ёлка",
        "Ель",
        "FALSE",
        "TRUE",
        "#N/A",
        "#DIV/0!",
        "",
    ];
    assert_eq!(desk.column("A1:A13"), up);
    // Ошибки равны между собой и сохраняют порядок, пустая снова последняя.
    desk.sort("A1:A13", false, "A-").unwrap();
    let down = [
        "#N/A",
        "#DIV/0!",
        "TRUE",
        "FALSE",
        "Ель",
        "ёлка",
        "груша",
        "Арбуз",
        "5",
        "12/19/2026",
        "10",
        "-2",
        "",
    ];
    assert_eq!(desk.column("A1:A13"), down);
}

#[test]
fn several_keys_are_stable_and_headers_stay() {
    let mut desk = Desk::new(&[
        &["Город", "Сумма", "Номер"],
        &["Тверь", "5", "1"],
        &["казань", "7", "2"],
        &["Казань", "5", "3"],
        &["тверь", "5", "4"],
        &["Казань", "7", "5"],
    ]);
    desk.sort("A1:C6", true, "A").unwrap();
    // Регистр не различается, равные строки идут в прежнем порядке.
    assert_eq!(desk.column("C1:C6"), ["Номер", "2", "3", "5", "1", "4"]);
    desk.sort("A1:C6", true, "A- B").unwrap();
    assert_eq!(desk.column("C1:C6"), ["Номер", "1", "4", "3", "2", "5"]);
    let depth = desk.session.undo_depth();
    desk.sort("A1:C6", true, "A- B").unwrap();
    assert_eq!(desk.session.undo_depth(), depth, "порядок уже такой");
    assert_eq!(desk.sort("A1:B6", true, "C"), Err(EditError::SortColumn(2)));
}

#[test]
fn formulas_stay_with_their_row() {
    let mut desk = Desk::new(&[
        &["3", "10", "=A1*B1", "=SUM(A$1:A1)", "=$B$2"],
        &["1", "20", "=A2*B2", "=SUM(A$1:A2)", "=$B$2"],
        &["2", "30", "=Данные!A3*B3", "=SUM(A$1:A3)", "=$B$2"],
    ]);
    desk.enter("G1", "=C1");
    desk.enter("G2", "=SUM(C1:C3)");
    let before = desk.snapshot();
    desk.sort("A1:E3", false, "A").unwrap();
    assert_eq!(
        desk.formulas("A1:E3"),
        [
            "1",
            "20",
            "=A1*B1",
            "=SUM(A$1:A1)",
            "=$B$2",
            "2",
            "30",
            "=Данные!A2*B2",
            "=SUM(A$1:A2)",
            "=$B$2",
            "3",
            "10",
            "=A3*B3",
            "=SUM(A$1:A3)",
            "=$B$2",
        ]
    );
    assert_eq!(desk.column("C1:C3"), ["20", "60", "30"]);
    assert_eq!(desk.column("D1:D3"), ["1", "3", "6"]);
    // Абсолютная ссылка по-прежнему указывает на B2, где теперь другая строка.
    assert_eq!(desk.column("E1:E3"), ["30", "30", "30"]);
    // Ссылки извне остались на своих адресах и пересчитаны.
    assert_eq!(desk.formulas("G1:G2"), ["=C1", "=SUM(C1:C3)"]);
    assert_eq!(desk.column("G1:G2"), ["20", "110"]);
    let after = desk.snapshot();
    assert!(desk.session.undo());
    assert_eq!(desk.snapshot(), before);
    assert!(desk.session.model().structure().is_empty());
    assert!(desk.session.redo());
    assert_eq!(desk.snapshot(), after);
}

#[test]
fn formats_travel_with_their_cells() {
    let mut desk = Desk::new(&[&["3", "а"], &["1", "б"], &["2", "в"]]);
    let (bold, italic) = (StyleId(1), StyleId(2));
    desk.change(|book| {
        let layout = &mut book.layouts[0];
        layout.styles.insert(Cell::new(0, 0), bold);
        layout.styles.insert(Cell::new(0, 3), bold);
        // Вторая строка оформлена целиком, а её ячейка A2 отдельно.
        layout.row_styles.insert(1, italic);
        layout.styles.insert(Cell::new(1, 0), StyleId(0));
        layout.heights.insert(1, 40.0);
    });
    let before = (desk.snapshot(), desk.session.model().layouts.clone());
    desk.sort("A1:B3", false, "A").unwrap();
    let style = |desk: &Desk, cell: &str| desk.session.model().style(desk.key(cell));
    assert_eq!(style(&desk, "A3"), bold);
    assert_eq!(style(&desk, "A1"), StyleId(0));
    assert_eq!(style(&desk, "B1"), italic, "формат строки ушёл с ячейкой");
    assert_eq!(style(&desk, "B2"), StyleId(0), "чужой формат не достался");
    assert_eq!(style(&desk, "D1"), bold, "вне диапазона ничего не меняется");
    assert_eq!(desk.session.model().layouts[0].heights[&1], 40.0);
    let after = desk.snapshot();
    desk.session.undo();
    assert_eq!(
        (desk.snapshot(), desk.session.model().layouts.clone()),
        before
    );
    desk.session.redo();
    assert_eq!(desk.snapshot(), after);
}

#[test]
fn merged_rows_travel_together() {
    let rows: &[&[&str]] = &[
        &["3", "а", "1"],
        &["", "б", "2"],
        &["1", "в", "3"],
        &["2", "", "4"],
    ];
    let mut desk = Desk::new(rows);
    desk.change(|book: &mut Workbook| {
        book.layouts[0].merged = ["A1:A2", "A4:B4"]
            .map(|text| Range::parse(text).unwrap())
            .to_vec();
    });
    let before = desk.snapshot();
    desk.sort("A1:C4", false, "A").unwrap();
    assert_eq!(desk.column("C1:C4"), ["3", "4", "1", "2"]);
    let merged = |desk: &Desk| -> Vec<String> {
        let merged = desk.session.model().layouts[0].merged.iter();
        merged.map(Range::to_string).collect()
    };
    assert_eq!(merged(&desk), ["A3:A4", "A2:B2"]);
    // Объединённая ячейка показывает значение и во втором столбце.
    desk.sort("A1:C4", false, "B-").unwrap();
    assert_eq!(desk.column("C1:C4"), ["3", "1", "2", "4"]);
    assert!(desk.session.undo() && desk.session.undo());
    assert_eq!(merged(&desk), ["A1:A2", "A4:B4"]);
    assert_eq!(desk.snapshot(), before);
}

#[test]
fn unsafe_ranges_are_refused() {
    let rows: &[&[&str]] = &[&["3", "4"], &["1", "5"], &["2", "6"]];
    let merged =
        |book: &mut Workbook| book.layouts[0].merged = vec![Range::parse("B2:C2").unwrap()];
    let mut desk = Desk::new(rows);
    desk.change(merged);
    assert_eq!(
        desk.refusal("A1:B3"),
        "отсортировать нельзя, помеха в Данные!B2:C2: объединённые ячейки, которые выходят за сортируемые строки или столбцы"
    );
    desk.sort("A1:A3", false, "A").unwrap();

    let mut desk = Desk::new(rows);
    desk.enter("C1", "=SEQUENCE(3)");
    assert!(desk.refusal("A1:C3").contains("C1:C3: формула массива"));
    assert!(desk.refusal("A2:C3").contains("формула массива"));
    desk.enter("C1", "");

    let sheet = desk.sheet;
    for filtered in [false, true] {
        let mut desk = Desk::new(rows);
        desk.change(|book| match filtered {
            true => book.book.set_hidden_rows(sheet, [], [1]),
            false => book.book.set_hidden_rows(sheet, [1], []),
        });
        assert!(desk.refusal("A1:B3").contains("A2:B2: скрытые"));
    }

    let mut desk = Desk::new(rows);
    desk.enter("A4", "=SUM(A1:A3)");
    assert!(desk.refusal("A1:B4").contains("A4: формула с итогом"));
    desk.enter("A4", "=SUM($A$1:$A$3)");
    assert!(desk.refusal("A1:B4").contains("A4: формула с итогом"));

    // Доля от суммы стоит в каждой строке, это не итог.
    let mut desk = Desk::new(rows);
    for (cell, text) in [
        ("C1", "=A1/SUM(A$1:A$3)"),
        ("C2", "=A2/SUM(A$1:A$3)"),
        ("C3", "=A3/SUM(A$1:A$3)"),
    ] {
        desk.enter(cell, text);
    }
    desk.sort("A1:C3", false, "A").unwrap();
    assert_eq!(desk.formulas("C1:C1"), ["=A1/SUM(A$1:A$3)"]);

    let mut desk = Desk::new(&[&["9", "0"], &["8", "0"], &["1", "=A1"]]);
    assert!(desk.refusal("A1:B3").contains("B3: ссылка формулы"));
    // Сама книга откажет, даже если проверку обойти.
    let mut model = desk.session.model().clone();
    let range = Range::parse("A1:B3").unwrap();
    let sheet = desk.sheet;
    assert!(
        model
            .book
            .reorder_rows(sheet, range, &[2, 1, 0], None)
            .is_err()
    );
    assert!(
        model
            .book
            .reorder_rows(sheet, range, &[2, 2, 0], None)
            .is_err()
    );
    assert_eq!(model.book.value(desk.key("A1")), Value::Number(9.0));
}

#[test]
fn window_command_finds_the_whole_table() {
    let mut desk = Desk::new(&[
        &["Отчёт"],
        &[],
        &["Товар", "Цена", ""],
        &["чай", "3", "x"],
        &["кофе", "", ""],
        &["сок", "5", "=1/0"],
        &[],
        &["чужое"],
    ]);
    assert_eq!(desk.area("B4").unwrap(), ("A3:C6".into(), true));
    assert_eq!(desk.area("A8").unwrap(), ("A8".into(), false));
    // Выделенный столбец оторвал бы цены от товаров.
    let error = desk.area("B4:B6").unwrap_err();
    assert!(
        error
            .localize(Language::Russian)
            .contains("рядом с выделением")
    );
    assert_eq!(desk.area("A4:C6").unwrap(), ("A4:C6".into(), false));

    // Один текст: заголовок отличает оформление или закрепление.
    let mut desk = Desk::new(&[&["Имя", "Город"], &["Яна", "Омск"], &["Аня", "Уфа"]]);
    assert_eq!(desk.area("A2").unwrap(), ("A1:B3".into(), false));
    desk.change(|book| {
        for column in 0..2 {
            let cell = Cell::new(0, column);
            book.layouts[0].styles.insert(cell, StyleId(1));
        }
    });
    assert_eq!(desk.area("A2").unwrap(), ("A1:B3".into(), true));
    desk.change(|book| {
        book.layouts[0].styles.clear();
        book.layouts[0].frozen = Cell::new(1, 0);
    });
    assert_eq!(desk.area("A2").unwrap(), ("A1:B3".into(), true));

    // У таблицы известны заголовок и итоги.
    let sheet = desk.sheet;
    desk.enter("A4", "Итого");
    desk.enter("B4", "2");
    desk.change(|book| {
        let column = |name: &str| TableColumn { name: name.into() };
        book.book.add_table(Table {
            name: "Люди".into(),
            sheet,
            range: Range::parse("A1:B4").unwrap(),
            columns: vec![column("Имя"), column("Город")],
            has_header: true,
            has_totals: true,
            is_filtered: false,
        });
    });
    assert_eq!(desk.area("B2").unwrap(), ("A1:B3".into(), true));
    assert!(desk.refusal("A1:B3").contains("заголовок, итоги"));
    assert!(desk.refusal("A2:B4").contains("заголовок, итоги"));
    desk.sort("A1:B3", true, "A").unwrap();
    assert_eq!(desk.column("A1:A4"), ["Имя", "Аня", "Яна", "Итого"]);
}

#[test]
fn whole_columns_and_places_before_the_sort() {
    let mut desk = Desk::new(&[&["3", "=A1"], &["1", "=A2"], &["2", "=A3"]]);
    let earlier = desk.session.model().clone();
    desk.sort("A:B", false, "A").unwrap();
    assert_eq!(desk.column("A1:A3"), ["1", "2", "3"]);
    let model = desk.session.model();
    assert!(matches!(
        model.structure(),
        [StructureChange::Sort { range, .. }] if range.to_string() == "A1:B3"
    ));
    let place = |cell: &str| model.place_before(&earlier, desk.key(cell)).unwrap().cell;
    assert_eq!(place("B1").to_string(), "B2");
    assert_eq!(place("B3").to_string(), "B1");
    assert_eq!(place("C3").to_string(), "C3");
}

/// Случайные таблицы: строки целы, порядок верен, отмена точна.
#[test]
fn random_sorts_keep_every_row() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % limit
    };
    let words = ["а", "Б", "ё", "", "TRUE", "#N/A", "1", "2.5", "-3"];
    for _ in 0..60 {
        let rows: Vec<Vec<String>> = (0..10)
            .map(|row| {
                let mut word = || words[random(words.len() as u64) as usize].to_owned();
                let (a, b) = (word(), word());
                vec![a, b, row.to_string(), format!("=C{}*2", row + 1)]
            })
            .collect();
        let rows: Vec<Vec<&str>> = rows
            .iter()
            .map(|row| row.iter().map(String::as_str).collect())
            .collect();
        let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
        let mut desk = Desk::new(&rows);
        let before = desk.snapshot();
        let mut known: Vec<_> = before
            .chunks(8)
            .take(10)
            .map(|row| row[..3].to_vec())
            .collect();
        let keys = ["A B", "B- A", "A- B-", "B"][random(4) as usize];
        desk.sort("A1:D10", false, keys).unwrap();
        let after = desk.snapshot();
        let mut found: Vec<_> = after
            .chunks(8)
            .take(10)
            .map(|row| row[..3].to_vec())
            .collect();
        for row in 0..10 {
            let model = desk.session.model();
            let value = |column| {
                model
                    .book
                    .value(CellKey::new(desk.sheet, Cell::new(row, column)))
            };
            let (Value::Number(id), Value::Number(double)) = (value(2), value(3)) else {
                panic!("{:?}", desk.formulas("D1:D10"));
            };
            assert_eq!(double, id * 2.0);
        }
        let by_id = |row: &Vec<(String, Value, StyleId)>| row[2].0.clone();
        known.sort_by_key(by_id);
        found.sort_by_key(by_id);
        assert_eq!(known, found);
        if desk
            .session
            .undo_label()
            .is_some_and(|label| label.get(EN) == "Sort")
        {
            desk.session.undo();
        }
        assert_eq!(desk.snapshot(), before);
    }
}
