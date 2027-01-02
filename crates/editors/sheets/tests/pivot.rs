//! Группы дат в сводной таблице: годы, кварталы и месяцы.

use ro_calc::{Cell, CellKey, Range, SheetId, Value};
use ro_i18n::Language;
use ro_session::Model as _;
use ro_sheets::{
    Content, DatePart, Operation, PeriodUnit, PivotEdit, PivotForm, PivotOrder, PivotPeriod,
    PivotPlace, PivotSource, PivotSpec, PivotTable, PivotValueSpec, SheetsTransaction,
    VerticalAlign, Workbook,
};

fn apply(book: &mut Workbook, edit: &SheetsTransaction) {
    for operation in &edit.operations {
        book.apply(operation).expect("операция");
    }
}

/// Даты, города и суммы. Последняя строка без даты.
fn sample() -> (Workbook, SheetId) {
    let mut book = Workbook::with_sheet("Data").expect("книга");
    book.book.environment.language = Language::English;
    let sheet = book.first_sheet().expect("лист");
    let rows = [
        ("2024-01-15", "Omsk", 1.0),
        ("2024-02-15", "Omsk", 2.0),
        ("2024-08-15", "Tver", 4.0),
        ("2025-01-15", "Omsk", 8.0),
        ("", "Tver", 16.0),
    ];
    let mut put = |row: u32, column: u32, value: Value| {
        let key = CellKey::new(sheet, Cell::new(row, column));
        let operation = Operation::SetCell {
            key,
            content: Content::Value(value),
        };
        book.apply(&operation).expect("ячейка");
    };
    for (column, title) in ["Date", "City", "Sum"].into_iter().enumerate() {
        put(0, column as u32, Value::text(title));
    }
    for (row, (_, city, sum)) in (1..).zip(rows) {
        put(row, 1, Value::text(city));
        put(row, 2, Value::Number(sum));
    }
    for (row, (date, ..)) in (1..).zip(rows) {
        if !date.is_empty() {
            let key = CellKey::new(sheet, Cell::new(row, 0));
            let edit = book.enter(key, date, Language::English).expect("дата");
            apply(&mut book, &edit);
        }
    }
    (book, sheet)
}

fn pivot(book: &Workbook, at: usize) -> (SheetId, PivotTable) {
    let (sheet, own) = book.pivots().nth(at).expect("сводная");
    (sheet, own.clone())
}

fn lines(book: &Workbook, at: usize) -> Vec<String> {
    let (sheet, own) = pivot(book, at);
    let Range { start, end } = own.range;
    (start.row..=end.row)
        .map(|row| {
            let cells = (start.column..=end.column).map(|column| {
                let key = CellKey::new(sheet, Cell::new(row, column));
                book.shown(key, Language::English).text
            });
            cells.collect::<Vec<_>>().join("|")
        })
        .collect()
}

fn add(book: &mut Workbook, sheet: SheetId, rows: &[&str]) {
    let source = PivotSource::Cells {
        sheet,
        range: Range::parse("A1:C6").unwrap(),
    };
    let spec = PivotSpec {
        rows: rows.iter().map(|own| (*own).to_owned()).collect(),
        values: vec![PivotValueSpec {
            field: "Sum".into(),
            ..PivotValueSpec::default()
        }],
        ..PivotSpec::default()
    };
    let edit = book.add_pivot(source, PivotPlace::NewSheet, &spec);
    apply(book, &edit.expect("сводная"));
}

fn edit(book: &mut Workbook, edits: &[PivotEdit]) {
    let (_, own) = pivot(book, 0);
    let done = book.edit_pivot(own.id, edits).expect("правка");
    apply(book, &done);
}

#[test]
fn dates_are_grouped_by_years_quarters_and_months() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    let (_, own) = pivot(&book, 0);
    assert!(own.fields[0].is_date && own.parts_of(0).is_empty());
    edit(
        &mut book,
        &[PivotEdit::Group {
            field: 0,
            parts: vec![DatePart::Months, DatePart::Years],
        }],
    );
    let (_, own) = pivot(&book, 0);
    let names: Vec<&str> = own.fields.iter().map(|own| own.name.as_str()).collect();
    assert_eq!(
        names,
        ["Date", "City", "Sum", "Months (Date)", "Years (Date)"]
    );
    // Годы снаружи, месяцы внутри, столбца с датами на оси больше нет.
    assert_eq!(own.rows, [4, 3]);
    assert_eq!(
        lines(&book, 0),
        [
            "Row Labels|Sum of Sum",
            "(blank)|16",
            "(blank)|16",
            "2024|7",
            "Jan|1",
            "Feb|2",
            "Aug|4",
            "2025|8",
            "Jan|8",
            "Grand Total|31"
        ]
    );

    // Кварталы вместо месяцев и отбор по году.
    edit(
        &mut book,
        &[PivotEdit::Group {
            field: 0,
            parts: vec![DatePart::Years, DatePart::Quarters],
        }],
    );
    let (_, own) = pivot(&book, 0);
    let years = own.field("Years (Date)").expect("годы");
    let shown = vec![Value::Number(2024.0)];
    edit(
        &mut book,
        &[PivotEdit::Show {
            field: years,
            values: shown,
        }],
    );
    assert_eq!(
        lines(&book, 0),
        ["Row Labels|Sum of Sum", "2024|7", "Grand Total|7"]
    );
    let (_, own) = pivot(&book, 0);
    let quarters = own.field("Quarters (Date)").expect("кварталы");
    edit(
        &mut book,
        &[PivotEdit::Axes {
            rows: vec![quarters],
            columns: vec![years],
            pages: vec![],
        }],
    );
    assert_eq!(
        lines(&book, 0)[1..],
        [
            "Row Labels|2024|Grand Total",
            "Qtr1|3|3",
            "Qtr3|4|4",
            "Grand Total|7|7"
        ]
    );

    // Без группировки остаются прежние столбцы.
    edit(
        &mut book,
        &[PivotEdit::Group {
            field: 0,
            parts: vec![],
        }],
    );
    let (_, own) = pivot(&book, 0);
    assert_eq!((own.fields.len(), own.rows.len()), (3, 0));
}

