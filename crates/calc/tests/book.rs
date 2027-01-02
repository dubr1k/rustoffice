//! Поведение книги: зависимости, массивы, имена, режимы и сохранённые значения.

use std::sync::Arc;

use ro_calc::syntax::StructureEdit;
use ro_calc::{
    Book, BookError, CalculationMode, CalculationState, Cell, CellKey, ErrorKind, Formula,
    FormulaKind, Range, SheetId, Table, TableColumn, Value, ValueSource,
};
use ro_i18n::{Language, Localize as _};

struct Fixture {
    book: Book,
    sheet: SheetId,
}

#[test]
fn russian_excel_on_mac_uses_its_own_character_table() {
    let mut f = Fixture::new();
    f.put("A1", "=CHAR(192)");
    f.put("A2", "=CODE(\"А\")");
    f.put("A3", "=CODE(\"🙂\")");
    f.put("A4", "=ASC(\"ＡＢＣ　１\")");
    f.put("A5", "=DBCS(\"AB 1\")");
    f.book.environment.language = Language::Russian;
    f.book.environment.platform = ro_calc::TextPlatform::Mac;
    f.book.calculate_all();
    assert_eq!(f.value("A1"), Value::text("ј"));
    assert_eq!(f.number("A2"), 128.0);
    assert_eq!(f.number("A3"), 95.0);
    assert_eq!(f.value("A4"), Value::text("ＡＢＣ　１"));
    assert_eq!(f.value("A5"), Value::text("AB 1"));
    f.book.environment.platform = ro_calc::TextPlatform::Windows;
    f.book.calculate_all();
    assert_eq!(f.value("A1"), Value::text("А"));
    assert_eq!(f.number("A2"), 192.0);
    assert_eq!(f.number("A3"), 63.0);
}

