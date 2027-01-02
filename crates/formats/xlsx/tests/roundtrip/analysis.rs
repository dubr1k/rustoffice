//! Запросы Power Query и модель данных после записи и повторного открытия.

use ro_codecs::xml::XmlTree;
use ro_codecs::{Limits, base64};
use ro_model::{Measure, Report, ReportField, ReportValue, TableSource};
use ro_opc::Package;
use ro_sheets::NoAccess;

use crate::support::{Opened, Parts, open};

const SPACE: &str = "http://schemas.microsoft.com/DataMashup";
const FIRST: &str = "let\n    Источник = {1, 2, 3},\n    Сумма = List.Sum(Источник)\nin\n    Сумма";

fn commit(opened: &mut Opened, edit: ro_sheets::SheetsTransaction) {
    opened.session.commit(edit).unwrap();
}

fn set(opened: &mut Opened, name: &str, text: &str) {
    let edit = opened.session.model().set_query(name, text).unwrap();
    commit(opened, edit);
}

/// Расшифрованный `DataMashup`: имя части, вложенный пакет и сведения.
fn mashup(package: &Package) -> (String, Package, String) {
    let names: Vec<String> = package
        .part_names()
        .filter(|name| name.starts_with("customXml/item"))
        .map(str::to_owned)
        .collect();
    for name in names {
        let bytes = package.part(&name).unwrap();
        if !bytes.starts_with(&[0xFF, 0xFE]) {
            continue;
        }
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let text = String::from_utf16(&units).unwrap();
        let limits = Limits::default();
        let tree = XmlTree::parse("mashup", text.as_bytes(), &limits).unwrap();
        assert!(tree.is(tree.root(), SPACE, "DataMashup"));
        let data = base64::decode(&tree.text(tree.root())).unwrap();
        let block = |at: usize| {
            let length = u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            (data[at + 4..at + 4 + length].to_vec(), at + 4 + length)
        };
        assert_eq!(data[..4], [0; 4]);
        let (inner, at) = block(4);
        let (permissions, at) = block(at);
        let (metadata, at) = block(at);
        let (binding, at) = block(at);
        // За последним блоком ничего нет, привязка к пользователю снята.
        assert_eq!((at, binding.len()), (data.len(), 0));
        assert!(
            String::from_utf8(permissions)
                .unwrap()
                .contains("PermissionList")
        );
        let length = u32::from_le_bytes(metadata[4..8].try_into().unwrap()) as usize;
        let described = String::from_utf8(metadata[8..8 + length].to_vec()).unwrap();
        return (name, Package::open(inner, limits).unwrap(), described);
    }
    panic!("нет DataMashup");
}

#[test]
fn queries_are_created_changed_and_removed() {
    let mut opened = open(Parts::default());
    set(&mut opened, "Мой запрос", FIRST);
    set(&mut opened, "Second", "#\"Мой запрос\" * 2");
    let (package, mut again) = opened.save();
    let (name, inner, described) = mashup(&package);
    assert!(inner.contains("Config/Package.xml"));
    let section = String::from_utf8(inner.part("Formulas/Section1.m").unwrap().to_vec()).unwrap();
    assert!(section.starts_with("section Section1;"));
    assert!(section.contains("shared #\"Мой запрос\" = let"));
    assert!(described.contains("Section1/Second"));
    let model = again.session.model();
    assert_eq!(model.sources, opened.session.model().sources);
    assert_eq!(
        model.query("Мой запрос").unwrap().steps,
        ["Источник", "Сумма"]
    );
    let run = model
        .run_query("Second", None, &NoAccess, &|| false)
        .unwrap();
    assert_eq!(run.grid.rows[0][0].0, ro_calc::Value::Number(12.0));

    // Повторная правка меняет ту же часть, сведения следуют за запросами.
    let edit = again.session.model().remove_query("Second").unwrap();
    commit(&mut again, edit);
    set(&mut again, "Third", "1");
    let (package, last) = again.save();
    let (same, _, described) = mashup(&package);
    assert_eq!(same, name);
    assert!(described.contains("Section1/Third") && !described.contains("Section1/Second"));
    assert_eq!(last.session.model().sources.queries.len(), 2);
}

#[test]
fn untouched_queries_keep_their_bytes() {
    let mut opened = open(Parts::default());
    set(&mut opened, "A", FIRST);
    let (package, mut again) = opened.save();
    let (name, ..) = mashup(&package);
    let before = package.part(&name).unwrap().to_vec();
    again.enter("Данные!D9", "5");
    let (package, _) = again.save();
    assert_eq!(package.part(&name).unwrap(), before);
}

#[test]
fn the_model_and_loaded_tables_survive_saving() {
    let mut opened = open(Parts::default());
    set(
        &mut opened,
        "Rows",
        "#table({\"k\", \"v\"}, {{\"a\", 1}, {\"b\", 2}})",
    );
    let loaded = opened
        .session
        .model()
        .load_query("Rows", None, &NoAccess, &|| false)
        .unwrap();
    commit(&mut opened, loaded.edit);
    let source = TableSource::Query("Rows".to_owned());
    let edit = opened
        .session
        .model()
        .set_model_table("Rows", source, None)
        .unwrap();
    commit(&mut opened, edit);
    let measure = Measure {
        name: "Всего <&>".to_owned(),
        table: "Rows".to_owned(),
        formula: "SUM(Rows[v]) + 0 & \"\"".to_owned(),
        format: String::new(),
    };
    let edit = opened
        .session
        .model()
        .set_measure("Всего <&>", Some(measure))
        .unwrap();
    commit(&mut opened, edit);
    let report = Report {
        rows: vec![ReportField {
            table: "Rows".to_owned(),
            column: "k".to_owned(),
        }],
        values: vec![ReportValue {
            name: "v".to_owned(),
            formula: "SUM(Rows[v])".to_owned(),
        }],
        ..Report::default()
    };
    let report = opened
        .session
        .model()
        .add_report("Отчёт за год", &report, &NoAccess, &|| false)
        .unwrap();
    commit(&mut opened, report.edit);
    let (_, again) = opened.save();
    let model = again.session.model();
    assert_eq!(model.sources, opened.session.model().sources);
    assert_eq!(model.load_of("Rows").as_deref(), Some("Rows"));
    let grid = model
        .run_dax("{[Всего <&>]}", &NoAccess, &|| false)
        .unwrap();
    assert_eq!(grid.rows[0][0].0, ro_calc::Value::text("3"));
    // Отчёт обновляется и в заново открытой книге.
    assert!(model.report_area("Отчёт_за_год").is_some());
    let (_, done) = model.refresh_model(&NoAccess, &|| false).unwrap();
    assert_eq!(done.reports, 1);
}
