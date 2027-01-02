//! Power Query и модель данных поверх ячеек книги.

use ro_calc::{Cell, CellKey, Range, SheetId, Value};
use ro_i18n::{Language, Localize};
use ro_model::{Kpi, Measure, Relation, Report, ReportField, ReportValue, TableSource};
use ro_session::{Model as _, Session};
use ro_sheets::{
    Content, NoAccess, Operation, QueryAccess, Selection, SheetsTransaction, TableEdit, Workbook,
};

fn key(sheet: SheetId, address: &str) -> CellKey {
    CellKey::new(sheet, Cell::parse(address).expect("адрес"))
}

fn apply(book: &mut Workbook, edit: &SheetsTransaction) {
    for operation in &edit.operations {
        book.apply(operation).expect("операция");
    }
}

fn fill(book: &mut Workbook, sheet: SheetId, start: &str, rows: &[&[Value]]) {
    let start = Cell::parse(start).expect("адрес");
    for (row, line) in rows.iter().enumerate() {
        for (column, value) in line.iter().enumerate() {
            let cell = Cell::new(start.row + row as u32, start.column + column as u32);
            let operation = Operation::SetCell {
                key: CellKey::new(sheet, cell),
                content: Content::Value(value.clone()),
            };
            book.apply(&operation).expect("ячейка");
        }
    }
}

fn text(value: &str) -> Value {
    Value::text(value)
}

fn number(value: f64) -> Value {
    Value::Number(value)
}

/// Таблицы Sales и Products на одном листе.
fn sample() -> (Workbook, SheetId) {
    let mut book = Workbook::with_sheet("Data").expect("книга");
    book.book.environment.language = Language::English;
    let sheet = book.first_sheet().expect("лист");
    fill(
        &mut book,
        sheet,
        "A1",
        &[
            &[text("Id"), text("Qty")],
            &[number(1.0), number(10.0)],
            &[number(2.0), number(5.0)],
            &[number(1.0), number(7.0)],
        ],
    );
    fill(
        &mut book,
        sheet,
        "D1",
        &[
            &[text("Id"), text("Name"), text("Price")],
            &[number(1.0), text("Apple"), number(2.0)],
            &[number(2.0), text("Box"), number(3.0)],
        ],
    );
    for (range, name) in [("A1:B4", "Sales"), ("D1:F3", "Products")] {
        let range = Range::parse(range).expect("диапазон");
        let chosen = Selection {
            sheet,
            active: range.start,
            anchor: range.end,
        };
        let edit = book
            .add_table(&chosen, Some(name), Some(true), None)
            .expect("таблица");
        apply(&mut book, &edit);
    }
    (book, sheet)
}

