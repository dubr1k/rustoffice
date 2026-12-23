//! Сортировка строк: запись, повторное чтение и помехи из файла.

use ro_calc::{Range, Value};
use ro_i18n::{Language, Localize};
use ro_opc::Package;
use ro_sheets::{EditError, SortArea, SortKey};

use crate::support::{Opened, Parts, open, original, part};

impl Opened {
    fn sort(&mut self, range: &str, column: u32, descending: bool) -> Result<(), EditError> {
        let sheet = self.key("Данные!A1").sheet;
        let area = SortArea {
            range: Range::parse(range).unwrap(),
            has_header: true,
        };
        let key = SortKey { column, descending };
        let edit = self.session.model().sort(sheet, area, &[key])?;
        self.session.commit(edit)
    }

    fn formula_of(&self, address: &str) -> String {
        let key = self.key(address);
        self.session.model().edit_text(key, Language::English)
    }
}

const ROWS: &str = "<sheetData>\
    <row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c></row>\
    <row r=\"2\" ht=\"30\" customHeight=\"1\"><c r=\"A2\"><v>3</v></c><c r=\"B2\" s=\"1\"><v>12.5</v></c><c r=\"C2\"><f t=\"shared\" ref=\"C2:C4\" si=\"0\">A2*B2</f><v>37.5</v></c></row>\
    <row r=\"3\"><c r=\"A3\"><v>1</v></c><c r=\"B3\"><v>4</v></c><c r=\"C3\"><f t=\"shared\" si=\"0\"/><v>4</v></c><c r=\"D3\"><f>[1]Лист!$A$1</f><v>77</v></c></row>\
    <row r=\"4\"><c r=\"A4\" t=\"inlineStr\"><is><t>нет</t></is></c><c r=\"B4\"><v>5</v></c><c r=\"C4\"><f t=\"shared\" si=\"0\"/><v>0</v></c><c r=\"D4\"><f>[1]Лист!$A$1</f><v>78</v></c></row>\
    <row r=\"5\"><c r=\"B5\"><v>6</v></c></row></sheetData>";

fn book(tail: &str) -> Parts {
    Parts {
        first: format!("{ROWS}{tail}"),
        ..Parts::default()
    }
}

#[test]
fn sorted_rows_survive_saving() {
    let mut opened = open(book(""));
    opened.sort("A1:D5", 0, false).unwrap();
    let check = |opened: &Opened| {
        assert_eq!(opened.value("Данные!A2"), Value::Number(1.0));
        assert_eq!(opened.value("Данные!A3"), Value::Number(3.0));
        assert_eq!(opened.value("Данные!A4"), Value::text("нет"));
        assert_eq!(opened.value("Данные!B5"), Value::Number(6.0));
        assert_eq!(opened.formula_of("Данные!C3"), "=A3*B3");
        assert_eq!(opened.value("Данные!C3"), Value::Number(37.5));
        // Внешнюю книгу движок не читает: сохранённые значения переехали.
        assert_eq!(opened.value("Данные!D2"), Value::Number(77.0));
        assert_eq!(opened.value("Данные!D4"), Value::Number(78.0));
        assert_eq!(opened.value("Данные!D3"), Value::Blank);
        // Формула второго листа читает прежний адрес, диаграмма — её саму.
        assert_eq!(opened.formula_of("Итоги!B1"), "=Данные!A2*Данные!B2");
        assert_eq!(opened.value("Итоги!B1"), Value::Number(4.0));
        let model = opened.session.model();
        let style = |address: &str| model.style(opened.key(address)).0;
        assert_eq!((style("Данные!B2"), style("Данные!B3")), (0, 1));
        let chart = model.charts().next().unwrap();
        assert_eq!(chart.chart.series[0].values.points, [Some(4.0)]);
    };
    check(&opened);
    let (package, again) = opened.save();
    check(&again);
    // Высота строки и общие части остаются на месте.
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<row r=\"2\" ht=\"30\" customHeight=\"1\">"));
    let name = "xl/sharedStrings.xml";
    assert_eq!(part(&package, name), original(&opened, name));
    assert!(opened.session.undo());
    let bytes = opened.file.write(opened.session.model()).unwrap();
    let (before, after) = (
        Package::open(opened.bytes.clone(), Default::default()).unwrap(),
        Package::open(bytes, Default::default()).unwrap(),
    );
    let name = "xl/worksheets/sheet1.xml";
    assert_eq!(part(&before, name), part(&after, name));
}

#[test]
fn sorting_mixes_with_inserted_rows() {
    let mut opened = open(book(""));
    let sheet = opened.key("Данные!A1").sheet;
    let insert = |at| ro_calc::syntax::StructureEdit::InsertRows { at, count: 2 };
    let edit = opened.session.model().edit_structure(sheet, insert(1));
    opened.session.commit(edit.unwrap()).unwrap();
    opened.sort("A3:D7", 1, true).unwrap();
    let edit = opened.session.model().edit_structure(sheet, insert(0));
    opened.session.commit(edit.unwrap()).unwrap();
    let (_, again) = opened.save();
    for opened in [&opened, &again] {
        assert_eq!(opened.value("Данные!B6"), Value::Number(12.5));
        assert_eq!(opened.value("Данные!B7"), Value::Number(6.0));
        assert_eq!(opened.value("Данные!B9"), Value::Number(4.0));
        assert_eq!(opened.formula_of("Данные!C9"), "=A9*B9");
    }
}

