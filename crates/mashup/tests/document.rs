//! Запросы книги целиком: ссылки между запросами, доступ к данным, ошибки
//! шагов, отмена и глубокая рекурсия.

use std::sync::atomic::{AtomicUsize, Ordering};

use ro_i18n::Language;
use ro_mashup::{CurrentItem, Document, Fault, Host, Names, Table, Value, syntax};

struct Book;

impl Host for Book {
    fn current_workbook(&self) -> Result<Vec<CurrentItem>, Fault> {
        let names = Names::new(vec!["Region".into(), "Amount".into(), "Date".into()])?;
        let row = |region: &str, amount: f64, day: f64| {
            vec![
                Ok(Value::text(region)),
                Ok(Value::Number(amount)),
                Ok(Value::Number(day)),
            ]
            .into()
        };
        let rows = vec![
            row("North", 10.0, 46389.0),
            row("South", 20.0, 46390.0),
            row("North", 5.0, 46420.0),
        ];
        Ok(vec![CurrentItem {
            name: "Sales".to_owned(),
            content: Table::new(names, rows),
        }])
    }

    fn read_file(&self, path: &str) -> Result<Vec<u8>, Fault> {
        match path {
            "rates.csv" => Ok(b"Region,Rate\r\nNorth,2\r\nSouth,3\r\n".to_vec()),
            other => Err(Fault::source(other, other)),
        }
    }

    fn now(&self) -> (i64, i32) {
        (0, 0)
    }

    fn random(&self) -> f64 {
        0.25
    }
}

/// Такой текст создаёт редактор Power Query.
const SALES: &str = r#"let
    Source = Excel.CurrentWorkbook(){[Name="Sales"]}[Content],
    #"Changed Type" = Table.TransformColumnTypes(Source,{{"Region", type text}, {"Amount", Int64.Type}, {"Date", type date}}),
    #"Filtered Rows" = Table.SelectRows(#"Changed Type", each [Date] < #date(2027, 2, 1)),
    #"Merged Queries" = Table.NestedJoin(#"Filtered Rows", {"Region"}, Rates, {"Region"}, "Rates", JoinKind.LeftOuter),
    #"Expanded Rates" = Table.ExpandTableColumn(#"Merged Queries", "Rates", {"Rate"}, {"Rate"}),
    #"Added Custom" = Table.AddColumn(#"Expanded Rates", "Total", each [Amount]*[Rate]),
    #"Grouped Rows" = Table.Group(#"Added Custom", {"Region"}, {{"Sum", each List.Sum([Total]), type number}}),
    #"Sorted Rows" = Table.Sort(#"Grouped Rows",{{"Sum", Order.Descending}})
in
    #"Sorted Rows""#;

const RATES: &str = r#"let
    Source = Csv.Document(File.Contents("rates.csv"),[Delimiter=",", Columns=2, Encoding=1252, QuoteStyle=QuoteStyle.None]),
    #"Promoted Headers" = Table.PromoteHeaders(Source, [PromoteAllScalars=true]),
    #"Changed Type" = Table.TransformColumnTypes(#"Promoted Headers",{{"Region", type text}, {"Rate", Int64.Type}})
in
    #"Changed Type""#;

fn document() -> Document {
    let mut document = Document::new(Language::English);
    document.add("Sales", SALES);
    document.add("Rates", RATES);
    document
}

#[test]
fn editor_queries_run_over_the_workbook() {
    let value = document()
        .evaluate("Sales", &Book, &|| false)
        .expect("запрос");
    let Value::Table(table) = value else {
        panic!("ожидалась таблица");
    };
    let rows: Vec<String> = table.rows.iter().map(|row| format!("{row:?}")).collect();
    assert_eq!(
        rows,
        [
            "[Ok(Text(\"South\")), Ok(Number(60.0))]",
            "[Ok(Text(\"North\")), Ok(Number(20.0))]",
        ]
    );
}

