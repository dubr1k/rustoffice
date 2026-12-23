use ro_calc::Value;
use ro_i18n::Language;

use crate::support::{Parts, open, part};

const RICH: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
const SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Сущность «Анна» в A3, как её записывает Excel: в самой ячейке ошибка.
fn parts() -> Parts {
    let mut parts = Parts::default();
    parts.first = parts.first.replace(
        "</sheetData>",
        "<row r=\"3\"><c r=\"A3\" t=\"e\" vm=\"1\"><v>#VALUE!</v></c></row></sheetData>",
    );
    let metadata = format!(
        "<metadata xmlns=\"{SHEET}\" xmlns:xlrd=\"{RICH}\"><metadataTypes count=\"1\">\
         <metadataType name=\"XLRICHVALUE\" minSupportedVersion=\"120000\"/></metadataTypes>\
         <futureMetadata name=\"XLRICHVALUE\" count=\"1\"><bk><extLst>\
         <ext uri=\"{{3e2802c4-a4d2-4d8b-9148-e3be6c30e623}}\"><xlrd:rvb i=\"0\"/></ext></extLst></bk></futureMetadata>\
         <valueMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></valueMetadata></metadata>"
    );
    let values = format!(
        "<rvData xmlns=\"{RICH}\" count=\"1\"><rv s=\"0\"><v>Анна</v><v>Север</v><v>5</v></rv></rvData>"
    );
    let structures = format!(
        "<rvStructures xmlns=\"{RICH}\" count=\"1\"><s t=\"_entity\"><k n=\"_DisplayString\" t=\"s\"/>\
         <k n=\"Команда\" t=\"s\"/><k n=\"Стаж\"/></s></rvStructures>"
    );
    parts.extra = vec![
        (
            "metadata.xml",
            "spreadsheetml.sheetMetadata",
            "sheetMetadata",
            metadata,
        ),
        (
            "richData/rdrichvalue.xml",
            "rdrichvalue",
            "rdRichValue",
            values,
        ),
        (
            "richData/rdrichvaluestructure.xml",
            "rdrichvaluestructure",
            "rdRichValueStructure",
            structures,
        ),
    ];
    parts
}

#[test]
fn fields_survive_a_change_of_format() {
    let mut opened = open(parts());
    let key = opened.key("Данные!A3");
    let book = opened.session.model();
    assert_eq!(book.shown(key, Language::Russian).text, "Анна");
    let rich = book.book.rich(key).unwrap();
    assert_eq!(rich.field("команда"), Some(&Value::text("Север")));

    let mut book = opened.session.model().book.clone();
    let target = opened.key("Данные!H9");
    book.enter_formula(target, "=A3.Стаж+1").unwrap();
    book.recalculate();
    assert_eq!(book.value(target), Value::Number(6.0));

    opened.enter("Данные!B3", "10");
    let (package, again) = opened.save();
    let xml = part(&package, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("vm=\"1\""), "{xml}");
    let book = again.session.model();
    assert_eq!(book.book.value(key), Value::text("Анна"));
}