#[test]
fn new_years_appear_after_a_refresh_and_text_is_refused() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    let group = |field| PivotEdit::Group {
        field,
        parts: vec![DatePart::Years],
    };
    let (_, own) = pivot(&book, 0);
    assert!(book.edit_pivot(own.id, &[group(1)]).is_err());
    edit(&mut book, &[group(0)]);
    let (_, own) = pivot(&book, 0);
    let years = own.field("Years (Date)").expect("годы");
    let value = ro_sheets::PivotValue {
        field: years,
        ..own.values[0].clone()
    };
    assert!(
        book.edit_pivot(own.id, &[PivotEdit::Values(vec![value])])
            .is_err()
    );

    let key = CellKey::new(sheet, Cell::new(1, 0));
    let done = book.set_value(key, Value::Number(46_402.0)); // 15.01.2027
    apply(&mut book, &done);
    edit(&mut book, &[PivotEdit::Refresh]);
    assert_eq!(
        lines(&book, 0)[1..],
        ["(blank)|16", "2024|6", "2025|8", "2027|1", "Grand Total|31"]
    );
    let order = PivotEdit::Order {
        field: years,
        order: ro_sheets::PivotOrder::Descending,
    };
    edit(&mut book, &[order]);
    assert_eq!(lines(&book, 0)[1], "2027|1");
}

/// ПОЛУЧИТЬ.ДАННЫЕ.СВОДНОЙ.ТАБЛИЦЫ называет квартал номером, месяц — именем или
/// номером.
#[test]
fn totals_of_groups_are_found_by_formulas() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    edit(
        &mut book,
        &[PivotEdit::Group {
            field: 0,
            parts: DatePart::CALENDAR.to_vec(),
        }],
    );
    let (home, own) = pivot(&book, 0);
    let title = book.book.sheet(home).unwrap().name.clone();
    let corner = own.range.start;
    for (row, (text, wanted)) in (20..).zip([
        ("\"Years (Date)\",2024", 7.0),
        ("\"Years (Date)\",2024,\"Quarters (Date)\",1", 3.0),
        (
            "\"Years (Date)\",2024,\"Quarters (Date)\",3,\"Months (Date)\",8",
            4.0,
        ),
        (
            "\"Years (Date)\",2024,\"Quarters (Date)\",\"Qtr1\",\"Months (Date)\",\"Feb\"",
            2.0,
        ),
    ]) {
        let key = CellKey::new(sheet, Cell::new(row, 0));
        let formula = format!("=GETPIVOTDATA(\"Sum\",{title}!{corner},{text})");
        book.book.enter_formula(key, &formula).expect("формула");
        book.book.recalculate();
        assert_eq!(book.book.value(key), Value::Number(wanted), "{formula}");
    }
}

/// Две сводные с общими данными: группы появляются и уходят у обеих, их поля и
/// значения остаются на местах.
#[test]
fn pivots_on_the_same_data_share_date_groups() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    add(&mut book, sheet, &["City"]);
    let (home, mut other) = pivot(&book, 1);
    other.cache = pivot(&book, 0).1.cache;
    book.apply(&Operation::SetPivots {
        sheet: home,
        pivots: vec![other],
    })
    .expect("общие данные");
    // Новый лист встаёт сразу за данными, поэтому вторая по порядку — по датам.
    let start = lines(&book, 1);
    assert_eq!(start.len(), 7);
    let group = |parts: &[DatePart]| PivotEdit::Group {
        field: 0,
        parts: parts.to_vec(),
    };
    let names = |book: &Workbook, at| -> Vec<String> {
        let (_, own) = pivot(book, at);
        own.fields.iter().map(|own| own.name.clone()).collect()
    };
    edit(&mut book, &[group(&DatePart::CALENDAR)]);
    assert_eq!(names(&book, 0).len(), 6);
    assert_eq!(names(&book, 1), names(&book, 0));
    assert_eq!(lines(&book, 1), start);

    // Вторая сводная ставит годы на столбцы, первая снимает месяцы.
    let (_, own) = pivot(&book, 1);
    let axes = PivotEdit::Axes {
        rows: own.rows.clone(),
        columns: vec![own.field("Years (Date)").expect("годы")],
        pages: vec![],
    };
    let done = book.edit_pivot(own.id, &[axes]).expect("оси");
    apply(&mut book, &done);
    let before = lines(&book, 1);
    assert_eq!(before[1], "Row Labels|(blank)|2024|2025|Grand Total");
    edit(&mut book, &[group(&[DatePart::Years])]);
    assert_eq!(names(&book, 1), ["Date", "City", "Sum", "Years (Date)"]);
    assert_eq!(lines(&book, 1), before);
    edit(&mut book, &[group(&[])]);
    assert_eq!(names(&book, 1), ["Date", "City", "Sum"]);
    assert_eq!(lines(&book, 1), start);
}

/// Формула считается по суммам полей, а не по строкам, в том числе в итогах.
#[test]
fn calculated_fields_use_the_sums_of_other_fields() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City"]);
    let formula = |name: &str, text: Option<&str>| PivotEdit::Formula {
        name: name.to_owned(),
        formula: text.map(str::to_owned),
        language: Language::English,
    };
    edit(
        &mut book,
        &[
            formula("Square", Some("=Sum*Sum")),
            formula("Per \"row\"", Some("IF(Square>100, Square/10, 1/0)")),
        ],
    );
    let (_, own) = pivot(&book, 0);
    let value = |field: &str| {
        let spec = PivotValueSpec {
            field: field.to_owned(),
            ..PivotValueSpec::default()
        };
        book.pivot_value(&own, &spec).expect("значение")
    };
    let mut values = own.values.clone();
    values.extend([value("Square"), value("Per \"row\"")]);
    let axes = PivotEdit::Axes {
        rows: vec![own.field("Square").unwrap()],
        columns: vec![],
        pages: vec![],
    };
    assert!(book.edit_pivot(own.id, &[axes]).is_err());
    edit(&mut book, &[PivotEdit::Values(values)]);
    assert_eq!(
        lines(&book, 0),
        [
            "Row Labels|Sum of Sum|Sum of Square|Sum of Per \"row\"",
            "Omsk|11|121|12.1",
            "Tver|20|400|40",
            "Grand Total|31|961|96.1"
        ]
    );
    // Там, где записей нет, Excel считает формулу над нулями.
    let (_, own) = pivot(&book, 0);
    let wide = PivotEdit::Axes {
        rows: own.rows.clone(),
        columns: vec![own.field("Date").unwrap()],
        pages: vec![],
    };
    let square = own.values[1].clone();
    let done = book.edit_pivot(own.id, &[wide, PivotEdit::Values(vec![square])]);
    let mut other = book.clone();
    apply(&mut other, &done.expect("столбцы"));
    assert_eq!(lines(&other, 0)[2], "Omsk|1|4|0|64|0|121");
    // Порядок по вычисляемому полю и деление на ноль.
    let (_, own) = pivot(&book, 0);
    let order = PivotEdit::Order {
        field: own.rows[0],
        order: ro_sheets::PivotOrder::ByValue {
            value: 1,
            descending: true,
        },
    };
    edit(&mut book, &[order, formula("Square", Some("SQRT(Sum-20)"))]);
    let shown = lines(&book, 0);
    // По убыванию ошибки идут первыми, как и в обычном порядке.
    assert_eq!(shown[1], "Omsk|11|#NUM!|#NUM!");
    assert_eq!(shown[2], "Tver|20|0|#DIV/0!");

    for wrong in ["Per*2", "'Per \"row\"'+1", "A1", ""] {
        let (_, own) = pivot(&book, 0);
        let edit = formula("Square", Some(wrong));
        assert!(book.edit_pivot(own.id, &[edit]).is_err(), "{wrong}");
    }
    let (_, own) = pivot(&book, 0);
    assert!(
        book.edit_pivot(own.id, &[formula("City", Some("1"))])
            .is_err()
    );
    // Пока на поле ссылается другое, убрать его нельзя.
    assert!(book.edit_pivot(own.id, &[formula("Square", None)]).is_err());
    edit(
        &mut book,
        &[formula("Per \"row\"", None), formula("Square", None)],
    );
    let (_, own) = pivot(&book, 0);
    assert_eq!((own.fields.len(), own.values.len()), (3, 1));
}