const TOTALS: &str = "let
    Source = Excel.CurrentWorkbook(){[Name=\"Sales\"]}[Content],
    Grouped = Table.Group(Source, {\"Id\"}, {{\"Qty\", each List.Sum([Qty]), type number}})
in
    Grouped";

fn run_load(book: &mut Workbook, name: &str) -> ro_sheets::Loaded {
    let loaded = book
        .load_query(name, None, &NoAccess, &|| false)
        .expect("загрузка");
    apply(book, &loaded.edit);
    loaded
}

#[test]
fn a_query_is_loaded_and_refreshed_in_place() {
    let (mut book, data) = sample();
    let edit = book.set_query("Totals", TOTALS).expect("запрос");
    apply(&mut book, &edit);
    assert_eq!(
        book.query("totals").expect("запрос").steps,
        ["Source", "Grouped"]
    );

    let loaded = run_load(&mut book, "Totals");
    assert_eq!((loaded.rows, loaded.errors), (2, 0));
    let sheet = loaded.sheet;
    let at = |book: &Workbook, address: &str| book.book.view(key(sheet, address)).value;
    assert_eq!(at(&book, "A1"), text("Id"));
    assert_eq!(at(&book, "B2"), number(17.0));
    assert_eq!(at(&book, "B3"), number(5.0));
    let table = book.table("Totals").expect("таблица").table;
    assert_eq!(table.range, Range::parse("A1:B3").expect("диапазон"));

    // Источник вырос: таблица на листе растёт на том же месте.
    let edit = book
        .edit_table(
            "Sales",
            &TableEdit::Resize(Range::parse("A1:B5").expect("диапазон")),
        )
        .expect("размер");
    apply(&mut book, &edit);
    fill(&mut book, data, "A5", &[&[number(3.0), number(1.0)]]);
    let sheets = book.layouts.len();
    let loaded = run_load(&mut book, "Totals");
    assert_eq!((loaded.rows, loaded.sheet), (3, sheet));
    assert_eq!(book.layouts.len(), sheets);
    assert_eq!(at(&book, "B4"), number(1.0));
    let table = book.table("Totals").expect("таблица").table;
    assert_eq!(table.range, Range::parse("A1:B4").expect("диапазон"));

    // Источник уменьшился: лишние строки очищаются.
    let edit = book
        .edit_table(
            "Sales",
            &TableEdit::Resize(Range::parse("A1:B2").expect("диапазон")),
        )
        .expect("размер");
    apply(&mut book, &edit);
    run_load(&mut book, "Totals");
    assert_eq!(at(&book, "B2"), number(10.0));
    assert_eq!(at(&book, "A3"), Value::Blank);
}

#[test]
fn refresh_never_overwrites_foreign_cells() {
    let (mut book, data) = sample();
    let edit = book.set_query("Totals", TOTALS).expect("запрос");
    apply(&mut book, &edit);
    let loaded = run_load(&mut book, "Totals");
    fill(&mut book, loaded.sheet, "A4", &[&[text("note")]]);
    let edit = book
        .edit_table(
            "Sales",
            &TableEdit::Resize(Range::parse("A1:B5").expect("диапазон")),
        )
        .expect("размер");
    apply(&mut book, &edit);
    fill(&mut book, data, "A5", &[&[number(3.0), number(1.0)]]);
    let error = book
        .load_query("Totals", None, &NoAccess, &|| false)
        .expect_err("ячейка мешает");
    assert!(error.localize(Language::English).contains("A4"));
}

#[test]
fn loading_is_undone_in_one_step() {
    let (mut book, _) = sample();
    let edit = book.set_query("Totals", TOTALS).expect("запрос");
    apply(&mut book, &edit);
    let sources = book.sources.clone();
    let sheets = book.layouts.len();
    let loaded = book
        .load_query("Totals", Some("Report"), &NoAccess, &|| false)
        .expect("загрузка");
    let mut session = Session::new(book);
    session.commit(loaded.edit).expect("правка");
    assert!(session.model().table("Totals").is_some());
    assert!(session.undo());
    assert_eq!(session.model().layouts.len(), sheets);
    assert!(session.model().table("Totals").is_none());
    assert_eq!(session.model().sources, sources);
    assert!(session.redo());
    assert_eq!(session.model().load_of("Totals").as_deref(), Some("Totals"));
}

#[test]
fn queries_chain_and_refresh_together() {
    let (mut book, _) = sample();
    for (name, body) in [
        ("Totals", TOTALS),
        ("Large", "Table.SelectRows(Totals, each [Qty] > 6)"),
        (
            "FromSheet",
            "Table.RowCount(Excel.CurrentWorkbook(){[Name=\"Large\"]}[Content])",
        ),
    ] {
        let edit = book.set_query(name, body).expect("запрос");
        apply(&mut book, &edit);
    }
    for name in ["Totals", "Large", "FromSheet"] {
        run_load(&mut book, name);
    }
    let sheet = book.first_sheet().expect("лист");
    fill(&mut book, sheet, "B3", &[&[number(50.0)]]);
    let (edit, count) = book
        .refresh_queries(&NoAccess, &|| false)
        .expect("обновление");
    apply(&mut book, &edit);
    assert_eq!(count, 3);
    // Третий запрос читает таблицу листа, которую обновил второй.
    let table = book.table("FromSheet").expect("таблица").table;
    let cell = CellKey::new(table.sheet, table.data().start);
    assert_eq!(book.book.view(cell).value, number(2.0));
    let error = book
        .remove_query("Totals")
        .expect_err("запрос используется");
    assert!(error.localize(Language::English).contains("Large"));
}

#[test]
fn outside_sources_need_permission() {
    struct Files;
    impl QueryAccess for Files {
        fn read_file(&self, path: &str) -> Result<Vec<u8>, ro_mashup::Fault> {
            assert_eq!(path, "/data/a.csv");
            Ok(b"n\n5\n".to_vec())
        }
    }
    let (mut book, _) = sample();
    let text = "Table.PromoteHeaders(Csv.Document(File.Contents(\"/data/a.csv\")))";
    let edit = book.set_query("File", text).expect("запрос");
    apply(&mut book, &edit);
    let error = book
        .run_query("File", None, &NoAccess, &|| false)
        .expect_err("доступ закрыт");
    assert!(error.localize(Language::English).contains("not allowed"));
    let run = book
        .run_query("File", None, &Files, &|| false)
        .expect("файл разрешён");
    assert_eq!(run.grid.columns, ["n"]);
}

#[test]
fn errors_stay_in_cells_and_are_counted() {
    let (mut book, _) = sample();
    let text =
        "Table.TransformColumnTypes(#table({\"a\"}, {{\"1\"}, {\"x\"}}), {{\"a\", type number}})";
    let edit = book.set_query("Typed", text).expect("запрос");
    apply(&mut book, &edit);
    let run = book
        .run_query("Typed", None, &NoAccess, &|| false)
        .expect("ответ");
    assert_eq!(run.grid.errors, 1);
    let (row, column, message) = run.grid.first_error.expect("ошибка");
    assert_eq!((row, &*column), (2, "a"));
    assert!(message.contains('x'));
    assert!(book.set_query("Bad", "let a = in a").is_err());
}

fn with_model(book: &mut Workbook) {
    let relation = Relation {
        from: ("Sales".to_owned(), "Id".to_owned()),
        to: ("Products".to_owned(), "Id".to_owned()),
        is_active: true,
        both_ways: false,
    };
    let measure = Measure {
        name: "Revenue".to_owned(),
        table: "Sales".to_owned(),
        formula: "SUMX(Sales, Sales[Qty] * RELATED(Products[Price]))".to_owned(),
        format: "#,##0.00".to_owned(),
    };
    for name in ["Sales", "Products"] {
        let source = TableSource::Sheet(name.to_owned());
        let edit = book.set_model_table(name, source, None).expect("таблица");
        apply(book, &edit);
    }
    let edit = book.set_relation(relation).expect("связь");
    apply(book, &edit);
    let edit = book.set_measure("Revenue", Some(measure)).expect("мера");
    apply(book, &edit);
}

#[test]
fn the_model_reads_sheet_tables_and_builds_reports() {
    let (mut book, _) = sample();
    with_model(&mut book);
    let grid = book
        .run_dax(
            "SUMMARIZECOLUMNS(Products[Name], \"r\", [Revenue])",
            &NoAccess,
            &|| false,
        )
        .expect("ответ");
    assert_eq!(grid.columns, ["Name", "r"]);
    let values: Vec<_> = grid.rows.iter().map(|row| row[1].0.clone()).collect();
    assert_eq!(values, [number(34.0), number(15.0)]);

    let report = Report {
        rows: vec![ReportField {
            table: "Products".to_owned(),
            column: "Name".to_owned(),
        }],
        values: vec![ReportValue {
            name: "Revenue".to_owned(),
            formula: String::new(),
        }],
        ..Report::default()
    };
    let loaded = book
        .add_report("Report", &report, &NoAccess, &|| false)
        .expect("отчёт");
    apply(&mut book, &loaded.edit);
    let at = |address: &str| key(loaded.sheet, address);
    assert_eq!(book.book.view(at("A4")).value, text("Grand Total"));
    assert_eq!(book.book.view(at("B4")).value, number(49.0));
    assert_eq!(book.shown(at("B2"), Language::English).text, "34.00");
}

#[test]
fn the_model_accepts_queries_and_explains_mistakes() {
    let (mut book, _) = sample();
    with_model(&mut book);
    let edit = book.set_query("Totals", TOTALS).expect("запрос");
    apply(&mut book, &edit);
    let source = TableSource::Query("Totals".to_owned());
    let edit = book
        .set_model_table("Totals", source, None)
        .expect("таблица");
    apply(&mut book, &edit);
    let grid = book
        .run_dax("{SUM(Totals[Qty])}", &NoAccess, &|| false)
        .expect("ответ");
    assert_eq!(grid.rows[0][0].0, number(22.0));
    let source = TableSource::Sheet("Nope".to_owned());
    assert!(book.set_model_table("X", source, None).is_err());
    assert!(book.set_model_column("Sales", "C", Some("1 +")).is_err());
    let edit = book.remove_model_table("Products").expect("удаление");
    apply(&mut book, &edit);
    assert!(book.data_model().relations.is_empty());
    let error = book
        .run_dax("{[Revenue]}", &NoAccess, &|| false)
        .expect_err("таблицы нет");
    assert!(error.localize(Language::Russian).contains("Products"));
}

#[test]
fn a_report_is_refreshed_where_it_stands() {
    let (mut book, _) = sample();
    with_model(&mut book);
    let report = Report {
        rows: vec![ReportField {
            table: "Products".to_owned(),
            column: "Name".to_owned(),
        }],
        values: vec![ReportValue {
            name: "Revenue".to_owned(),
            formula: String::new(),
        }],
        ..Report::default()
    };
    let loaded = book
        .add_report("My report", &report, &NoAccess, &|| false)
        .expect("отчёт");
    apply(&mut book, &loaded.edit);
    let sheet = loaded.sheet;
    let area = book.data_model().reports[0].area.clone();
    assert_eq!(area, "My_report");
    let place = |address: &str| key(sheet, address);
    let shown = |book: &Workbook, address: &str| book.book.view(place(address)).value.clone();

    // Отчёт сдвинули на строку, заметка справа не входит в него.
    let edit = book
        .edit_structure(
            sheet,
            ro_calc::syntax::StructureEdit::InsertRows { at: 0, count: 1 },
        )
        .expect("вставка");
    apply(&mut book, &edit);
    let edit = book.set_value(place("D2"), text("note"));
    apply(&mut book, &edit);

    // Остаётся один товар: строк становится меньше.
    let only = Report {
        filters: vec![ro_model::ReportFilter {
            table: "Products".to_owned(),
            column: "Name".to_owned(),
            values: vec!["Apple".to_owned()],
        }],
        ..report
    };
    let before = shown(&book, "A5");
    assert_eq!(before, text("Grand Total"));
    let mut sources = (*book.sources).clone();
    sources.definition.reports[0].plan = only;
    let edit = SheetsTransaction::single(
        ro_i18n::Phrase::new("План", "Plan"),
        Operation::SetSources(sources.into()),
    );
    let full = book.clone();
    apply(&mut book, &edit);
    let (edit, done) = book
        .refresh_model(&NoAccess, &|| false)
        .expect("обновление");
    apply(&mut book, &edit);
    assert_eq!(done.reports, 1);
    assert_eq!(shown(&book, "A4"), text("Grand Total"));
    assert_eq!(shown(&book, "A5"), Value::Blank);
    assert_eq!(shown(&book, "D2"), text("note"));
    let (_, range) = book.report_area(&area).expect("место");
    assert_eq!((range.start.row, range.end.row), (1, 3));

    // Отчёт растёт обратно, но на пути чужая ячейка.
    let mut blocked = book.clone();
    let edit = blocked.set_value(place("B5"), number(1.0));
    apply(&mut blocked, &edit);
    let edit = SheetsTransaction::single(
        ro_i18n::Phrase::new("План", "Plan"),
        Operation::SetSources(full.sources.clone()),
    );
    apply(&mut blocked, &edit);
    apply(&mut book, &edit);
    let error = blocked
        .refresh_model(&NoAccess, &|| false)
        .expect_err("место занято");
    assert!(error.localize(Language::English).contains("B5"));
    let (edit, _) = book.refresh_model(&NoAccess, &|| false).expect("рост");
    apply(&mut book, &edit);
    assert_eq!(shown(&book, "B5"), number(49.0));
    assert_eq!(book.shown(place("B4"), Language::English).text, "15.00");

    // Без листа обновлять нечего.
    let edit = book.remove_sheet(sheet).expect("удаление листа");
    apply(&mut book, &edit);
    let (_, done) = book.refresh_model(&NoAccess, &|| false).expect("модель");
    assert_eq!(done.reports, 0);
}

const SOURCE: &str = "ThisWorkbookDataModel";

#[test]
fn cube_functions_read_the_model_and_survive_undo() {
    let (mut book, sheet) = sample();
    with_model(&mut book);
    let mut session = Session::new(book);
    let enter = |session: &mut Session<Workbook>, address: &str, formula: &str| {
        let formula = formula.replace("$M", &format!("\"{SOURCE}\""));
        let edit = session
            .model()
            .enter(key(sheet, address), &formula, Language::English)
            .expect("формула");
        session.commit(edit).expect("правка");
    };
    let shown = |session: &Session<Workbook>, address: &str| {
        session.model().book.view(key(sheet, address)).value.clone()
    };
    let set = "CUBESET($M,\"[Products].[Name].Children\",\"All items\",2,\"[Measures].[Revenue]\")";
    enter(&mut session, "H1", &format!("={set}"));
    enter(&mut session, "H2", "=CUBESETCOUNT(H1)");
    enter(&mut session, "H3", "=CUBERANKEDMEMBER($M,H1,G3)");
    enter(
        &mut session,
        "H4",
        "=CUBEVALUE($M,\"[Measures].[Revenue]\",H3)",
    );
    enter(
        &mut session,
        "H5",
        "=CUBEMEMBER($M,\"[Products].[Name].&[\"&G5&\"]\",\"Chosen\")",
    );
    enter(
        &mut session,
        "H6",
        "=CUBEVALUE($M,\"[Measures].[Revenue]\",H5)*2",
    );
    enter(
        &mut session,
        "H7",
        "=IFERROR(CUBEVALUE($M,\"[Measures].[Nope]\"),\"no\")",
    );
    enter(
        &mut session,
        "H8",
        "=CUBEMEMBERPROPERTY($M,H5,\"MEMBER_UNIQUE_NAME\")",
    );
    enter(
        &mut session,
        "H9",
        "=CUBEVALUE(\"Server\",\"[Measures].[Revenue]\")",
    );
    enter(&mut session, "G3", "1");
    enter(&mut session, "G5", "Box");
    // Пока модель не загружена, ответов нет.
    let view = session.model().book.view(key(sheet, "H4"));
    assert!(matches!(
        view.state,
        ro_calc::CalculationState::Unsupported(_)
    ));

    let (edit, done) = session
        .model()
        .refresh_model(&NoAccess, &|| false)
        .expect("модель");
    assert_eq!((done.reports, done.formulas), (0, 9));
    session.commit(edit).expect("правка");
    assert_eq!(shown(&session, "H1"), text("All items"));
    assert_eq!(shown(&session, "H2"), number(2.0));
    assert_eq!(shown(&session, "H3"), text("Apple"));
    assert_eq!(shown(&session, "H4"), number(34.0));
    assert_eq!(shown(&session, "H5"), text("Chosen"));
    assert_eq!(shown(&session, "H6"), number(30.0));
    assert_eq!(shown(&session, "H7"), text("no"));
    assert_eq!(shown(&session, "H8"), text("[Products].[Name].&[Box]"));
    let view = session.model().book.view(key(sheet, "H9"));
    assert!(matches!(
        view.state,
        ro_calc::CalculationState::Unsupported(_)
    ));

    // Ячейки-параметры действуют сразу, даже если подпись члена не меняется.
    enter(&mut session, "G3", "2");
    enter(&mut session, "G5", "Apple");
    assert_eq!(shown(&session, "H4"), number(15.0));
    assert_eq!(shown(&session, "H5"), text("Chosen"));
    assert_eq!(shown(&session, "H6"), number(68.0));
    enter(&mut session, "G3", "3");
    assert!(shown(&session, "H4").is_error());
    enter(&mut session, "G3", "2");

    // Данные листа модель видит после обновления.
    enter(&mut session, "B3", "50");
    assert_eq!(shown(&session, "H4"), number(15.0));
    let (edit, _) = session
        .model()
        .refresh_model(&NoAccess, &|| false)
        .expect("модель");
    session.commit(edit).expect("правка");
    assert_eq!(shown(&session, "H3"), text("Apple"));
    assert_eq!(shown(&session, "H4"), number(34.0));
    assert!(session.undo());
    assert_eq!(shown(&session, "H3"), text("Box"));
    assert_eq!(shown(&session, "H4"), number(15.0));
    assert!(session.redo());
    assert_eq!(shown(&session, "H4"), number(34.0));

    // Новая мера отключает прежний снимок, значения остаются.
    let edit = session.model().set_measure("Revenue", None).expect("мера");
    session.commit(edit).expect("правка");
    let view = session.model().book.view(key(sheet, "H4"));
    assert_eq!(view.value, number(34.0));
    assert!(matches!(
        view.state,
        ro_calc::CalculationState::Unsupported(_)
    ));
}

#[test]
fn a_kpi_is_read_by_cube_functions_and_reports() {
    let (mut book, sheet) = sample();
    with_model(&mut book);
    let kpi = |low, high| Kpi {
        measure: "revenue".to_owned(),
        goal: "20".to_owned(),
        low,
        high,
        is_lower_better: false,
        status: None,
    };
    assert!(book.set_kpi("Nope", Some(kpi(50, 100))).is_err());
    assert!(book.set_kpi("Revenue", Some(kpi(100, 50))).is_err());
    let edit = book.set_kpi("Revenue", Some(kpi(50, 100))).expect("KPI");
    apply(&mut book, &edit);
    let member = "\"[Products].[Name].&[Box]\"";
    for (address, formula) in [
        ("H1", format!("=CUBEKPIMEMBER(\"{SOURCE}\",\"Revenue\",3)")),
        ("H2", format!("=CUBEVALUE(\"{SOURCE}\",H1,{member})")),
        (
            "H3",
            format!("=CUBEVALUE(\"{SOURCE}\",CUBEKPIMEMBER(\"{SOURCE}\",\"Revenue\",2))"),
        ),
        ("H4", format!("=CUBEKPIMEMBER(\"{SOURCE}\",\"Revenue\",4)")),
    ] {
        let edit = book
            .enter(key(sheet, address), &formula, Language::English)
            .expect("формула");
        apply(&mut book, &edit);
    }
    let (edit, done) = book.refresh_model(&NoAccess, &|| false).expect("модель");
    apply(&mut book, &edit);
    assert_eq!((done.formulas, done.errors), (4, 1));
    let shown = |address: &str| book.book.view(key(sheet, address)).value.clone();
    assert_eq!(shown("H1"), text("Revenue Status"));
    // Выручка коробок 15 — это 75 % цели.
    assert_eq!(shown("H2"), number(0.0));
    assert_eq!(shown("H3"), number(20.0));
    assert_eq!(shown("H4"), Value::Error(ro_calc::ErrorKind::Na));

    let edit = book.set_measure("Revenue", None).expect("мера");
    apply(&mut book, &edit);
    assert!(book.data_model().kpis.is_empty());
}

fn model_pivot(book: &Workbook) -> (SheetId, ro_sheets::PivotTable) {
    let (sheet, own) = book.pivots().next().expect("сводная");
    (sheet, own.clone())
}

fn rows_of(book: &Workbook, sheet: SheetId, range: Range) -> Vec<String> {
    (range.start.row..=range.end.row)
        .map(|row| {
            let cells = (range.start.column..=range.end.column).map(|column| {
                let at = CellKey::new(sheet, Cell::new(row, column));
                book.shown(at, Language::English).text
            });
            cells.collect::<Vec<_>>().join("|")
        })
        .collect()
}

/// Сводная по модели: итоги считает мера, отбор и порядок работают как в
/// обычной, место отмечено именем книги.
#[test]
fn a_pivot_table_over_the_model_is_arranged_filtered_and_refreshed() {
    use ro_sheets::{PivotEdit, PivotOrder, PivotPlace, PivotSource, PivotSpec, PivotValueSpec};
    let (mut book, data) = sample();
    with_model(&mut book);
    let value = |field: &str| PivotValueSpec {
        field: field.to_owned(),
        ..PivotValueSpec::default()
    };
    let spec = PivotSpec {
        rows: vec!["Products[Name]".to_owned()],
        values: vec![value("[Revenue]"), value("Qty")],
        ..PivotSpec::default()
    };
    let add = |book: &Workbook| book.add_pivot(PivotSource::Model, PivotPlace::NewSheet, &spec);
    let error = add(&book).expect_err("данные не прочитаны");
    assert!(
        error
            .localize(Language::English)
            .contains("Refresh the model")
    );
    let (edit, _) = book.refresh_model(&NoAccess, &|| false).expect("модель");
    apply(&mut book, &edit);
    let edit = add(&book).expect("сводная");
    apply(&mut book, &edit);
    let (sheet, own) = model_pivot(&book);
    assert_eq!(
        rows_of(&book, sheet, own.range),
        [
            "Row Labels|Revenue|Sum of Qty",
            "Apple|34.00|17",
            "Box|15.00|5",
            "Grand Total|49.00|22"
        ]
    );
    let area = own.area.clone().expect("имя");
    assert_eq!(book.report_area(&area), Some((sheet, own.range)));

    // Меру нельзя поставить на ось, столбец — можно.
    let measure = own.field("[Revenue]").expect("мера");
    let axes = PivotEdit::Axes {
        rows: vec![measure],
        columns: vec![],
        pages: vec![],
    };
    assert!(book.edit_pivot(own.id, &[axes]).is_err());

    // Порядок по значению и отбор одного товара. Итог тоже только по нему.
    let order = PivotEdit::Order {
        field: own.rows[0],
        order: PivotOrder::ByValue {
            value: 0,
            descending: false,
        },
    };
    let edit = book.edit_pivot(own.id, &[order]).expect("порядок");
    apply(&mut book, &edit);
    let (_, own) = model_pivot(&book);
    assert_eq!(rows_of(&book, sheet, own.range)[1], "Box|15.00|5");
    let hide = PivotEdit::Hide {
        field: own.rows[0],
        hidden: vec![0],
    };
    let full = book.clone();
    let edit = book.edit_pivot(own.id, &[hide]).expect("отбор");
    apply(&mut book, &edit);
    let (_, own) = model_pivot(&book);
    assert_eq!(
        rows_of(&book, sheet, own.range)[1..],
        ["Box|15.00|5", "Grand Total|15.00|5"]
    );
    assert_eq!(book.report_area(&area), Some((sheet, own.range)));
    let below = CellKey::new(sheet, Cell::new(own.range.end.row + 1, 0));
    assert_eq!(book.book.value(below), Value::Blank);

    // Новые данные листа приходят вместе с обновлением модели.
    let mut book = full;
    let edit = book.set_value(key(data, "B2"), number(20.0));
    apply(&mut book, &edit);
    let (edit, done) = book.refresh_model(&NoAccess, &|| false).expect("модель");
    apply(&mut book, &edit);
    assert_eq!(done.pivots, 1);
    let (_, own) = model_pivot(&book);
    assert_eq!(rows_of(&book, sheet, own.range)[3], "Grand Total|69.00|32");

    // Правка меры снимает снимок: сводная ждёт обновления, но не портится.
    let edit = book.set_measure("Revenue", None).expect("мера");
    apply(&mut book, &edit);
    assert!(!book.has_model_data());
    let (_, skipped) = book.refresh_pivots().expect("обновление");
    assert_eq!(skipped, 1);
    let edit = book.remove_pivot(own.id).expect("удаление");
    apply(&mut book, &edit);
    assert_eq!(book.report_area(&area), None);
    assert_eq!(book.pivots().count(), 0);
}

/// Сводная, которую Excel построил по модели, повторяется рядом вместе
/// с отбором срезов и порядком. Исходная остаётся прежней.
#[test]
fn an_excel_model_pivot_is_built_again() {
    use ro_sheets::{PivotCube, PivotEdit, PivotPlace, PivotSource, PivotSpec, PivotValueSpec};
    let (mut book, _) = sample();
    with_model(&mut book);
    let (edit, _) = book.refresh_model(&NoAccess, &|| false).expect("модель");
    apply(&mut book, &edit);
    let spec = PivotSpec {
        rows: vec!["Products[Name]".to_owned()],
        values: vec![PivotValueSpec {
            field: "[Revenue]".to_owned(),
            ..PivotValueSpec::default()
        }],
        ..PivotSpec::default()
    };
    let edit = book.add_pivot(PivotSource::Model, PivotPlace::NewSheet, &spec);
    apply(&mut book, &edit.expect("сводная"));
    // Так сводная Excel выглядит после чтения: полные имена, замок и отбор.
    let (home, mut own) = model_pivot(&book);
    let reason = ro_i18n::Phrase::new("только Excel", "Excel only");
    for field in &mut own.fields {
        field.name = match field.name.split_once('[') {
            Some(("", name)) => format!("[Measures].[{name}"),
            Some((table, name)) => format!("[{table}].[{name}.[{name}"),
            None => field.name.clone(),
        };
    }
    let name = own
        .fields
        .iter()
        .position(|own| own.name.ends_with("[Name]"))
        .expect("поле");
    (own.source, own.lock, own.area) = (PivotSource::Outside, Some(reason), None);
    own.captions.rows = Some("Goods".to_owned());
    own.cube = Some(PivotCube {
        members: vec![(name, vec!["Box".to_owned()])],
        ..PivotCube::default()
    });
    let replace = |book: &mut Workbook, own: &ro_sheets::PivotTable| {
        let operation = Operation::SetPivots {
            sheet: home,
            pivots: vec![own.clone()],
        };
        book.apply(&operation).expect("описание");
    };
    replace(&mut book, &own);
    assert!(book.edit_pivot(own.id, &[PivotEdit::Refresh]).is_err());
    let edit = book.copy_cube_pivot(own.id, &|| false).expect("копия");
    apply(&mut book, &edit);
    assert_eq!(book.pivot(own.id).map(|(_, own)| own), Some(&own));
    let (sheet, made) = book
        .pivots()
        .find(|(_, made)| made.id != own.id)
        .map(|(sheet, made)| (sheet, made.clone()))
        .expect("новая сводная");
    assert!(made.lock.is_none() && made.source == PivotSource::Model && made.cube.is_none());
    let shown = rows_of(&book, sheet, made.range);
    assert!(shown[0].starts_with("Goods|"), "{shown:?}");
    assert_eq!(shown[1..], ["Box|15.00", "Grand Total|15.00"]);

    // Условие «первые» переходит вместе с мерой.
    let mut top = own.clone();
    top.cube = Some(PivotCube {
        rules: vec![(
            name,
            ro_sheets::PivotRule::Top {
                value: 0,
                count: 1.0,
                unit: ro_sheets::PivotTop::Items,
                is_bottom: false,
            },
        )],
        ..PivotCube::default()
    });
    let mut draft = book.clone();
    replace(&mut draft, &top);
    let edit = draft.copy_cube_pivot(own.id, &|| false).expect("первые");
    apply(&mut draft, &edit);
    let (sheet, made) = draft
        .pivots()
        .max_by_key(|(_, made)| made.id)
        .map(|(sheet, made)| (sheet, made.clone()))
        .expect("сводная");
    let shown = rows_of(&draft, sheet, made.range);
    assert_eq!(shown[1..], ["Apple|34.00", "Grand Total|34.00"]);

    // Отбор по условию молча не теряется, пропавшее значение — тоже.
    let mut wrong = own.clone();
    wrong.cube = Some(PivotCube {
        members: vec![(name, vec!["Нет такого".to_owned()])],
        ..PivotCube::default()
    });
    replace(&mut book, &wrong);
    assert!(book.copy_cube_pivot(own.id, &|| false).is_err());
    wrong.cube = Some(PivotCube {
        has_unknown: true,
        ..PivotCube::default()
    });
    replace(&mut book, &wrong);
    assert!(book.copy_cube_pivot(own.id, &|| false).is_err());
}
