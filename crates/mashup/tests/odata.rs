//! Служба OData: список таблиц, страницы ответа и типы из описания.

use std::sync::Mutex;

use ro_i18n::Language;
use ro_mashup::{Document, Fault, Host, Value, WebRequest};

/// Служба с готовыми ответами. Запоминает, что у неё просили.
#[derive(Default)]
struct Service(Mutex<Vec<WebRequest>>);

const ROOT: &str = "https://a.test/svc";

impl Host for Service {
    fn fetch(&self, request: &WebRequest) -> Result<Vec<u8>, Fault> {
        self.0.lock().unwrap().push(request.clone());
        let path = request.url.strip_prefix(ROOT).unwrap_or(&request.url);
        let body = match path {
            "" | "/" => {
                r#"{"@odata.context":"https://a.test/svc/$metadata","value":[
                    {"name":"Items","kind":"EntitySet","url":"Items"},
                    {"name":"Other","kind":"EntitySet","url":"Other"},
                    {"name":"Reset","kind":"FunctionImport","url":"Reset"}]}"#
            }
            "/Items" => {
                r#"{"@odata.context":"$metadata#Items","value":[
                    {"@odata.etag":"1","Id":1,"Name":"Чай","Made":"2026-05-01T10:00:00Z","Day":"2026-05-01","Price":"12.50"}],
                    "@odata.nextLink":"Items?$skip=1"}"#
            }
            "/Items?$skip=1" => {
                r##"{"value":[{"Id":2,"Name":null,"Extra":{"A":1,"A@odata.type":"#Int32"}}]}"##
            }
            "/Items(1)" => r#"{"@odata.context":"$metadata#Items/$entity","Id":1,"Name":"Чай"}"#,
            "/Loop" => r#"{"value":[{"Id":1}],"@odata.nextLink":"Loop"}"#,
            "/Away" => r#"{"value":[{"Id":1}],"@odata.nextLink":"https://evil.test/next"}"#,
            "https://evil.test/next" => r#"{"value":[{"Id":2}]}"#,
            "/Old" => r#"{"d":{"results":[{"__metadata":{"uri":"x"},"Id":7}]}}"#,
            "/$metadata" => {
                r#"<edmx:Edmx xmlns:edmx="http://docs.oasis-open.org/odata/ns/edmx"><edmx:DataServices>
                    <Schema Namespace="Shop" xmlns="http://docs.oasis-open.org/odata/ns/edm">
                    <EntityType Name="Base"><Property Name="Id" Type="Edm.Int32"/></EntityType>
                    <EntityType Name="Item" BaseType="Shop.Base"><Property Name="Name" Type="Edm.String"/>
                    <Property Name="Made" Type="Edm.DateTimeOffset"/><Property Name="Day" Type="Edm.Date"/>
                    <Property Name="Price" Type="Edm.Decimal"/></EntityType>
                    <EntityContainer Name="C"><EntitySet Name="Items" EntityType="Shop.Item"/></EntityContainer>
                    </Schema></edmx:DataServices></edmx:Edmx>"#
            }
            _ => return Err(Fault::source("404", "404")),
        };
        Ok(body.as_bytes().to_vec())
    }

    fn now(&self) -> (i64, i32) {
        (0, 0)
    }

    fn random(&self) -> f64 {
        0.5
    }
}

fn run(text: &str) -> (Result<String, String>, Vec<WebRequest>) {
    let service = Service::default();
    let mut document = Document::new(Language::English);
    document.add("Q", &format!("Expression.Constant({text})"));
    let result = match document.evaluate("Q", &service, &|| false) {
        Ok(Value::Text(text)) => Ok(text.to_string()),
        Ok(other) => Err(format!("{other:?}")),
        Err(failure) => Err(failure.fault.message(Language::English).to_owned()),
    };
    (result, service.0.into_inner().unwrap())
}

fn urls(asked: &[WebRequest]) -> Vec<&str> {
    asked
        .iter()
        .map(|own| own.url.strip_prefix(ROOT).unwrap_or(&own.url))
        .collect()
}

#[test]
fn a_table_of_the_service_is_read_only_when_it_is_used() {
    let (names, asked) = run("OData.Feed(\"https://a.test/svc\")[Name]");
    assert_eq!(names.unwrap(), r#"{"Items", "Other"}"#);
    assert_eq!(urls(&asked), [""]);
    let (count, asked) =
        run("Table.RowCount(OData.Feed(\"https://a.test/svc/\"){[Name=\"Items\"]}[Data])");
    assert_eq!(count.unwrap(), "2");
    assert_eq!(
        urls(&asked),
        ["/", "/Items", "/Items?$skip=1", "/$metadata"]
    );
}

#[test]
fn pages_are_joined_and_columns_get_their_types() {
    let source = "OData.Feed(\"https://a.test/svc/Items\", [Key=\"k\"])";
    let (names, asked) = run(&format!("Table.ColumnNames({source})"));
    let wanted = r#"{"Id", "Name", "Made", "Day", "Price", "Extra"}"#;
    assert_eq!(names.unwrap(), wanted);
    for own in &asked {
        assert!(own.headers.contains(&("Key".into(), "k".into())), "{own:?}");
    }
    let first = format!("{source}{{0}}");
    let (day, _) = run(&format!("{first}[Day]"));
    assert_eq!(day.unwrap(), "#date(2026, 5, 1)");
    let (made, _) = run(&format!(
        "{first}[Made] = #datetimezone(2026, 5, 1, 10, 0, 0, 0, 0)"
    ));
    assert_eq!(made.unwrap(), "true");
    assert_eq!(run(&format!("{first}[Price]")).0.unwrap(), "12.5");
    assert_eq!(run(&format!("{source}{{1}}[Extra]")).0.unwrap(), "[A = 1]");
}

#[test]
fn keys_stay_at_their_site() {
    let (count, asked) =
        run("Table.RowCount(OData.Feed(\"https://a.test/svc/Away\", [Key=\"k\"]))");
    assert_eq!(count.unwrap(), "2");
    let has_key = |own: &WebRequest| own.headers.iter().any(|(name, _)| name == "Key");
    assert_eq!(asked.iter().map(has_key).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn other_answers_are_recognized() {
    let feed = |path: &str| run(&format!("OData.Feed(\"https://a.test/svc/{path}\")")).0;
    assert_eq!(feed("Items(1)").unwrap(), r#"[Id = 1, Name = "Чай"]"#);
    assert_eq!(feed("Old").unwrap(), r#"#table({"Id"}, {{7}})"#);
    assert!(feed("Loop").unwrap_err().contains("repeats"));
    assert!(feed("Missing").is_err());
}