/// Дополнительные вычисления. Процент от группы и его пустые ячейки — как в
/// книге, сохранённой Excel, остальное — по справке Microsoft.
#[test]
fn values_are_compared_with_other_groups() {
    use ro_sheets::{PivotBase, PivotNeighbour, PivotShow};
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    edit(
        &mut book,
        &[PivotEdit::Group {
            field: 0,
            parts: vec![DatePart::Years, DatePart::Months],
        }],
    );
    let (_, own) = pivot(&book, 0);
    let years = own.field("Years (Date)").unwrap();
    let months = own.field("Months (Date)").unwrap();
    edit(
        &mut book,
        &[PivotEdit::Axes {
            rows: vec![months],
            columns: vec![years],
            pages: vec![],
        }],
    );
    let (_, own) = pivot(&book, 0);
    let show = |show: PivotShow, field: &str, item: PivotNeighbour| {
        let mut value = own.values[0].clone();
        value.show = show;
        value.base = Some(PivotBase {
            field: field.to_owned(),
            item,
        });
        let mut other = book.clone();
        let done = book.edit_pivot(own.id, &[PivotEdit::Values(vec![value])]);
        apply(&mut other, &done.expect("вычисление"));
        lines(&other, 0)
    };
    assert_eq!(
        lines(&book, 0)[1..],
        [
            "Row Labels|(blank)|2024|2025|Grand Total",
            "(blank)|16|||16",
            "Jan||1|8|9",
            "Feb||2||2",
            "Aug||4||4",
            "Grand Total|16|7|8|31"
        ]
    );
    let item = |value| PivotNeighbour::Item(Value::Number(value));
    // Нет своего значения — #NULL!, нет базового — пусто, у самой базы — 100%.
    assert_eq!(
        show(PivotShow::Percent, "Years (Date)", item(2024.0))[2..],
        [
            "(blank)|||#NULL!|",
            "Jan|#NULL!|100.00%|800.00%|",
            "Feb|#NULL!|100.00%|#NULL!|",
            "Aug|#NULL!|100.00%|#NULL!|",
            "Grand Total|228.57%|100.00%|114.29%|"
        ]
    );
    assert_eq!(
        show(
            PivotShow::Difference,
            "Years (Date)",
            PivotNeighbour::Previous
        )[3..],
        [
            "Jan||1|7|",
            "Feb||2|-2|",
            "Aug||4|-4|",
            "Grand Total||-9|1|"
        ]
    );
    let running = show(
        PivotShow::RunningTotal,
        "Months (Date)",
        PivotNeighbour::Previous,
    );
    assert_eq!(
        running[2..],
        [
            "(blank)|16|||16",
            "Jan|16|1|8|25",
            "Feb|16|3|8|27",
            "Aug|16|7|8|31",
            "Grand Total||||"
        ]
    );
    let share = show(
        PivotShow::PercentOfRunningTotal,
        "Months (Date)",
        PivotNeighbour::Previous,
    );
    assert_eq!(share[4], "Feb|100.00%|42.86%|100.00%|87.10%");
    // Такого года в данных нет.
    let none = show(PivotShow::Percent, "Years (Date)", item(1999.0));
    assert!(none[3].starts_with("Jan|#N/A|#N/A"));

    // Доля родительской группы: месяц в своём году, год в общем итоге.
    edit(
        &mut book,
        &[PivotEdit::Axes {
            rows: vec![years, months],
            columns: vec![],
            pages: vec![],
        }],
    );
    let (_, own) = pivot(&book, 0);
    let mut value = own.values[0].clone();
    value.show = PivotShow::PercentOfParentRow;
    edit(&mut book, &[PivotEdit::Values(vec![value.clone()])]);
    assert_eq!(
        lines(&book, 0)[3..],
        [
            "2024|22.58%",
            "Jan|14.29%",
            "Feb|28.57%",
            "Aug|57.14%",
            "2025|25.81%",
            "Jan|100.00%",
            "Grand Total|100.00%"
        ]
    );
    value.show = PivotShow::Difference;
    assert!(
        book.edit_pivot(own.id, &[PivotEdit::Values(vec![value])])
            .is_err()
    );
}

