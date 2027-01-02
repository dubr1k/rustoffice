//! Запросы Power Query и модель данных после записи и повторного открытия.

use ro_codecs::xml::XmlTree;
use ro_codecs::{Limits, base64};
use ro_i18n::{Language, Localize};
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

fn load(opened: &mut Opened, name: &str) {
    let loaded = opened
        .session
        .model()
        .load_query(name, None, &NoAccess, &|| false)
        .unwrap();
    commit(opened, loaded.edit);
}

fn linked_parts(package: &Package) -> Vec<&str> {
    package
        .part_names()
        .filter(|name| name.contains("queryTable") || name.contains("connections"))
        .collect()
}

#[test]
fn excel_sees_a_loaded_query_as_linked_and_the_table_stays_editable() {
    let mut opened = open(Parts::default());
    set(
        &mut opened,
        "Мой запрос",
        "#table({\"ключ\", \"v\"}, {{\"a\", 1}, {\"b\", 2}})",
    );
    set(&mut opened, "Second", "#table({\"x\"}, {{1}})");
    load(&mut opened, "Мой запрос");
    load(&mut opened, "Second");
    let (package, again) = opened.save();
    assert_eq!(
        linked_parts(&package),
        [
            "xl/connections.xml",
            "xl/queryTables/queryTable1.xml",
            "xl/queryTables/queryTable2.xml"
        ]
    );
    let text = crate::support::part(&package, "xl/connections.xml");
    for part in [
        "name=\"Query - Мой запрос\"",
        "Location=&quot;Мой запрос&quot;;Extended Properties=&quot;&quot;\"",
        "command=\"SELECT * FROM [Мой запрос]\"",
        "Location=Second;",
        "<connection id=\"2\"",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    let book = crate::support::part(&package, "xl/workbook.xml");
    assert!(book.contains(
        "name=\"ExternalData_1\" localSheetId=\"2\" hidden=\"1\">'Мой запрос'!$A$1:$B$3<"
    ));
    assert!(
        book.contains("name=\"ExternalData_2\" localSheetId=\"3\" hidden=\"1\">Second!$A$1:$A$2<")
    );
    let (_, _, described) = mashup(&package);
    assert!(described.contains("Type=\"FillTarget\" Value=\"sМой_запрос\""));
    assert!(described.contains("Value=\"s[&quot;ключ&quot;,&quot;v&quot;]\""));
    assert!(!described.contains("sConnectionOnly"));

    // После открытия это обычная таблица: связь видна только в файле.
    let model = again.session.model();
    assert!(!model.table("Second").unwrap().look.is_linked);
    assert!(model.sources.connections.is_empty());
    let mut names = model.book.names().iter();
    assert!(!names.any(|own| own.name.starts_with("ExternalData")));
    let (twice, mut again) = again.save();
    for name in linked_parts(&package) {
        assert_eq!(twice.part(name).unwrap(), package.part(name).unwrap());
    }

    // Запрос сменил столбцы, а лист второго удалён.
    set(&mut again, "Мой запрос", "#table({\"n\"}, {{1}, {2}, {3}})");
    load(&mut again, "Мой запрос");
    let sheet = again.session.model().table("Second").unwrap().table.sheet;
    let edit = again.session.model().remove_sheet(sheet).unwrap();
    commit(&mut again, edit);
    let (package, last) = again.save();
    assert_eq!(linked_parts(&package).len(), 2);
    let text = crate::support::part(&package, "xl/queryTables/queryTable1.xml");
    assert!(text.contains("<queryTableFields count=\"1\"><queryTableField id=\"1\" name=\"n\""));
    let (_, _, described) = mashup(&package);
    assert!(described.contains("sConnectionOnly") && described.contains("Value=\"l3\""));
    assert_eq!(
        last.session.model().load_of("Мой запрос").as_deref(),
        Some("Мой_запрос")
    );
}

#[test]
fn a_link_changed_by_excel_is_kept() {
    let mut opened = open(Parts::default());
    set(&mut opened, "Rows", "#table({\"x\"}, {{1}})");
    load(&mut opened, "Rows");
    let (mut package, _) = opened.save();
    let name = "xl/queryTables/queryTable1.xml";
    // Excel при сохранении добавляет к связи свои сведения.
    let text = crate::support::part(&package, name).replace(
        "autoFormatId=\"16\"",
        "preserveFormatting=\"0\" autoFormatId=\"16\"",
    );
    package.replace(name, text.clone().into_bytes()).unwrap();
    let limits = Limits::default();
    let bytes = package.to_bytes().unwrap();
    let (file, workbook) =
        ro_xlsx::XlsxFile::open(bytes.clone(), limits, ro_calc::Environment::default()).unwrap();
    assert!(workbook.table("Rows").unwrap().look.is_linked);
    assert_eq!(workbook.sources.connections.len(), 1);
    let mut again = Opened {
        file,
        session: ro_sheets::SheetsSession::new(workbook),
        bytes,
    };
    set(&mut again, "Other", "1");
    let (package, _) = again.save();
    assert_eq!(crate::support::part(&package, name), text);
    assert_eq!(linked_parts(&package).len(), 2);
}

/// Книга с моделью, которую записал Excel: таблица `TheTable` из 500 строк.
fn with_power_pivot() -> Opened {
    let opened = open(Parts::default());
    let mut package = Package::open(opened.bytes.clone(), Limits::default()).unwrap();
    let part = "xl/model/item.data";
    let kind = "application/vnd.openxmlformats-officedocument.model+data";
    let data = include_bytes!("../../../vertipaq/tests/data/nulls.data");
    package.add_part(part, kind, data.to_vec()).unwrap();
    let relation =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/powerPivotData";
    package
        .add_relationship("xl/workbook.xml", relation, part)
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let environment = ro_calc::Environment::default();
    let (file, workbook) =
        ro_xlsx::XlsxFile::open(bytes.clone(), Limits::default(), environment).unwrap();
    Opened {
        file,
        session: ro_sheets::SheetsSession::new(workbook),
        bytes,
    }
}

#[test]
fn a_power_pivot_model_is_used_and_stays_in_the_file() {
    let mut opened = with_power_pivot();
    let before = opened
        .file
        .package()
        .part("xl/model/item.data")
        .unwrap()
        .to_vec();
    assert!(opened.session.model().has_unused_power_pivot());
    let edit = opened.session.model().use_power_pivot().unwrap();
    commit(&mut opened, edit);
    let model = opened.session.model();
    assert!(!model.has_unused_power_pivot());
    assert!(model.use_power_pivot().is_err());
    // N — утроенный номер на строках, которые не делятся на семь.
    let wanted: f64 = (1..=500)
        .filter(|own| own % 7 != 0)
        .map(|own| f64::from(own * 3))
        .sum();
    let sum = |book: &ro_sheets::Workbook| {
        let grid = book
            .run_dax("{SUM(TheTable[N])}", &NoAccess, &|| false)
            .unwrap();
        grid.rows[0][0].0.clone()
    };
    assert_eq!(sum(model), ro_calc::Value::Number(wanted));
    let (package, again) = opened.save();
    assert_eq!(package.part("xl/model/item.data").unwrap(), before);
    assert_eq!(sum(again.session.model()), ro_calc::Value::Number(wanted));
}

#[test]
fn a_damaged_power_pivot_model_does_not_stop_opening() {
    let opened = with_power_pivot();
    let mut package = Package::open(opened.bytes.clone(), Limits::default()).unwrap();
    package
        .replace("xl/model/item.data", b"broken".to_vec())
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let environment = ro_calc::Environment::default();
    let (_, workbook) = ro_xlsx::XlsxFile::open(bytes, Limits::default(), environment).unwrap();
    assert!(workbook.use_power_pivot().is_err());
}

/// Сводная по модели возвращается после сохранения вместе с отбором. Строки,
/// вставленные над ней другой программой, её не сбивают.
#[test]
fn a_model_pivot_table_survives_saving_and_moved_rows() {
    use ro_sheets::{PivotEdit, PivotPlace, PivotSource, PivotSpec, PivotTable, PivotValueSpec};
    fn pivot(book: &ro_sheets::Workbook) -> PivotTable {
        book.pivots().next().expect("сводная").1.clone()
    }
    let mut opened = with_power_pivot();
    let edit = opened.session.model().use_power_pivot().unwrap();
    commit(&mut opened, edit);
    let (edit, _) = opened
        .session
        .model()
        .refresh_model(&NoAccess, &|| false)
        .unwrap();
    commit(&mut opened, edit);
    let spec = PivotSpec {
        name: Some("Итоги".into()),
        rows: vec!["TheTable[N]".into()],
        values: vec![PivotValueSpec {
            field: "TheTable[N]".into(),
            ..PivotValueSpec::default()
        }],
        ..PivotSpec::default()
    };
    let model = opened.session.model();
    let edit = model.add_pivot(PivotSource::Model, PivotPlace::NewSheet, &spec);
    commit(&mut opened, edit.unwrap());
    let own = pivot(opened.session.model());
    let hide = PivotEdit::Hide {
        field: own.rows[0],
        hidden: (3..own.fields[own.rows[0]].items.len()).collect(),
    };
    let edit = opened.session.model().edit_pivot(own.id, &[hide]).unwrap();
    commit(&mut opened, edit);
    let before = pivot(opened.session.model());
    assert_eq!(before.range.to_string(), "A3:B7");

    let (package, mut again) = opened.save();
    // Excel получает обычные ячейки: частей сводной в файле нет.
    assert!(!package.part_names().any(|name| name.contains("pivot")));
    let own = pivot(again.session.model());
    assert_eq!((own.range, own.lock), (before.range, None));
    assert_eq!(own.fields, before.fields);
    let error = again.session.model().edit_pivot(own.id, &[]).unwrap_err();
    assert!(
        error
            .localize(Language::Russian)
            .contains("Обновить модель")
    );
    let (edit, done) = again
        .session
        .model()
        .refresh_model(&NoAccess, &|| false)
        .unwrap();
    commit(&mut again, edit);
    assert_eq!(done.pivots, 1);
    assert_eq!(pivot(again.session.model()).range, before.range);

    // Так выглядит имя после вставки двух строк над сводной и строки внутри.
    let moved = |to: &str| {
        let mut package = Package::open(package.to_bytes().unwrap(), Limits::default()).unwrap();
        let text = crate::support::part(&package, "xl/workbook.xml");
        assert!(text.contains("$A$3:$B$7"), "{text}");
        let text = text.replace("$A$3:$B$7", to);
        package
            .replace("xl/workbook.xml", text.into_bytes())
            .unwrap();
        let bytes = package.to_bytes().unwrap();
        let environment = ro_calc::Environment::default();
        let (_, book) = ro_xlsx::XlsxFile::open(bytes, Limits::default(), environment).unwrap();
        pivot(&book)
    };
    let own = moved("$A$5:$B$9");
    assert_eq!((own.range.to_string().as_str(), own.lock), ("A5:B9", None));
    assert!(moved("$A$5:$B$10").lock.is_some());
}