#[test]
fn links_notes_and_merged_cells_follow_their_rows() {
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let links = "<mergeCells count=\"1\"><mergeCell ref=\"A4:A5\"/></mergeCells>\
        <hyperlinks><hyperlink ref=\"A1:A3\" location=\"Итоги!A1\"/><hyperlink ref=\"B5\" location=\"Данные!B2\"/></hyperlinks>";
    let notes = "<comment ref=\"A1\"/><comment ref=\"A2\"/><comment ref=\"B5\"/>";
    let mut opened = open(Parts {
        objects: vec![(
            "comments1.xml",
            "spreadsheetml.comments",
            "comments",
            format!("<comments {main}><commentList>{notes}</commentList></comments>"),
        )],
        ..book(links)
    });
    // Прежние строки по порядку: 4, 5, 2, 3.
    opened.sort("A1:D5", 0, true).unwrap();
    let (package, again) = opened.save();
    assert_eq!(again.value("Данные!A2"), Value::text("нет"));
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<mergeCell ref=\"A2:A3\"/>"), "{sheet}");
    for link in [
        "<hyperlink ref=\"A4:A5\" location=\"Итоги!A1\"/>",
        "<hyperlink ref=\"A1\" location=\"Итоги!A1\"/>",
        "<hyperlink ref=\"B3\" location=\"Данные!B2\"/>",
    ] {
        assert!(sheet.contains(link), "{sheet}");
    }
    let notes = part(&package, "xl/comments1.xml");
    for cell in ["A1", "A4", "B3"] {
        assert!(notes.contains(&format!("<comment ref=\"{cell}\"/>")));
    }
}

#[test]
fn contents_unknown_to_the_model_stop_the_sort() {
    let reason = |parts: Parts| {
        let mut opened = open(parts);
        let error = opened.sort("A1:D5", 0, false).unwrap_err();
        assert!(matches!(error, EditError::Unsortable { .. }));
        // Отказ не меняет файл.
        assert!(opened.session.model().structure().is_empty());
        let bytes = opened.file.write(opened.session.model()).unwrap();
        assert_eq!(bytes, opened.bytes);
        error.localize(Language::Russian)
    };
    let expect = |parts: Parts, text: &str| {
        let found = reason(parts);
        assert!(found.contains(text), "{found}");
    };
    // Сортировать разрешено, но ячейки закрыты.
    let mut protected = open(book("<sheetProtection sheet=\"1\" sort=\"0\"/>"));
    let error = protected.sort("A1:D5", 0, false).unwrap_err();
    assert!(matches!(error, EditError::Protected(_)));
    let replaced = |from: &str, to: &str| {
        let mut parts = book("");
        assert!(parts.first.contains(from));
        parts.first = parts.first.replace(from, to);
        parts
    };
    let plain = "<is><t>нет</t></is>";
    let rich = "<is><r><rPr><b/></rPr><t>н</t></r><r><t>ет</t></r></is>";
    expect(replaced(plain, rich), "Данные!A4: текст, части которого");
    expect(
        replaced("<c r=\"B3\">", "<c r=\"B3\" vm=\"1\">"),
        "Данные!B3: рисунок в ячейке",
    );
    expect(
        replaced(
            "<c r=\"B3\"><v>4</v></c>",
            "<c r=\"B3\"><f t=\"dataTable\" ref=\"B3:B4\" r1=\"A2\"/><v>4</v></c>",
        ),
        "Данные!B3:B4: таблица данных",
    );
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let object = |name, kind, relation, body: String| Parts {
        objects: vec![(name, kind, relation, body)],
        ..book("")
    };
    // Рамки примечаний, которые не удалось прочитать, остались бы на месте.
    expect(
        object(
            "drawings/vmlDrawing1.vml",
            "vmlDrawing",
            "vmlDrawing",
            "<xml><br></xml>".into(),
        ),
        "помеха в Данные: ",
    );
    let pivot = |location: &str| {
        object(
            "pivotTables/pivotTable1.xml",
            "spreadsheetml.pivotTable",
            "pivotTable",
            format!(
                "<pivotTableDefinition {main} name=\"Сводная\"><location {location}/></pivotTableDefinition>"
            ),
        )
    };
    expect(pivot("ref=\"D4:F9\""), "Данные!D4:F9: сводная таблица");
    expect(
        pivot("ref=\"F9:G12\" rowPageCount=\"1\""),
        "сводная таблица",
    );
    open(pivot("ref=\"F1:G9\""))
        .sort("A1:D5", 0, false)
        .unwrap();
    let drawing = "<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"><xdr:oneCellAnchor>\
        <xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx=\"9\" cy=\"9\"/><xdr:pic/><xdr:clientData/></xdr:oneCellAnchor></xdr:wsDr>";
    expect(
        object(
            "drawings/drawing2.xml",
            "drawing",
            "drawing",
            drawing.into(),
        ),
        "Данные!B3: рисунок или фигура",
    );
}

#[test]
fn barriers_follow_rows_and_new_contents() {
    let mut parts = book("");
    let rich = "<is><r><rPr><b/></rPr><t>н</t></r><r><t>ет</t></r></is>";
    parts.first = parts.first.replace("<is><t>нет</t></is>", rich);
    let mut opened = open(parts);
    let key = opened.key("Данные!A1");
    let insert = ro_calc::syntax::StructureEdit::InsertRows { at: 0, count: 1 };
    let edit = opened.session.model().edit_structure(key.sheet, insert);
    opened.session.commit(edit.unwrap()).unwrap();
    let error = opened.sort("A2:D6", 0, false).unwrap_err();
    assert!(error.localize(Language::Russian).contains("Данные!A5:"));
    // После ввода другого текста терять нечего.
    opened.enter("Данные!A5", "да");
    opened.sort("A2:D6", 0, false).unwrap();
    opened.save();
}