/// Несколько функций дают строку каждой под группой, одна стоит в заголовке.
#[test]
fn group_totals_use_their_own_functions() {
    use ro_sheets::PivotTotal;
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City", "Date"]);
    let (_, own) = pivot(&book, 0);
    let (date, city) = (own.field("Date").unwrap(), own.field("City").unwrap());
    let totals = |totals: &[PivotTotal]| PivotEdit::Subtotals {
        field: city,
        totals: totals.to_vec(),
    };
    // Порядок функций всегда как в Excel, повтор не нужен.
    let chosen = [PivotTotal::Average, PivotTotal::Sum, PivotTotal::Average];
    edit(&mut book, &[totals(&chosen)]);
    let shown = lines(&book, 0);
    assert!(shown.contains(&"Omsk|".to_owned()), "{shown:#?}");
    let at = shown.iter().position(|line| line == "Omsk Sum|11").unwrap();
    assert!(shown[at + 1].starts_with("Omsk Average|3.66"), "{shown:#?}");
    assert!(shown.contains(&"Tver Average|10".to_owned()), "{shown:#?}");
    assert_eq!(shown.last().unwrap(), "Grand Total|31");

    // У группы без обычного итога функция листа его не находит.
    let (home, own) = pivot(&book, 0);
    let title = book.book.sheet(home).unwrap().name.clone();
    let free = CellKey::new(sheet, Cell::new(20, 0));
    let corner = own.range.start;
    let formula = format!("=GETPIVOTDATA(\"Sum\",{title}!{corner},\"City\",\"Omsk\")");
    book.book.enter_formula(free, &formula).expect("формула");
    let found = |book: &mut Workbook| {
        book.publish_pivots();
        book.book.recalculate();
        book.shown(free, Language::English).text
    };
    assert_eq!(found(&mut book), "#REF!");

    edit(&mut book, &[totals(&[PivotTotal::Max])]);
    let shown = lines(&book, 0);
    assert!(shown.contains(&"Omsk|8".to_owned()), "{shown:#?}");
    assert_eq!(found(&mut book), "8");
    edit(&mut book, &[PivotEdit::Form(PivotForm::Tabular)]);
    let shown = lines(&book, 0);
    assert!(shown.contains(&"Omsk Max||8".to_owned()), "{shown:#?}");

    // На столбцах у каждой функции свой столбец.
    edit(
        &mut book,
        &[
            PivotEdit::Axes {
                rows: vec![],
                columns: vec![city, date],
                pages: vec![],
            },
            totals(&[PivotTotal::Min, PivotTotal::Count]),
        ],
    );
    let shown = lines(&book, 0).join("\n");
    assert!(shown.contains("Omsk Count|Omsk Min"), "{shown}");
    edit(&mut book, &[totals(&[])]);
    let shown = lines(&book, 0).join("\n");
    assert!(shown.contains("Omsk Total"), "{shown}");
}

/// Разные функции строки и столбца вместе не считаются, одинаковые считаются.
#[test]
fn crossing_group_totals_need_the_same_function() {
    use ro_sheets::PivotTotal;
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    edit(
        &mut book,
        &[PivotEdit::Group {
            field: 0,
            parts: vec![DatePart::Years, DatePart::Quarters, DatePart::Months],
        }],
    );
    let (_, own) = pivot(&book, 0);
    let named = |name: &str| own.field(name).unwrap();
    let (years, months) = (named("Years (Date)"), named("Months (Date)"));
    let (quarters, city) = (named("Quarters (Date)"), named("City"));
    let totals = |field: usize, total: PivotTotal| PivotEdit::Subtotals {
        field,
        totals: vec![total],
    };
    let mut check = |second: PivotTotal| {
        edit(
            &mut book,
            &[
                PivotEdit::Axes {
                    rows: vec![city, quarters],
                    columns: vec![years, months],
                    pages: vec![],
                },
                totals(city, PivotTotal::Max),
                totals(years, second),
            ],
        );
        let shown = lines(&book, 0);
        let title = format!("2024 {}", second.title().get(Language::English));
        let column = shown.iter().find_map(|line| {
            let mut cells = line.split('|');
            cells.position(|cell| cell == title)
        });
        let line = shown.iter().find(|line| line.starts_with("Omsk|"));
        let line = line.unwrap().split('|').nth(column.unwrap());
        line.unwrap().to_owned()
    };
    assert_eq!(check(PivotTotal::Max), "2");
    assert_eq!(check(PivotTotal::Min), "");
}

/// Несколько значений друг под другом: у группы заголовок без чисел, итоги
/// групп и всей сводной повторяются для каждого значения.
#[test]
fn values_stand_one_below_another() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City"]);
    let (_, own) = pivot(&book, 0);
    let mut count = own.values[0].clone();
    count.total = ro_sheets::PivotTotal::Count;
    count.name = "N".to_owned();
    let values = vec![own.values[0].clone(), count];
    edit(
        &mut book,
        &[PivotEdit::Values(values), PivotEdit::ValuesOnRows(true)],
    );
    let name = &own.values[0].name;
    let shown = lines(&book, 0);
    let wanted = [
        "Row Labels|".to_owned(),
        "Omsk|".to_owned(),
        format!("{name}|11"),
        "N|3".to_owned(),
        "Tver|".to_owned(),
        format!("{name}|20"),
        "N|2".to_owned(),
        format!("Total {name}|31"),
        "Total N|5".to_owned(),
    ];
    assert_eq!(shown, wanted);

    // В табличной форме у названий значений свой столбец.
    edit(&mut book, &[PivotEdit::Form(PivotForm::Tabular)]);
    let shown = lines(&book, 0);
    assert_eq!(shown[0], "City|Values|");
    assert_eq!(shown[1..3], [format!("Omsk|{name}|11"), "|N|3".to_owned()]);

    // Формула листа находит значение по строке.
    let (home, own) = pivot(&book, 0);
    let title = book.book.sheet(home).unwrap().name.clone();
    let corner = own.range.start;
    let key = CellKey::new(sheet, Cell::new(20, 0));
    let formula = format!("=GETPIVOTDATA(\"N\",{title}!{corner},\"City\",\"Tver\")");
    book.book.enter_formula(key, &formula).expect("формула");
    book.publish_pivots();
    book.book.recalculate();
    assert_eq!(book.shown(key, Language::English).text, "2");

    // Итог внешней группы стоит под ней, по строке на значение.
    let date = own.field("Date").unwrap();
    let city = own.field("City").unwrap();
    edit(
        &mut book,
        &[
            PivotEdit::Form(PivotForm::Compact),
            PivotEdit::Axes {
                rows: vec![city, date],
                columns: vec![],
                pages: vec![],
            },
        ],
    );
    let shown = lines(&book, 0);
    let at = shown
        .iter()
        .position(|line| *line == format!("Omsk {name}|11"));
    assert_eq!(shown[at.unwrap() + 1], "Omsk N|3");
    edit(&mut book, &[PivotEdit::ValuesOnRows(false)]);
    assert!(lines(&book, 0)[0].contains("|N"));
}