#[test]
fn russian_excel_on_mac_formats_months_and_groups_only_outside_literals() {
    let mut f = Fixture::new();
    f.put("A1", r#"=TEXT(46375,"ДДДД, Д ММММ ГГГГ")"#);
    f.put("A2", r#"=TEXT(46375,"МММММ")"#);
    f.put("A3", "=FIXED(-1234.5,2)");
    f.put("A4", "=DOLLAR(1234.5)");
    f.put("A5", "=TEXT(1234.5,\"# ##0,00\"\"\u{a0}Декабрь\"\"\")");
    f.book.environment.language = Language::Russian;
    f.book.environment.platform = ro_calc::TextPlatform::Mac;
    f.book.calculate_all();
    assert_eq!(f.value("A1"), Value::text("суббота, 19 декабрь 2026"));
    assert_eq!(f.value("A2"), Value::text("д"));
    assert_eq!(f.value("A3"), Value::text("-1 234,50"));
    assert_eq!(f.value("A4"), Value::text("1 234,50 ₽"));
    assert_eq!(f.value("A5"), Value::text("1 234,50\u{a0}Декабрь"));
}

impl Fixture {
    fn new() -> Self {
        let mut book = Book::new();
        let sheet = book.add_sheet("Data").expect("лист");
        Self { book, sheet }
    }

    fn at(&self, address: &str) -> CellKey {
        CellKey::new(self.sheet, Cell::parse(address).expect("адрес"))
    }

    fn put(&mut self, address: &str, text: &str) {
        let key = self.at(address);
        if text.starts_with('=') {
            self.book.enter_formula(key, text).expect("формула");
        } else {
            let value = text
                .parse()
                .map_or_else(|_| Value::text(text), Value::Number);
            self.book.set_value(key, value).expect("значение");
        }
    }

    fn value(&self, address: &str) -> Value {
        self.book.value(self.at(address))
    }

    fn number(&self, address: &str) -> f64 {
        match self.value(address) {
            Value::Number(number) => number,
            other => panic!("{address}: {other:?}"),
        }
    }

    fn formula(&self, address: &str) -> String {
        self.book
            .formula(self.at(address))
            .expect("формула")
            .display(Language::English)
    }

    fn state(&self, address: &str) -> CalculationState {
        self.book.view(self.at(address)).state
    }

    /// Адреса ячеек, вычисленных при пересчёте.
    fn recalculate(&mut self) -> Vec<String> {
        let done = self.book.recalculate();
        done.evaluated
            .iter()
            .map(|key| key.cell.to_string())
            .collect()
    }
}

#[test]
fn only_dependents_are_recalculated() {
    let mut f = Fixture::new();
    f.put("A1", "3");
    f.put("B1", "12.5");
    f.put("C1", "=A1*B1");
    f.put("D1", "=C1+1");
    f.put("E1", "=B1*2");
    f.recalculate();
    assert_eq!(f.number("C1"), 37.5);
    f.put("A1", "4");
    assert_eq!(f.recalculate(), ["C1", "D1"]);
    assert_eq!(
        (f.number("C1"), f.number("D1"), f.number("E1")),
        (50.0, 51.0, 25.0)
    );
    assert!(f.recalculate().is_empty());
}

#[test]
fn partial_and_full_calculation_agree() {
    let mut f = Fixture::new();
    for row in 1..=200 {
        f.put(&format!("A{row}"), &row.to_string());
        f.put(
            &format!("B{row}"),
            &format!(
                "=A{row}*2+IF(ROW()>1,SUM(B$1:B{})*0,0)",
                row.max(2) - 1 + u32::from(row == 1)
            ),
        );
        f.put(&format!("C{row}"), &format!("=SUM(A$1:A{row})"));
    }
    f.put("B1", "=A1*2");
    f.recalculate();
    for row in [1, 50, 200] {
        f.put(&format!("A{row}"), "1000");
    }
    f.recalculate();
    let partial: Vec<Value> = (1..=200).map(|row| f.value(&format!("C{row}"))).collect();
    f.book.calculate_all();
    let full: Vec<Value> = (1..=200).map(|row| f.value(&format!("C{row}"))).collect();
    assert_eq!(partial, full);
    assert_eq!(f.number("B200"), 2000.0);
}

#[test]
fn long_chain_does_not_overflow() {
    let mut f = Fixture::new();
    f.put("A1", "1");
    for row in 2..=20_000 {
        f.put(&format!("A{row}"), &format!("=A{}+1", row - 1));
    }
    f.recalculate();
    assert_eq!(f.number("A20000"), 20_000.0);
}

#[test]
fn spill_is_blocked_and_released() {
    let mut f = Fixture::new();
    f.put("B2", "занято");
    f.put("A1", "=SEQUENCE(2,2)");
    f.put("D1", "=SUM(A1#)");
    f.recalculate();
    assert_eq!(f.value("A1"), Value::Error(ErrorKind::Spill));
    assert_eq!(f.value("B2"), Value::text("занято"));
    f.put("B2", "");
    let key = f.at("B2");
    f.book.set_value(key, Value::Blank).expect("очистка");
    f.recalculate();
    assert_eq!(f.book.spill_range(f.at("A1")), Range::parse("A1:B2"));
    assert_eq!(
        [
            f.number("A1"),
            f.number("B1"),
            f.number("A2"),
            f.number("B2")
        ],
        [1.0, 2.0, 3.0, 4.0]
    );
    assert_eq!(f.number("D1"), 10.0);
    assert_eq!(f.book.view(f.at("B2")).spilled_from, Some(Cell::new(0, 0)));
    // Запись внутрь разлива снова блокирует массив, а не теряется.
    f.put("A2", "7");
    f.recalculate();
    assert_eq!(f.value("A1"), Value::Error(ErrorKind::Spill));
    assert_eq!(f.number("A2"), 7.0);
    assert_eq!(f.value("B1"), Value::Blank);
}

#[test]
fn legacy_array_keeps_its_range() {
    let mut f = Fixture::new();
    for (row, value) in ["1", "2", "3"].iter().enumerate() {
        f.put(&format!("A{}", row + 1), value);
    }
    let home = f.at("C1");
    let kind = FormulaKind::Array {
        rows: 4,
        columns: 1,
    };
    let formula = Formula::parse("=A1:A3*10", Language::English, kind, home.cell).expect("формула");
    f.book.set_formula(home, Arc::new(formula)).expect("массив");
    f.recalculate();
    assert_eq!([f.number("C1"), f.number("C3")], [10.0, 30.0]);
    assert_eq!(f.value("C4"), Value::Error(ErrorKind::Na));
    let inside = f.at("C2");
    assert!(matches!(
        f.book.set_value(inside, Value::Number(1.0)),
        Err(BookError::ArrayMember(_))
    ));
}

#[test]
fn implicit_intersection_of_old_formulas() {
    let mut f = Fixture::new();
    f.put("A2", "5");
    f.put("A3", "6");
    let key = f.at("B2");
    let formula = Formula::parse("=A1:A3*2", Language::English, FormulaKind::Legacy, key.cell)
        .expect("формула");
    f.book.set_formula(key, Arc::new(formula)).expect("запись");
    f.recalculate();
    assert_eq!(f.number("B2"), 10.0);
    assert_eq!(f.book.spill_range(key), None);
    // При показе такая формула получает явный оператор пересечения.
    assert_eq!(
        f.book.formula_text(key, Language::English).as_deref(),
        Some("=@A1:A3*2")
    );
    assert_eq!(f.book.formula(key).unwrap().for_file(), "A1:A3*2");
}

#[test]
fn rows_names_and_sheets_keep_meaning() {
    let mut f = Fixture::new();
    f.put("A1", "2");
    f.put("A2", "3");
    f.put("B2", "=$A$1*A2");
    let other = f.book.add_sheet("Итог").expect("лист");
    let total = CellKey::new(other, Cell::new(0, 0));
    f.book
        .enter_formula(total, "=Data!B2+SUM(Data!A1:A2)")
        .expect("формула");
    f.recalculate();
    let copied = f
        .book
        .formula_for(f.at("B2"), Cell::parse("C5").unwrap())
        .expect("копия");
    assert_eq!(copied.display(Language::English), "=$A$1*B5");
    f.book
        .restructure(f.sheet, StructureEdit::InsertRows { at: 1, count: 1 })
        .expect("вставка");
    f.book.rename_sheet(f.sheet, "Продажи 2026").expect("имя");
    f.recalculate();
    assert_eq!(f.formula("B3"), "=$A$1*A3");
    let shown = f
        .book
        .formula(total)
        .expect("формула")
        .display(Language::Russian);
    assert_eq!(shown, "='Продажи 2026'!B3+СУММ('Продажи 2026'!A1:A3)");
    assert_eq!(f.book.value(total), Value::Number(11.0));
    f.book
        .restructure(f.sheet, StructureEdit::DeleteRows { at: 0, count: 1 })
        .expect("удаление");
    f.recalculate();
    assert_eq!(f.formula("B2"), "=#REF!*A2");
    assert_eq!(f.value("B2"), Value::Error(ErrorKind::Ref));
}

#[test]
fn manual_mode_marks_previous_results() {
    let mut f = Fixture::new();
    f.book
        .define_name("Скидка", None, "=LAMBDA(x,LET(k,0.9,x*k))")
        .expect("имя");
    f.put("A1", "100");
    f.put("B1", "=Скидка(A1)");
    f.recalculate();
    assert_eq!(f.number("B1"), 90.0);
    f.book.settings.mode = CalculationMode::Manual;
    f.put("A1", "200");
    f.recalculate();
    assert_eq!(
        (f.number("B1"), f.state("B1")),
        (90.0, CalculationState::Stale)
    );
    f.book.calculate_now();
    assert_eq!(
        (f.number("B1"), f.state("B1")),
        (180.0, CalculationState::Current)
    );
}

#[test]
fn cached_value_is_not_a_result() {
    let mut f = Fixture::new();
    f.put("A1", "10");
    let key = f.at("B1");
    let load = |book: &mut Book, key: CellKey, text: &str, cached: f64| {
        let formula = Formula::parse(text, Language::English, FormulaKind::Legacy, key.cell)
            .expect("формула");
        book.load_formula(key, Arc::new(formula), Some(Value::Number(cached)))
            .expect("загрузка");
    };
    load(&mut f.book, key, "=A1*[1]Rates!B2", 73.0);
    let user = f.at("C1");
    load(&mut f.book, user, "=MYBANK.RATE(A1)", 5.0);
    let plain = f.at("D1");
    load(&mut f.book, plain, "=A1+1", 11.0);
    f.recalculate();
    let view = f.book.view(key);
    assert_eq!(
        (view.value, view.source),
        (Value::Number(73.0), ValueSource::Cached)
    );
    f.put("A1", "20");
    let done = f.book.recalculate();
    assert_eq!(f.number("D1"), 21.0);
    assert_eq!(f.book.view(plain).source, ValueSource::Computed);
    // Прежние значения видны, но помечены причиной.
    assert_eq!(f.number("C1"), 5.0);
    assert_eq!(
        f.state("C1"),
        CalculationState::Unsupported("MYBANK.RATE".into())
    );
    assert_eq!(f.number("B1"), 73.0);
    assert!(
        matches!(f.state("B1"), CalculationState::Unsupported(_)),
        "{:?}",
        f.state("B1")
    );
    assert_eq!(done.unsupported.len(), 2);
    assert_eq!(f.formula("B1"), "=A1*[1]Rates!B2");
}

#[test]
fn cycles_are_reported_and_iterated() {
    let mut f = Fixture::new();
    f.put("A1", "=B1/2+1");
    f.put("B1", "=A1");
    let done = f.book.recalculate();
    assert_eq!(done.circular.len(), 2);
    assert_eq!(f.state("A1"), CalculationState::Circular);
    f.book.settings.iterate = true;
    f.book.calculate_all();
    assert!((f.number("A1") - 2.0).abs() < 0.01, "{}", f.number("A1"));
}

#[test]
fn table_references_follow_columns() {
    let mut f = Fixture::new();
    for (address, text) in [
        ("A1", "Товар"),
        ("B1", "Сумма"),
        ("A2", "а"),
        ("B2", "5"),
        ("A3", "б"),
        ("B3", "7"),
    ] {
        f.put(address, text);
    }
    f.book.add_table(Table {
        name: "Продажи".into(),
        sheet: f.sheet,
        range: Range::parse("A1:B3").unwrap(),
        columns: ["Товар", "Сумма"]
            .map(|name| TableColumn { name: name.into() })
            .to_vec(),
        has_header: true,
        has_totals: false,
        is_filtered: false,
    });
    f.put("D1", "=SUM(Продажи[Сумма])");
    f.put("D2", "=Продажи[@Сумма]*2");
    f.put("D3", "=COUNTA(Продажи[#Headers])");
    f.recalculate();
    assert_eq!(
        [f.number("D1"), f.number("D2"), f.number("D3")],
        [12.0, 10.0, 2.0]
    );
    let shown = f
        .book
        .formula(f.at("D3"))
        .unwrap()
        .display(Language::Russian);
    assert_eq!(shown, "=СЧЁТЗ(Продажи[#Заголовки])");
}

#[test]
fn rejected_input_explains_itself_in_both_languages() {
    let mut book = Book::new();
    let sheet = book.add_sheet("Data").expect("лист");
    let key = CellKey::new(sheet, Cell::new(0, 0));
    for text in ["=SUM(", "=IF()", "=1+*2", "=\"a", "=A1:", "=LET(x,1)"] {
        let error = book.enter_formula(key, text).expect_err(text);
        let (ru, en) = (
            error.localize(Language::Russian),
            error.localize(Language::English),
        );
        assert!(ru.chars().any(|c| ('а'..='я').contains(&c)), "{ru}");
        assert!(en.is_ascii(), "{en}");
    }
    assert_eq!(book.value(key), Value::Blank);
}

/// Содержимое книги для сравнения до правки и после отмены.
fn snapshot(book: &Book) -> Vec<String> {
    let mut output = Vec::new();
    for sheet in book.sheets() {
        for (cell, value) in sheet.values() {
            let key = CellKey::new(sheet.id, cell);
            let formula = book.formula_text(key, Language::English);
            output.push(format!("{}!{cell} {formula:?} {value:?}", sheet.name));
        }
        output.push(format!("{:?}", sheet.hidden_rows));
    }
    output.extend(
        book.names()
            .iter()
            .map(|name| format!("{}={}", name.name, name.source)),
    );
    output.extend(
        book.tables()
            .iter()
            .map(|table| format!("{} {}", table.name, table.range)),
    );
    output
}

fn inventory() -> Fixture {
    let mut f = Fixture::new();
    for row in 1..=10 {
        f.put(&format!("A{row}"), &row.to_string());
    }
    f.put("B1", "=SUM(A1:A10)");
    f.put("B5", "=A5*2");
    f.put("C1", "=SUM(A5:A6)");
    f.put("C10", "=SUM(A9:A10)");
    f.put("E1", "=SEQUENCE(3)");
    f.book
        .define_name("Хвост", None, "=Data!$A$9:$A$10")
        .unwrap();
    f.book.define_name("Рядом", None, "=Data!$A1").unwrap();
    f.put("F9", "=Рядом+Хвост");
    let other = f.book.add_sheet("Итог").unwrap();
    let total = CellKey::new(other, Cell::new(0, 0));
    f.book.enter_formula(total, "=SUM(Data!A5:A10)").unwrap();
    f.book.set_hidden_rows(f.sheet, [4, 8], []);
    f.recalculate();
    f
}

/// Пока на листе действует фильтр, Excel не считает ни одной скрытой строки,
/// даже если её скрыл пользователь и она далеко от фильтра.
#[test]
fn any_filter_on_the_sheet_drops_all_hidden_rows_from_totals() {
    let mut f = Fixture::new();
    for row in 1..=6 {
        f.put(&format!("A{row}"), &row.to_string());
    }
    f.put("C9", "=SUBTOTAL(9,A4:A6)");
    f.put("D9", "=SUBTOTAL(109,A4:A6)");
    let both = |f: &mut Fixture| {
        f.recalculate();
        [f.number("C9"), f.number("D9")]
    };
    f.book.replace_hidden_rows(f.sheet, [4].into());
    assert_eq!(both(&mut f), [15.0, 10.0]);
    f.book.replace_filtered_rows(f.sheet, [1].into());
    assert_eq!(both(&mut f), [10.0, 10.0]);
    f.book.replace_filtered_rows(f.sheet, [].into());
    assert_eq!(both(&mut f), [15.0, 10.0]);
}

/// Обычная формула берёт из диапазона на месте числа свою ячейку.
#[test]
fn old_formulas_take_their_own_cell_from_a_wide_range() {
    let mut f = Fixture::new();
    for (address, text) in [("A1", "1"), ("B1", "2"), ("A2", "3"), ("B2", "4")] {
        f.put(address, text);
    }
    let mut old = |address: &str, text: &str| {
        let key = f.at(address);
        let formula = Formula::parse(text, Language::English, FormulaKind::Legacy, key.cell);
        f.book.set_formula(key, Arc::new(formula.unwrap())).unwrap();
        f.recalculate();
        f.book.value(key)
    };
    // Номер без столбца по прямоугольнику Excel не понимает.
    assert_eq!(old("D1", "=INDEX(A1:B2,1)"), Value::Error(ErrorKind::Ref));
    assert_eq!(old("D2", "=A1:B2*2"), Value::Error(ErrorKind::Value));
    // На месте одного значения ЕСЛИ выбирает ветвь по первому элементу. Из
    // диапазона условие берёт свою ячейку. Массив в самой формуле раскладывается.
    let text = "=AVERAGE(ABS(IF((FREQUENCY(A1:B2,{1;2})-1)>0,1,7)+{1;2;3}))";
    assert_eq!(old("D3", text), Value::Number(9.0));
    let text = "=SUM(IF(FREQUENCY(A1:B2,{1;2})>0,1,0))";
    assert_eq!(old("D4", text), Value::Number(3.0));
    let text = "=SUMPRODUCT(IF(A1:A2>2,10,1)*{1;1})";
    assert_eq!(old("E2", text), Value::Number(20.0));
    assert_eq!(old("E3", text), Value::Error(ErrorKind::Value));
    let text = "=VLOOKUP(4,IF({1,0},B1:B2,A1:A2),2,FALSE)";
    assert_eq!(old("E4", text), Value::Number(3.0));
    let text = "=VLOOKUP(4,CHOOSE({1,2},B1:B2,A1:A2),2,FALSE)";
    assert_eq!(old("E5", text), Value::Number(3.0));
}

/// Ссылка имени без `$` отсчитывается от ячейки, где имя использовано.
/// Файл хранит её относительно A1.
#[test]
fn relative_names_follow_the_cell() {
    let mut f = Fixture::new();
    for row in 1..=8 {
        for column in 1..=6 {
            let cell = Cell::new(row - 1, column - 1);
            f.put(&cell.to_string(), &(row * 100 + column).to_string());
        }
    }
    for (name, text) in [
        ("Выше", "=Data!A1048576"),
        ("Слева", "=Data!XFD1"),
        ("Столбец", "=Data!$A1"),
        ("Строка", "=Data!A$1"),
        ("Точно", "=Data!$A$2"),
        ("Два", "=SUM(Data!$A1:$B1)"),
        ("Весь", "=SUM(Data!$A$1:$A$1048576)"),
    ] {
        f.book.define_name(name, None, text).unwrap();
    }
    f.put("G3", "=Столбец+Слева");
    f.put("H6", "=Столбец+Точно");
    f.put("B9", "=Выше+Строка");
    f.put("D9", "=Выше*2");
    f.put("H4", "=Два");
    f.put("J1", "=Весь");
    f.recalculate();
    let values = ["G3", "H6", "B9", "D9", "H4"].map(|address| f.number(address));
    assert_eq!(values, [607.0, 802.0, 904.0, 1608.0, 803.0]);
    assert_eq!(f.number("J1"), 3608.0);
    // Зависимость построена по той же ячейке, что и значение.
    f.put("A3", "1");
    f.recalculate();
    assert_eq!(f.number("G3"), 307.0);
    let expected = [Cell::parse("A3").unwrap(), Cell::parse("F3").unwrap()];
    let sources = f.book.precedents_of(f.at("G3"));
    assert_eq!(
        sources
            .iter()
            .map(|area| area.range.start)
            .collect::<Vec<_>>(),
        expected
    );
    // Вставка сдвигает только абсолютную ссылку.
    f.book
        .restructure(f.sheet, StructureEdit::InsertRows { at: 1, count: 1 })
        .unwrap();
    f.recalculate();
    let values = ["G4", "H7", "B10", "D10", "H5"].map(|address| f.number(address));
    assert_eq!(values, [307.0, 802.0, 904.0, 1608.0, 803.0]);
    let names = f.book.names().iter();
    let sources: Vec<&str> = names.map(|name| name.source.as_str()).collect();
    assert_eq!(
        sources[..5],
        [
            "Data!A1048576",
            "Data!XFD1",
            "Data!$A1",
            "Data!A$1",
            "Data!$A$3"
        ]
    );
}

#[test]
fn structure_edits_are_undone_exactly() {
    let edits = [
        StructureEdit::InsertRows { at: 4, count: 3 },
        StructureEdit::InsertRows { at: 1, count: 1 },
        StructureEdit::DeleteRows { at: 4, count: 2 },
        StructureEdit::DeleteRows { at: 8, count: 2 },
        StructureEdit::DeleteRows { at: 0, count: 10 },
        StructureEdit::InsertColumns { at: 0, count: 2 },
        StructureEdit::DeleteColumns { at: 0, count: 1 },
        StructureEdit::DeleteColumns { at: 1, count: 4 },
    ];
    for edit in edits {
        let mut f = inventory();
        let before = snapshot(&f.book);
        let displaced = f.book.restructure(f.sheet, edit).unwrap();
        f.recalculate();
        assert_ne!(snapshot(&f.book), before, "{edit:?}");
        f.book.restructure(f.sheet, edit.inverse()).unwrap();
        f.book.restore(&displaced, f.sheet).unwrap();
        f.recalculate();
        assert_eq!(snapshot(&f.book), before, "{edit:?}");
    }
}

#[test]
fn deleting_rows_shortens_ranges() {
    let mut f = inventory();
    f.book
        .restructure(f.sheet, StructureEdit::DeleteRows { at: 4, count: 2 })
        .unwrap();
    f.recalculate();
    assert_eq!(f.formula("B1"), "=SUM(A1:A8)");
    assert_eq!(f.number("B1"), 44.0);
    assert_eq!(f.formula("C1"), "=SUM(#REF!)");
    assert_eq!(f.formula("C8"), "=SUM(A7:A8)");
    assert_eq!(f.number("E3"), 3.0);
    assert!(f.book.sheet(f.sheet).unwrap().hidden_rows.contains(&6));
}

#[test]
fn arrays_keep_their_results_in_manual_mode() {
    let mut f = Fixture::new();
    f.put("A1", "2");
    let key = f.at("C3");
    let kind = FormulaKind::Array {
        rows: 2,
        columns: 1,
    };
    let formula = Formula::parse("=A1*{1;10}", Language::English, kind, key.cell).unwrap();
    f.book
        .set_formula(key, std::sync::Arc::new(formula))
        .unwrap();
    f.recalculate();
    f.book.settings.mode = CalculationMode::Manual;
    f.book
        .restructure(f.sheet, StructureEdit::InsertRows { at: 1, count: 1 })
        .unwrap();
    f.recalculate();
    assert_eq!((f.number("C4"), f.number("C5")), (2.0, 20.0));
    let cut = StructureEdit::InsertRows { at: 4, count: 1 };
    assert_eq!(
        f.book.restructure(f.sheet, cut),
        Err(BookError::ArrayMember(f.at("C4")))
    );
    // Удалённый целиком массив возвращается вместе с результатом.
    let edit = StructureEdit::DeleteRows { at: 3, count: 2 };
    let displaced = f.book.restructure(f.sheet, edit).unwrap();
    f.book.restructure(f.sheet, edit.inverse()).unwrap();
    f.book.restore(&displaced, f.sheet).unwrap();
    f.recalculate();
    assert_eq!((f.number("C4"), f.number("C5")), (2.0, 20.0));
}

#[test]
fn tables_grow_by_rows_and_keep_their_shape() {
    let mut f = Fixture::new();
    f.book.add_table(Table {
        name: "Продажи".into(),
        sheet: f.sheet,
        range: Range::parse("B2:C6").unwrap(),
        columns: vec![],
        has_header: true,
        has_totals: true,
        is_filtered: false,
    });
    let range = |f: &Fixture| f.book.tables()[0].range.to_string();
    let mut apply = |edit| f.book.restructure(f.sheet, edit).map(|_| ());
    let refused = Err(BookError::SplitsTable("Продажи".into()));
    assert_eq!(
        apply(StructureEdit::InsertColumns { at: 2, count: 1 }),
        refused
    );
    assert_eq!(
        apply(StructureEdit::DeleteColumns { at: 2, count: 5 }),
        refused
    );
    for (at, count) in [(1, 1), (5, 1), (2, 3), (0, 9)] {
        let edit = StructureEdit::DeleteRows { at, count };
        assert_eq!(apply(edit), refused, "{edit:?}");
    }
    apply(StructureEdit::InsertRows { at: 3, count: 2 }).unwrap();
    apply(StructureEdit::DeleteRows { at: 0, count: 1 }).unwrap();
    apply(StructureEdit::DeleteRows { at: 2, count: 1 }).unwrap();
    apply(StructureEdit::InsertColumns { at: 1, count: 1 }).unwrap();
    assert_eq!(range(&f), "C1:D6");
}

#[test]
fn unreadable_formulas_stop_structure_edits() {
    let mut f = Fixture::new();
    let key = f.at("B2");
    let formula = Formula::unparsed("A1.Name", FormulaKind::Legacy);
    f.book
        .set_formula(key, std::sync::Arc::new(formula))
        .unwrap();
    let edit = StructureEdit::InsertRows { at: 0, count: 1 };
    let refused = BookError::UnreadableFormula(key);
    assert_eq!(f.book.restructure(f.sheet, edit), Err(refused.clone()));
    assert_eq!(f.book.rename_sheet(f.sheet, "Новый"), Err(refused));
}

/// Для тысяч изменённых ячеек зависимые формулы ищутся одним проходом.
/// Результат тот же, что при полном расчёте.
#[test]
fn many_changes_reach_every_dependent() {
    let mut fixture = Fixture::new();
    for (address, text) in [
        ("D1", "=A1"),
        ("D2", "=SUM(A1500:A1600)"),
        ("D3", "=SUM(A:A)"),
        ("D4", "=SUM(A1:B2000)"),
        ("D5", "=D3+1"),
        ("D6", "=SUM(A2001:C2100)"),
        ("D7", "=SUM(E1:G5)"),
    ] {
        fixture.put(address, text);
    }
    fixture.recalculate();
    for row in 1..=2000 {
        fixture.put(&format!("A{row}"), &row.to_string());
    }
    let mut evaluated = fixture.recalculate();
    evaluated.sort();
    assert_eq!(evaluated, ["D1", "D2", "D3", "D4", "D5"]);
    let found = ["D1", "D2", "D3", "D4", "D5", "D6"].map(|cell| fixture.number(cell));
    let total = 2_001_000.0;
    assert_eq!(found, [1.0, 156_550.0, total, total, total + 1.0, 0.0]);
}

/// Обычная формула берёт из столбца одну свою ячейку и внутри ЕСЛИОШИБКА.
/// Ответы взяты из книги, которую сохранил Excel 2007.
#[test]
fn an_ordinary_formula_meets_whole_columns() {
    let mut f = Fixture::new();
    for (row, (kind, name)) in [("a", "x"), ("a", "x"), ("a", "y"), ("b", "z")]
        .into_iter()
        .enumerate()
    {
        f.put(&format!("A{}", row + 1), kind);
        f.put(&format!("B{}", row + 1), name);
    }
    f.put("D1", "a");
    f.put("D2", "b");
    let text = |key: &str| {
        format!(
            "=SUM(SIGN(FREQUENCY(IFERROR(IF($A:$A={key},MATCH($B:$B,$B:$B,0)),\"\"),ROW($A$1:$A$9))))"
        )
    };
    for (at, kind, key, wanted) in [
        ("E2", FormulaKind::Legacy, "$D$1", Value::Number(1.0)),
        // Условие ложно, а ветки «иначе» нет: ЧАСТОТА получает ЛОЖЬ.
        (
            "E3",
            FormulaKind::Legacy,
            "$D$2",
            Value::Error(ErrorKind::Value),
        ),
        ("F2", FormulaKind::Dynamic, "$D$1", Value::Number(2.0)),
    ] {
        let key_at = f.at(at);
        let formula = Formula::parse(&text(key), Language::English, kind, key_at.cell);
        f.book
            .set_formula(key_at, Arc::new(formula.expect("формула")))
            .expect("ячейка");
        f.recalculate();
        assert_eq!(f.book.view(key_at).value, wanted, "{at}");
    }
}

#[test]
fn mode_skips_non_numbers_but_stops_at_the_first_error_or_empty_cell() {
    let mut f = Fixture::new();
    f.put("A1", "1");
    f.put("B1", "x");
    for name in ["MODE", "MODE.SNGL", "MODE.MULT"] {
        for (args, expected) in [
            ("1,TRUE", Value::Error(ErrorKind::Na)),
            ("A1,1,B1", Value::Number(1.0)),
            ("1,1,\"abc\"", Value::Number(1.0)),
            ("1,1,A9:A10", Value::Number(1.0)),
            ("1,1,", Value::Error(ErrorKind::Value)),
            ("1,1,A9,1/0", Value::Error(ErrorKind::Value)),
            ("1,1,1/0,A9", Value::Error(ErrorKind::Div0)),
        ] {
            let formula = format!("={name}({args})");
            f.put("C1", &formula);
            f.recalculate();
            assert_eq!(f.value("C1"), expected, "{formula}");
        }
    }
}

#[test]
fn excel_reports_the_argument_error_before_the_size_error() {
    let mut f = Fixture::new();
    for (at, text) in [
        ("A1", "-10"),
        ("A2", "11"),
        ("B1", "40000"),
        ("B2", "40365"),
    ] {
        f.put(at, text);
    }
    for (text, error) in [
        ("=XNPV(0,A1:A2,B1:B2)", ErrorKind::Num),
        ("=XNPV(-0.2,A1:A2,B1:B2)", ErrorKind::Num),
        ("=XNPV(TRUE,A1:A2,B1:B2)", ErrorKind::Value),
        ("=XIRR(A1:A2,B1:B2,TRUE)", ErrorKind::Value),
        ("=XIRR(\"abc\",B1:B2)", ErrorKind::Value),
        ("=XIRR(A1:A2,TRUE)", ErrorKind::Value),
        ("=XIRR(A1:A2,1)", ErrorKind::Num),
        ("=BESSELJ(TRUE,2)", ErrorKind::Value),
        ("=BESSELK(1,TRUE)", ErrorKind::Value),
        ("=DCOUNTA(A1,1,B1:B2)", ErrorKind::Value),
        ("=VLOOKUP(15,A1:B2,3,FALSE)", ErrorKind::Na),
        ("=VLOOKUP(4,0,1)", ErrorKind::Na),
        ("=VLOOKUP(30,0,1/0,TRUE)", ErrorKind::Div0),
        ("=VLOOKUP(11,A1:B2,3,FALSE)", ErrorKind::Ref),
        ("=HLOOKUP(10,A1:B2,3,FALSE)", ErrorKind::Na),
        ("=VLOOKUP(11,A1:B2,1/0,#N/A)", ErrorKind::Div0),
        ("=VLOOKUP(11,\"abc\",2,FALSE)", ErrorKind::Value),
    ] {
        f.put("C1", text);
        f.recalculate();
        assert_eq!(f.value("C1"), Value::Error(error), "{text}");
    }
}
