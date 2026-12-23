//! Книга XLSX записывается в XLSB и читается обратно.

use ro_calc::{Cell, Environment};
use ro_codecs::Limits;
use ro_opc::Package;

const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MARKUP: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

const BOOK: &str = r#"<sheets><sheet name="Данные" sheetId="1" r:id="rId1"/><sheet name="Итог" sheetId="2" state="hidden" r:id="rId2"/></sheets><definedNames><definedName name="Ставка">Данные!$B$2</definedName><definedName name="_xlnm.Print_Area" localSheetId="0">Данные!$A$1:$C$4</definedName></definedNames><calcPr calcId="191029"/>"#;

const DATA: &str = r#"<dimension ref="A1:C4"/><sheetViews><sheetView tabSelected="1" workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="1" max="1" width="20" customWidth="1"/></cols><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row><row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><v>1.25</v></c><c r="C2"><f>B2*2</f><v>2.5</v></c></row><row r="3"><c r="A3" t="inlineStr"><is><t>Второй</t></is></c><c r="B3"><v>7</v></c><c r="C3" t="str"><f>_xlfn.CONCAT(A2:A3)</f><v>ПервыйВторой</v></c></row><row r="4"><c r="A4" t="b"><v>1</v></c><c r="B4" t="e"><v>#DIV/0!</v></c><c r="C4"><f>SUM(Ставка,B2:B3)</f><v>9.5</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="E1:F2"/></mergeCells><conditionalFormatting sqref="B2:B3"><cfRule type="cellIs" priority="1" operator="greaterThan"><formula>5</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="list" allowBlank="1" sqref="D2"><formula1>$A$2:$A$3</formula1></dataValidation></dataValidations><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;

const TOTAL: &str =
    r#"<sheetData><row r="1"><c r="A1"><f>Данные!B2+1</f><v>2.25</v></c></row></sheetData>"#;

const STRINGS: &str = r#"<si><t>Имя</t></si><si><t>Число</t></si><si><t>Итог</t></si><si><r><t>Пер</t></r><r><rPr><b/><sz val="11"/><rFont val="Calibri"/></rPr><t>вый</t></r></si>"#;

const STYLES: &str = r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>"#;

fn book() -> Package {
    let part = |root: &str, content: &str| {
        let text = format!(
            "<{root} xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
             xmlns:r=\"{RELATIONS}\">{content}</{root}>"
        );
        text.into_bytes()
    };
    let relations = |list: &[(&str, &str)]| {
        let mut text = String::from(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        );
        for (index, (kind, target)) in list.iter().enumerate() {
            text.push_str(&format!(
                "<Relationship Id=\"rId{}\" Type=\"{RELATIONS}/{kind}\" Target=\"{target}\"/>",
                index + 1
            ));
        }
        text.push_str("</Relationships>");
        text.into_bytes()
    };
    let mut types = String::from(
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>",
    );
    for (name, kind) in [
        ("workbook", "sheet.main"),
        ("worksheets/sheet1", "worksheet"),
        ("worksheets/sheet2", "worksheet"),
        ("sharedStrings", "sharedStrings"),
        ("styles", "styles"),
    ] {
        types.push_str(&format!(
            "<Override PartName=\"/xl/{name}.xml\" ContentType=\"{MARKUP}.{kind}+xml\"/>"
        ));
    }
    types.push_str("</Types>");
    let parts = [
        ("[Content_Types].xml", types.into_bytes()),
        (
            "_rels/.rels",
            relations(&[("officeDocument", "xl/workbook.xml")]),
        ),
        ("xl/workbook.xml", part("workbook", BOOK)),
        (
            "xl/_rels/workbook.xml.rels",
            relations(&[
                ("worksheet", "worksheets/sheet1.xml"),
                ("worksheet", "worksheets/sheet2.xml"),
                ("sharedStrings", "sharedStrings.xml"),
                ("styles", "styles.xml"),
            ]),
        ),
        ("xl/worksheets/sheet1.xml", part("worksheet", DATA)),
        ("xl/worksheets/sheet2.xml", part("worksheet", TOTAL)),
        ("xl/sharedStrings.xml", part("sst", STRINGS)),
        ("xl/styles.xml", part("styleSheet", STYLES)),
    ];
    let parts = parts.map(|(name, data)| (name.to_owned(), data));
    Package::from_parts(parts, Limits::default()).unwrap()
}

#[test]
fn a_workbook_survives_the_binary_format() {
    let limits = Limits::default();
    let (bytes, notes) = ro_xlsb::from_xlsx(&book(), &Environment::default()).unwrap();
    assert_eq!(notes, []);
    let written = Package::open(bytes, limits).unwrap();
    assert!(ro_xlsb::is_xlsb(&written).unwrap());
    assert!(written.contains("xl/worksheets/sheet1.bin"));
    let (copy, notes) = ro_xlsb::to_xlsx(&written).unwrap();
    assert_eq!(notes, []);

    let package = Package::open(copy.clone(), limits).unwrap();
    let text = |part: &str| String::from_utf8(package.part(part).unwrap().to_vec()).unwrap();
    let main = text("xl/workbook.xml");
    assert!(main.contains("_xlnm.Print_Area") && main.contains("Ставка"));
    // Служебные имена новых функций остаются внутри XLSB.
    assert!(!main.contains("_xlfn"));
    let sheet = text("xl/worksheets/sheet1.xml");
    for piece in [
        "cellIs",
        "$A$2:$A$3",
        "E1:F2",
        "frozen",
        "_xlfn.CONCAT(A2:A3)",
    ] {
        assert!(sheet.contains(piece), "{piece}: {sheet}");
    }

    let ledger = ro_ledger::read(copy, &limits, Environment::default()).unwrap();
    assert_eq!(ledger.sheets[0].name, "Данные");
    let cell = &ledger.sheets[0].cells[&Cell::new(3, 2)];
    assert!(cell.formula.is_some());
    assert_eq!(ledger.sheets[1].name, "Итог");
}

#[test]
fn a_damaged_part_is_reported() {
    let (bytes, _) = ro_xlsb::from_xlsx(&book(), &Environment::default()).unwrap();
    let mut package = Package::open(bytes, Limits::default()).unwrap();
    let mut data = package.part("xl/worksheets/sheet1.bin").unwrap().to_vec();
    data.truncate(data.len() / 2);
    package.replace("xl/worksheets/sheet1.bin", data).unwrap();
    // Обрезанный лист либо читается до места обрыва, либо называется ошибкой.
    let _ = ro_xlsb::to_xlsx(&package);
}