/// Условие оставляет часть групп, а итоги считаются без остальных.
#[test]
fn groups_are_filtered_by_conditions() {
    use ro_sheets::{PivotRule, PivotTest, PivotTop};
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City"]);
    let (_, own) = pivot(&book, 0);
    let city = own.field("City").unwrap();
    let date = own.field("Date").unwrap();
    let rule = |field: usize, rule: PivotRule| PivotEdit::Rule {
        field,
        rule: Some(rule),
    };
    let top = |count: f64, is_bottom: bool| PivotRule::Top {
        value: 0,
        count,
        unit: PivotTop::Items,
        is_bottom,
    };
    // Omsk 11, Tver 20.
    edit(&mut book, &[rule(city, top(1.0, false))]);
    assert_eq!(lines(&book, 0)[1..], ["Tver|20", "Grand Total|20"]);
    edit(&mut book, &[rule(city, top(1.0, true))]);
    assert_eq!(lines(&book, 0)[1..], ["Omsk|11", "Grand Total|11"]);
    let label = PivotRule::Label {
        test: PivotTest::Contains,
        first: "VE".to_owned(),
        second: String::new(),
    };
    edit(&mut book, &[rule(city, label)]);
    assert_eq!(lines(&book, 0)[1..], ["Tver|20", "Grand Total|20"]);
    let value = PivotRule::Value {
        value: 0,
        test: PivotTest::Between,
        first: 15.0,
        second: 5.0,
    };
    edit(&mut book, &[rule(city, value)]);
    assert_eq!(lines(&book, 0)[1..], ["Omsk|11", "Grand Total|11"]);

    // Внутреннее поле отбирается в каждой внешней группе отдельно.
    edit(
        &mut book,
        &[
            PivotEdit::Rule {
                field: city,
                rule: None,
            },
            PivotEdit::Axes {
                rows: vec![city, date],
                columns: vec![],
                pages: vec![],
            },
            rule(date, top(1.0, false)),
        ],
    );
    let shown = lines(&book, 0);
    assert!(shown.contains(&"Omsk|8".to_owned()), "{shown:#?}");
    assert!(shown.contains(&"Tver|16".to_owned()), "{shown:#?}");
    assert_eq!(shown.last().unwrap(), "Grand Total|24");

    let first = book.date_of("2025-01-01").unwrap();
    let after = PivotRule::Date {
        test: PivotTest::GreaterEqual,
        first,
        second: 0.0,
    };
    edit(&mut book, &[rule(date, after)]);
    assert_eq!(lines(&book, 0).last().unwrap(), "Grand Total|8");
    // Отрезок времени считается от сегодняшнего дня.
    book.book.environment.now = book.date_of("2025-02-10").unwrap() + 0.5;
    let period = |unit: PeriodUnit, shift: i8| {
        rule(date, PivotRule::Period(PivotPeriod::Near { unit, shift }))
    };
    edit(&mut book, &[period(PeriodUnit::Month, -1)]);
    assert_eq!(lines(&book, 0).last().unwrap(), "Grand Total|8");
    edit(&mut book, &[period(PeriodUnit::Year, -1)]);
    assert_eq!(lines(&book, 0).last().unwrap(), "Grand Total|7");
    let quarter = PivotRule::Period(PivotPeriod::Quarter(1));
    edit(&mut book, &[rule(date, quarter.clone())]);
    assert_eq!(lines(&book, 0).last().unwrap(), "Grand Total|11");
    let id = pivot(&book, 0).1.id;
    assert!(book.edit_pivot(id, &[rule(city, quarter)]).is_err());
    // Без значения условие по итогу теряет смысл и уходит.
    edit(
        &mut book,
        &[rule(date, top(1.0, false)), PivotEdit::Values(vec![])],
    );
    assert_eq!(pivot(&book, 0).1.fields[date].rule, None);
    let (_, own) = pivot(&book, 0);
    let wrong = rule(city, top(1.0, false));
    assert!(book.edit_pivot(own.id, &[wrong]).is_err());
}

/// Числа складываются в диапазоны на месте своего столбца, а итог считается по
/// самим числам.
#[test]
fn numbers_are_put_into_ranges() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Sum"]);
    let (_, own) = pivot(&book, 0);
    let sum = own.field("Sum").unwrap();
    let ranges = |start: Option<f64>, end: Option<f64>, step: f64| PivotEdit::Ranges {
        field: sum,
        steps: Some((start, end, step)),
    };
    // 1, 2, 4, 8 и 16. Последний диапазон кончается на границе и включает её:
    // так подписаны группы в книге Excel.
    edit(&mut book, &[ranges(None, None, 5.0)]);
    let wanted = ["1-5|7", "6-10|8", "11-16|16", "Grand Total|31"];
    assert_eq!(lines(&book, 0)[1..], wanted);
    edit(&mut book, &[ranges(Some(2.0), Some(10.0), 4.0)]);
    let wanted = [
        "<2 or (blank)|1",
        "2-5|6",
        "6-10|8",
        ">10|16",
        "Grand Total|31",
    ];
    assert_eq!(lines(&book, 0)[1..], wanted);

    // Границы по данным следуют за новыми значениями.
    edit(&mut book, &[ranges(None, None, 10.0)]);
    let key = CellKey::new(sheet, Cell::new(5, 2));
    let operation = Operation::SetCell {
        key,
        content: Content::Value(Value::Number(25.0)),
    };
    book.apply(&operation).unwrap();
    edit(&mut book, &[PivotEdit::Refresh]);
    assert_eq!(
        lines(&book, 0)[1..],
        ["1-10|15", "21-30|25", "Grand Total|40"]
    );

    let none = PivotEdit::Ranges {
        field: sum,
        steps: None,
    };
    edit(&mut book, &[none]);
    assert_eq!(lines(&book, 0).len(), 7);
    let (_, own) = pivot(&book, 0);
    let wrong = |field: &str, step: f64| {
        let field = own.field(field).unwrap();
        let steps = Some((None, None, step));
        book.edit_pivot(own.id, &[PivotEdit::Ranges { field, steps }])
            .is_err()
    };
    assert!(wrong("City", 1.0) && wrong("Date", 1.0) && wrong("Sum", 0.0));
}

