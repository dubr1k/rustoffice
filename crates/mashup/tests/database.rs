//! База данных: список таблиц, отложенное чтение и свой текст SQL.

use std::sync::{Arc, Mutex};

use ro_i18n::Language;
use ro_mashup::{DatabaseRequest, Document, Fault, Host, Names, Table, Value};

#[derive(Default)]
struct Base(Mutex<Vec<DatabaseRequest>>);

fn table(names: &[&str], rows: &[&[&str]]) -> Table {
    let names = names.iter().map(|own| Arc::from(*own)).collect();
    let rows = rows
        .iter()
        .map(|row| row.iter().map(|own| Ok(Value::text(own))).collect())
        .collect();
    Table::new(Names::new(names).expect("имена"), rows)
}

impl Host for Base {
    fn read_database(&self, request: &DatabaseRequest) -> Result<Table, Fault> {
        self.0.lock().unwrap().push(request.clone());
        Ok(if request.text.contains("pg_class") {
            table(
                &["nspname", "relname", "case"],
                &[
                    &["public", "sales", "Table"],
                    &["Отдел \"А\"", "sales", "View"],
                ],
            )
        } else {
            table(&["text"], &[&[&request.text]])
        })
    }

    fn now(&self) -> (i64, i32) {
        (0, 0)
    }

    fn random(&self) -> f64 {
        0.5
    }
}

fn run(text: &str) -> (Result<String, String>, Vec<DatabaseRequest>) {
    let base = Base::default();
    let mut document = Document::new(Language::English);
    document.add("Query", text);
    let answer = document
        .evaluate("Query", &base, &|| false)
        .map(|value| match value {
            Value::Text(text) => text.to_string(),
            Value::Number(number) => number.to_string(),
            other => format!("{other:?}"),
        })
        .map_err(|failure| format!("{failure:?}"));
    (answer, base.0.into_inner().unwrap())
}

const BASE: &str = "PostgreSQL.Database(\"db:5433\", \"shop\")";

#[test]
fn a_table_is_read_only_when_it_is_used() {
    let (answer, asked) = run(&format!(
        "Table.RowCount(Table.SelectRows({BASE}, each [Kind] = \"View\"))"
    ));
    assert_eq!(answer.as_deref(), Ok("1"));
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&*asked[0].server, &*asked[0].database),
        ("db:5433", "shop")
    );

    let (answer, asked) = run(&format!(
        "{BASE}{{[Schema=\"Отдел \"\"А\"\"\", Item=\"sales\"]}}[Data]{{0}}[text]"
    ));
    assert_eq!(
        answer.as_deref(),
        Ok("SELECT * FROM \"Отдел \"\"А\"\"\".\"sales\"")
    );
    assert_eq!(asked.len(), 2);

    let (answer, _) = run(&format!("Record.Field({BASE}{{0}}, \"Data\"){{0}}[text]"));
    assert_eq!(answer.as_deref(), Ok("SELECT * FROM \"public\".\"sales\""));
    let (answer, _) = run(&format!("{BASE}[Data]{{0}}"));
    assert!(answer.unwrap_err().contains("[Data]"));
}

#[test]
fn own_sql_goes_to_the_same_base() {
    let (answer, asked) = run(
        "PostgreSQL.Database(\"db\", \"shop\", [Query=\"SELECT 1\", CommandTimeout=#duration(0, 0, 2, 0)]){0}[text]",
    );
    assert_eq!(answer.as_deref(), Ok("SELECT 1"));
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].seconds, Some(120));
    let (answer, asked) = run(&format!(
        "Value.NativeQuery({BASE}, \"SELECT 2\"){{0}}[text]"
    ));
    assert_eq!(answer.as_deref(), Ok("SELECT 2"));
    assert_eq!(asked[1].server, "db:5433");
    for wrong in [
        "Value.NativeQuery(#table({\"a\"}, {{1}}), \"SELECT 1\")",
        "Value.NativeQuery(1, \"SELECT 1\")",
        "PostgreSQL.Database(\"db\", \"shop\", [Query=1])",
    ] {
        assert!(run(wrong).0.is_err(), "{wrong}");
    }
}