#[test]
fn steps_are_listed_and_previewed() {
    let steps = Document::steps(SALES).expect("шаги");
    assert_eq!(steps.len(), 8);
    assert_eq!(steps[2], "Filtered Rows");
    let value = document()
        .evaluate_step("Sales", "Filtered Rows", &Book, &|| false)
        .expect("шаг");
    assert_eq!(value.into_table().rows.len(), 2);
}

#[test]
fn failures_name_the_step() {
    let mut document = document();
    document.add(
        "Broken",
        "let Source = Sales, Bad = Table.SelectColumns(Source, {\"Nope\"}), End = Bad in End",
    );
    let failure = document
        .evaluate("Broken", &Book, &|| false)
        .expect_err("нет столбца");
    assert_eq!(failure.step.as_deref(), Some("Bad"));
    assert!(failure.fault.message(Language::Russian).contains("Nope"));
}

#[test]
fn long_work_can_be_cancelled() {
    let mut document = Document::new(Language::English);
    document.add(
        "Loop",
        "List.Count(List.Generate(() => 0, each true, each _ + 1))",
    );
    let calls = AtomicUsize::new(0);
    let failure = document
        .evaluate("Loop", &Book, &|| calls.fetch_add(1, Ordering::Relaxed) > 3)
        .expect_err("отмена");
    assert!(failure.fault.is_final());
    // `try` не превращает отмену в обычную ошибку.
    document.add("Kept", "try Loop otherwise 1");
    let calls = AtomicUsize::new(0);
    assert!(
        document
            .evaluate("Kept", &Book, &|| calls.fetch_add(1, Ordering::Relaxed) > 3)
            .is_err()
    );
}

#[test]
fn endless_recursion_and_size_are_limited() {
    let mut document = Document::new(Language::English);
    document.add("Deep", "let f = (n) => 1 + @f(n + 1) in f(0)");
    let failure = document
        .evaluate("Deep", &Book, &|| false)
        .expect_err("рекурсия");
    assert!(failure.fault.is_final());
    document.limits.cells = 1000;
    document.add("Wide", "List.Numbers(0, 100000)");
    assert!(document.evaluate("Wide", &Book, &|| false).is_err());
}

#[test]
fn sections_survive_printing() {
    let source = "section Section1;\r\n\r\nshared Sales = let a = \"x;\"\"y\" in a;\r\n\
                  [ Description = \"[old]\" ]\r\n// note\r\nshared #\"Net \"\"A\"\"\" = 1 /* ; */ + 2; // ;";
    let members = syntax::split_section(source).expect("раздел");
    assert_eq!(members.len(), 2);
    assert_eq!(members[1].name, "Net \"A\"");
    assert_eq!(members[1].attributes, "[ Description = \"[old]\" ]");
    let printed = syntax::print_section(&members);
    assert_eq!(syntax::split_section(&printed).expect("снова"), members);
}

#[test]
fn malformed_text_never_panics() {
    let source = format!("{SALES}{RATES}");
    let letters: Vec<char> = source.chars().collect();
    for at in 0..letters.len() {
        let cut: String = letters[..at].iter().collect();
        let _ = syntax::parse(&cut);
        let _ = syntax::split_section(&cut);
        let mut holed = letters.clone();
        holed.remove(at);
        let holed: String = holed.into_iter().collect();
        let _ = syntax::parse(&holed);
    }
}

#[test]
fn library_is_wide_and_has_no_empty_names() {
    let names = ro_mashup::function_names();
    assert!(names.iter().all(|name| !name.is_empty()));
    let functions = names.iter().filter(|name| {
        let mut document = Document::new(Language::English);
        document.add("Kind", &format!("{name} is function"));
        matches!(
            document.evaluate("Kind", &Book, &|| false),
            Ok(Value::Logical(true))
        )
    });
    assert!(functions.count() >= 469);
}