/// Даты складываются в недели на месте самого поля, дни и время — в отдельные
/// поля.
#[test]
fn dates_are_put_into_weeks_and_days() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["Date"]);
    let (_, own) = pivot(&book, 0);
    let (id, field) = (own.id, own.field("Date").unwrap());
    let total = |book: &Workbook| lines(book, 0).last().unwrap().clone();
    let all = total(&book);
    let weeks = |step: f64| PivotEdit::Ranges {
        field,
        steps: Some((None, None, step)),
    };
    edit(&mut book, &[weeks(7.0)]);
    let shown = lines(&book, 0);
    // Пустая дата стоит первой, как и в группах по годам.
    assert_eq!(
        shown[1..4],
        [
            "(blank)|16",
            "1/15/2024 - 1/21/2024|1",
            "2/12/2024 - 2/18/2024|2"
        ]
    );
    assert_eq!(total(&book), all);
    // Вместе с годами такие группы не ставятся, их сначала снимают.
    let parts = |parts: &[DatePart]| PivotEdit::Group {
        field,
        parts: parts.to_vec(),
    };
    assert!(book.edit_pivot(id, &[parts(&[DatePart::Years])]).is_err());
    assert!(book.edit_pivot(id, &[weeks(2.5)]).is_err());
    // Столбец стал шире вместе с подписями.
    let (home, own) = pivot(&book, 0);
    let layout = book.layout(home).unwrap();
    let wide = layout.width(own.range.start.column);
    assert!(wide > 120.0, "{wide}");
    let none = PivotEdit::Ranges { field, steps: None };
    edit(&mut book, &[none]);
    edit(&mut book, &[parts(&[DatePart::Months, DatePart::Days])]);
    assert!(book.edit_pivot(id, &[weeks(7.0)]).is_err());
    let (_, own) = pivot(&book, 0);
    assert_eq!(own.parts_of(field), [DatePart::Days, DatePart::Months]);
    assert_eq!(own.rows.len(), 2);
    assert_eq!(total(&book), all);
}

/// Выделенные подписи собираются в группу, группы разбираются и переименовываются.
#[test]
fn items_are_joined_by_hand() {
    let (mut book, sheet) = sample();
    for (row, city) in [(2, "Tula"), (4, "Omsk")] {
        let operation = Operation::SetCell {
            key: CellKey::new(sheet, Cell::new(row, 1)),
            content: Content::Value(Value::text(city)),
        };
        book.apply(&operation).unwrap();
    }
    add(&mut book, sheet, &["City"]);
    let wanted = ["Omsk|9", "Tula|2", "Tver|20", "Grand Total|31"];
    assert_eq!(lines(&book, 0)[1..], wanted);
    let (_, own) = pivot(&book, 0);
    let id = own.id;
    let city = own.field("City").unwrap();
    let corner = own.range.start;
    let area = |from: u32, to: u32| Range {
        start: Cell::new(corner.row + from, corner.column),
        end: Cell::new(corner.row + to, corner.column),
    };
    // Подписи под заголовком: вторая и третья.
    let (field, items) = own.labels_in(area(2, 3)).unwrap();
    assert_eq!((field, items.len()), (city, 2));
    let values = |own: &PivotTable, field: usize, items: &[usize]| -> Vec<Value> {
        let items = items
            .iter()
            .map(|at| own.fields[field].items[*at].value.clone());
        items.collect()
    };
    let join = |field: usize, items: Vec<Value>, name: Option<&str>| PivotEdit::Join {
        field,
        items,
        name: name.map(str::to_owned),
    };
    let chosen = values(&own, field, &items);
    edit(&mut book, &[join(field, chosen.clone(), None)]);
    let wanted = [
        "Group1|22",
        "Tula|2",
        "Tver|20",
        "Omsk|9",
        "Omsk|9",
        "Grand Total|31",
    ];
    assert_eq!(lines(&book, 0)[1..], wanted);
    let (_, own) = pivot(&book, 0);
    let groups = own.field("City2").unwrap();
    assert_eq!(own.rows, [groups, city]);

    // Между группами стоят их значения, выбирается внешнее поле.
    let (field, items) = own.labels_in(area(1, 5)).unwrap();
    assert_eq!((field, items.len()), (groups, 2));

    // Имя группы меняется, занятое не подходит.
    let first = vec![Value::text("group1")];
    assert!(
        book.edit_pivot(id, &[join(groups, first.clone(), Some("omsk"))])
            .is_err()
    );
    edit(&mut book, &[join(groups, first, Some("West"))]);
    assert_eq!(lines(&book, 0)[3], "West|22");
    // Одиночного значения для группы мало, дат — тоже.
    assert!(
        book.edit_pivot(id, &[join(city, vec![Value::text("Omsk")], None)])
            .is_err()
    );
    let date = own.field("Date").unwrap();
    assert!(book.edit_pivot(id, &[join(date, chosen, None)]).is_err());

    // Без групп поле уходит, сводная становится прежней.
    let release = PivotEdit::Release {
        field: groups,
        items: vec![Value::text("West")],
    };
    edit(&mut book, &[release]);
    let (_, own) = pivot(&book, 0);
    assert_eq!(
        (own.field("City2"), own.rows.as_slice()),
        (None, &[city][..])
    );
    assert_eq!(
        lines(&book, 0)[1..],
        ["Omsk|9", "Tula|2", "Tver|20", "Grand Total|31"]
    );
}

/// Итоги групп переходят под группы, внешние подписи повторяются в строках.
#[test]
fn group_totals_go_below_and_labels_repeat() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City", "Sum"]);
    let shown = |book: &Workbook| lines(book, 0)[1..].to_vec();
    let above = [
        "Omsk|11",
        "1|1",
        "2|2",
        "8|8",
        "Tver|20",
        "4|4",
        "16|16",
        "Grand Total|31",
    ];
    assert_eq!(shown(&book), above);
    edit(&mut book, &[PivotEdit::SubtotalsBelow(true)]);
    let below = [
        "Omsk|",
        "1|1",
        "2|2",
        "8|8",
        "Omsk Total|11",
        "Tver|",
        "4|4",
        "16|16",
        "Tver Total|20",
        "Grand Total|31",
    ];
    assert_eq!(shown(&book), below);

    let edits = [
        PivotEdit::Form(PivotForm::Tabular),
        PivotEdit::RepeatLabels(true),
    ];
    edit(&mut book, &edits);
    let repeated = [
        "Omsk|1|1",
        "Omsk|2|2",
        "Omsk|8|8",
        "Omsk Total||11",
        "Tver|4|4",
        "Tver|16|16",
        "Tver Total||20",
        "Grand Total||31",
    ];
    assert_eq!(shown(&book), repeated);
    // В сжатой форме повторять нечего, итоги возвращаются в заголовки.
    let edits = [
        PivotEdit::Form(PivotForm::Compact),
        PivotEdit::SubtotalsBelow(false),
    ];
    edit(&mut book, &edits);
    assert_eq!(shown(&book), above);
}

/// Подписи объединяются так же, как в книге, которую сохранил Excel: группа —
/// вниз до своего итога, итоги — вправо, заголовки столбцов — над значениями.
#[test]
fn labels_are_merged_like_in_excel() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City", "Sum"]);
    let (home, own) = pivot(&book, 0);
    let corner = own.range.start;
    let merged = |book: &Workbook| {
        let layout = book.layout(home).unwrap();
        let place = |cell: Cell| (cell.row - corner.row, cell.column - corner.column);
        let mut all: Vec<_> = layout
            .merged
            .iter()
            .map(|own| (place(own.start), place(own.end)))
            .collect();
        all.sort_unstable();
        all
    };
    let edits = [
        PivotEdit::Form(PivotForm::Tabular),
        PivotEdit::MergeLabels(true),
    ];
    edit(&mut book, &edits);
    let wanted = [
        ((1, 0), (3, 0)),
        ((4, 0), (4, 1)),
        ((5, 0), (6, 0)),
        ((7, 0), (7, 1)),
        ((8, 0), (8, 1)),
    ];
    assert_eq!(merged(&book), wanted);
    let label = CellKey::new(home, Cell::new(corner.row + 1, corner.column));
    assert_eq!(book.format(label).vertical, VerticalAlign::Center);
    // Повторное обновление объединения не удваивает, снятие их убирает.
    edit(&mut book, &[PivotEdit::Refresh]);
    assert_eq!(merged(&book), wanted);
    edit(&mut book, &[PivotEdit::MergeLabels(false)]);
    assert!(merged(&book).is_empty());
    assert_eq!(book.format(label).vertical, VerticalAlign::Bottom);

    // Имя группы столбцов стоит над двумя значениями, общий итог — на обе строки.
    let (_, own) = pivot(&book, 0);
    let (city, sum) = (own.field("City").unwrap(), own.field("Sum").unwrap());
    let mut second = own.values[0].clone();
    second.name = "Count".to_owned();
    second.total = ro_sheets::PivotTotal::Count;
    let edits = [
        PivotEdit::Values(vec![own.values[0].clone(), second]),
        PivotEdit::Axes {
            rows: vec![sum],
            columns: vec![city],
            pages: vec![],
        },
        PivotEdit::MergeLabels(true),
    ];
    edit(&mut book, &edits);
    let wanted = [
        ((1, 1), (1, 2)),
        ((1, 3), (1, 4)),
        ((1, 5), (2, 5)),
        ((1, 6), (2, 6)),
    ];
    assert_eq!(merged(&book), wanted);

    // Удалённая сводная забирает объединения с собой.
    edit(&mut book, &[PivotEdit::MergeLabels(true)]);
    let (_, own) = pivot(&book, 0);
    let removed = book.remove_pivot(own.id).unwrap();
    apply(&mut book, &removed);
    assert!(book.layout(home).unwrap().merged.is_empty());
}

/// Пробел в конце заголовка — часть имени: после обновления поле остаётся на
/// месте вместе со своими итогами.
#[test]
fn spaces_around_a_header_are_kept() {
    let (mut book, sheet) = sample();
    let operation = Operation::SetCell {
        key: CellKey::new(sheet, Cell::new(0, 2)),
        content: Content::Value(Value::text("Sum ")),
    };
    book.apply(&operation).unwrap();
    // Формат ячейки заголовка имени не меняет.
    let header = ro_sheets::Selection::cell(CellKey::new(sheet, Cell::new(0, 1)));
    let number = ro_sheets::NumberFormat::new("_-* #,##0_-;_-* \\-_-;_-@_-");
    let styled = book
        .restyle(&header, |format| format.number = number.clone())
        .unwrap();
    apply(&mut book, &styled);
    add(&mut book, sheet, &["City"]);
    let (_, own) = pivot(&book, 0);
    assert_eq!(own.fields[1].name, "City");
    let known = lines(&book, 0);
    assert_eq!(own.fields[2].name, "Sum ");
    assert_eq!(own.field("sum"), Some(2));
    edit(&mut book, &[PivotEdit::Refresh]);
    assert_eq!(lines(&book, 0), known);
    assert_eq!(pivot(&book, 0).1.values.len(), own.values.len());
}

/// Доля группы без чисел — ноль, а не пустая ячейка.
#[test]
fn a_share_of_an_empty_group_is_zero() {
    let (mut book, sheet) = sample();
    for row in [3, 5] {
        let operation = Operation::SetCell {
            key: CellKey::new(sheet, Cell::new(row, 2)),
            content: Content::Value(Value::Blank),
        };
        book.apply(&operation).unwrap();
    }
    add(&mut book, sheet, &["City"]);
    assert_eq!(lines(&book, 0)[1..], ["Omsk|11", "Tver|", "Grand Total|11"]);
    let (_, own) = pivot(&book, 0);
    let share = ro_sheets::PivotValue {
        show: ro_sheets::PivotShow::PercentOfColumn,
        ..own.values[0].clone()
    };
    edit(&mut book, &[PivotEdit::Values(vec![share])]);
    let (home, own) = pivot(&book, 0);
    let at = Cell::new(own.range.start.row + 2, own.range.start.column + 1);
    assert_eq!(book.book.value(CellKey::new(home, at)), Value::Number(0.0));
}

/// Равные итоги делят место, следующее место за ними не пропускается. Доля
/// группы считается от итога выбранного поля.
#[test]
fn ranks_share_a_place_and_parents_give_shares() {
    use ro_sheets::{PivotBase, PivotNeighbour, PivotShow, PivotValue};
    let (mut book, sheet) = sample();
    // Суммы 1, 2, 4, 4 и 16.
    let operation = Operation::SetCell {
        key: CellKey::new(sheet, Cell::new(4, 2)),
        content: Content::Value(Value::Number(4.0)),
    };
    book.apply(&operation).unwrap();
    let name = Operation::SetCell {
        key: CellKey::new(sheet, Cell::new(4, 1)),
        content: Content::Value(Value::text("Tula")),
    };
    book.apply(&name).unwrap();
    add(&mut book, sheet, &["City", "Date"]);
    let (_, own) = pivot(&book, 0);
    let (city, date) = (own.field("City").unwrap(), own.field("Date").unwrap());
    let show = |show: PivotShow| {
        PivotEdit::Values(vec![PivotValue {
            show,
            base: Some(PivotBase {
                field: "City".to_owned(),
                item: PivotNeighbour::Previous,
            }),
            ..own.values[0].clone()
        }])
    };
    let axes = |rows: Vec<usize>| PivotEdit::Axes {
        rows,
        columns: vec![],
        pages: vec![],
    };
    edit(
        &mut book,
        &[axes(vec![city]), show(PivotShow::RankDescending)],
    );
    // Омск 3, Тула 4, Тверь 20.
    let wanted = ["Omsk|3", "Tula|2", "Tver|1", "Grand Total|"];
    assert_eq!(lines(&book, 0)[1..], wanted);
    edit(&mut book, &[axes(vec![date])]);
    let (_, now) = pivot(&book, 0);
    let by_date = PivotEdit::Values(vec![PivotValue {
        show: PivotShow::RankAscending,
        base: Some(PivotBase {
            field: "Date".to_owned(),
            item: PivotNeighbour::Previous,
        }),
        ..now.values[0].clone()
    }]);
    edit(&mut book, &[by_date]);
    let shown = lines(&book, 0);
    let ranks: Vec<&str> = shown[1..]
        .iter()
        .map(|own| own.rsplit('|').next().unwrap())
        .collect();
    assert_eq!(ranks, ["1", "2", "3", "3", "4", ""]);

    edit(
        &mut book,
        &[axes(vec![city, date]), show(PivotShow::PercentOfParent)],
    );
    let (home, own) = pivot(&book, 0);
    let share = |row: u32| {
        let at = Cell::new(own.range.start.row + row, own.range.start.column + 1);
        book.book.value(CellKey::new(home, at))
    };
    // Омск целиком, затем 1 и 2 из 3. Общий итог ни в какую группу не входит.
    let third = |own: f64| Value::Number(own / 3.0);
    assert_eq!(
        [share(1), share(2), share(3)],
        [third(3.0), third(1.0), third(2.0)]
    );
    let last = own.range.rows() - 1;
    assert_eq!(share(last), Value::Blank);
}

/// Вместо пустого итога стоит заданный текст, число остаётся числом.
#[test]
fn empty_totals_show_the_chosen_text() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City"]);
    let (_, own) = pivot(&book, 0);
    let (city, sum) = (own.field("City").unwrap(), own.field("Sum").unwrap());
    let axes = PivotEdit::Axes {
        rows: vec![sum],
        columns: vec![city],
        pages: vec![],
    };
    edit(&mut book, &[axes, PivotEdit::Blank(Some("0".to_owned()))]);
    let shown = lines(&book, 0);
    assert_eq!(shown[2], "1|1|0|1");
    let (home, own) = pivot(&book, 0);
    let at = |row: u32, column: u32| {
        let start = own.range.start;
        CellKey::new(home, Cell::new(start.row + row, start.column + column))
    };
    assert_eq!(book.book.value(at(2, 2)), Value::Number(0.0));
    edit(&mut book, &[PivotEdit::Blank(Some("нет".to_owned()))]);
    assert_eq!(lines(&book, 0)[2], "1|1|нет|1");
    edit(&mut book, &[PivotEdit::Blank(None)]);
    assert_eq!(lines(&book, 0)[2], "1|1||1");

    // Заголовок группы, под которой стоит её итог, остаётся пустым.
    let axes = PivotEdit::Axes {
        rows: vec![city, sum],
        columns: vec![],
        pages: vec![],
    };
    let edits = [
        axes,
        PivotEdit::SubtotalsBelow(true),
        PivotEdit::Blank(Some("0".to_owned())),
    ];
    edit(&mut book, &edits);
    assert_eq!(lines(&book, 0)[1], "Omsk|");
}

/// Когда на строках стоят только значения, их имена пишутся слева.
#[test]
fn values_alone_on_rows_have_names() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City"]);
    let (_, own) = pivot(&book, 0);
    let mut second = own.values[0].clone();
    second.name = "Count".to_owned();
    second.total = ro_sheets::PivotTotal::Count;
    let edits = [
        PivotEdit::Axes {
            rows: vec![],
            columns: vec![],
            pages: vec![],
        },
        PivotEdit::Values(vec![own.values[0].clone(), second]),
        PivotEdit::ValuesOnRows(true),
    ];
    edit(&mut book, &edits);
    assert_eq!(lines(&book, 0), ["Values|", "Sum of Sum|31", "Count|5"]);
}

/// Месяцы стоят по календарю, если других подписей среди них нет.
#[test]
fn months_follow_the_calendar() {
    let order = |names: [&str; 5], orders: PivotOrder| {
        let (mut book, sheet) = sample();
        for (row, name) in (1..).zip(names) {
            let key = CellKey::new(sheet, Cell::new(row, 1));
            let value = match name {
                "" => Value::Blank,
                _ => Value::text(name),
            };
            let operation = Operation::SetCell {
                key,
                content: Content::Value(value),
            };
            book.apply(&operation).expect("ячейка");
        }
        add(&mut book, sheet, &["City"]);
        let (_, own) = pivot(&book, 0);
        let field = own.rows[0];
        edit(
            &mut book,
            &[PivotEdit::Order {
                field,
                order: orders,
            }],
        );
        let own = lines(&book, 0);
        let names = own[1..own.len() - 1].iter();
        names
            .map(|own| own.split('|').next().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    };
    let up = PivotOrder::Ascending;
    assert_eq!(
        order(["April", "March", "January", "", "May"], up),
        ["January", "March", "April", "May", "(blank)"]
    );
    assert_eq!(
        order(["апр", "мар", "янв", "дек", "май"], PivotOrder::Descending),
        ["дек", "май", "апр", "мар", "янв"]
    );
    assert_eq!(
        order(["Apr", "June", "May", "Apr", "May"], up),
        ["Apr", "June", "May"]
    );
}

/// « Sum» и «Sum» — разные имена, как в Excel.
#[test]
fn a_space_makes_a_value_name_free() {
    let (mut book, sheet) = sample();
    add(&mut book, sheet, &["City"]);
    let (_, own) = pivot(&book, 0);
    let mut value = own.values[0].clone();
    value.name = "Sum".to_owned();
    let same = PivotEdit::Values(vec![value.clone()]);
    assert!(book.edit_pivot(own.id, &[same]).is_err());
    value.name = "Sum ".to_owned();
    edit(&mut book, &[PivotEdit::Values(vec![value])]);
    edit(&mut book, &[PivotEdit::Refresh]);
    assert_eq!(pivot(&book, 0).1.values[0].name, "Sum ");
}
