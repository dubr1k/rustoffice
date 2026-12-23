//! Вставка и удаление строк и столбцов, переименование листов.

use ro_calc::syntax::StructureEdit;
use ro_calc::{CellKey, Value};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::Package;
use ro_sheets::{EditError, SheetVisibility, Workbook};
use ro_xlsx::XlsxFile;

use crate::support::{Opened, Parts, environment, open, original, part};

const MAIN: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";

/// Лист с таблицей B4:C8, правилами, примечанием к A6 и закреплённой строкой.
fn rich() -> Parts {
    let row = |row: u32, cells: &str| format!("<row r=\"{row}\" spans=\"1:3\">{cells}</row>");
    let number = |cell: &str, value: u32| format!("<c r=\"{cell}\"><v>{value}</v></c>");
    let text = |cell: &str, text: &str| {
        format!("<c r=\"{cell}\" t=\"inlineStr\"><is><t>{text}</t></is></c>")
    };
    let mut rows = row(1, &text("A1", "Отчёт"));
    rows += &row(4, &(text("B4", "Товар") + &text("C4", "Сумма")));
    for index in 5..=8 {
        let cells = number(&format!("A{index}"), index)
            + &text(&format!("B{index}"), "Чай")
            + &number(&format!("C{index}"), index * 10);
        rows += &row(index, &cells);
    }
    rows += "<row r=\"10\" ht=\"30\" customHeight=\"1\"><c r=\"C10\"><f>SUM(C5:C8)</f><v>260</v></c></row>";
    let first = format!(
        "<dimension ref=\"A1:C10\"/><sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"4\" topLeftCell=\"A5\" activePane=\"bottomLeft\" state=\"frozen\"/><selection pane=\"bottomLeft\" activeCell=\"A5\" sqref=\"A5\"/></sheetView></sheetViews>\
         <cols><col min=\"1\" max=\"3\" width=\"12.7109375\" customWidth=\"1\"/></cols><sheetData>{rows}</sheetData>\
         <mergeCells count=\"2\"><mergeCell ref=\"A1:C1\"/><mergeCell ref=\"A12:A13\"/></mergeCells>\
         <conditionalFormatting sqref=\"C5:C8\"><cfRule type=\"expression\" priority=\"1\"><formula>C5&gt;$C$10/4</formula></cfRule></conditionalFormatting>\
         <conditionalFormatting sqref=\"A6\"><cfRule type=\"expression\" priority=\"2\"><formula>A6=A5</formula></cfRule></conditionalFormatting>\
         <dataValidations count=\"1\"><dataValidation type=\"list\" sqref=\"A5:A8\"><formula1>Итоги!$A$1:$A$3</formula1></dataValidation></dataValidations>\
         <hyperlinks><hyperlink ref=\"A8\" location=\"Итоги!B1\"/><hyperlink ref=\"A6\" location=\"Данные!A1\"/></hyperlinks>\
         <rowBreaks count=\"1\" manualBreakCount=\"1\"><brk id=\"8\" max=\"16383\" man=\"1\"/></rowBreaks>\
         <legacyDrawing r:id=\"rId3\"/><tableParts count=\"1\"><tablePart r:id=\"rId1\"/></tableParts>\
         <extLst><ext uri=\"{{05C60535-1F16-4fd2-B633-F4F36F0B64E0}}\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\"><x14:sparklineGroups xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\"><x14:sparklineGroup><x14:sparklines>\
         <x14:sparkline><xm:f>Данные!C5:C8</xm:f><xm:sqref>D6</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst>"
    );
    let second = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Итог</t></is></c>\
         <c r=\"B1\"><f>SUM(Данные!C5:C6)</f><v>110</v></c></row>\
         <row r=\"3\"><c r=\"B3\"><f t=\"shared\" ref=\"B3:B5\" si=\"0\">Данные!C5*2</f><v>100</v></c></row>\
         <row r=\"4\"><c r=\"B4\"><f t=\"shared\" si=\"0\"/><v>120</v></c></row>\
         <row r=\"5\"><c r=\"B5\"><f t=\"shared\" si=\"0\"/><v>140</v></c></row></sheetData><drawing r:id=\"rId1\"/>";
    let table = format!(
        "<table {MAIN} id=\"1\" name=\"Продажи\" displayName=\"Продажи\" ref=\"B4:C8\"><autoFilter ref=\"B4:C8\"/><tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Товар\"/><tableColumn id=\"2\" name=\"Сумма\"/></tableColumns></table>"
    );
    let comments = format!(
        "<comments {MAIN}><authors><author>Ира</author></authors><commentList><comment ref=\"A6\" authorId=\"0\"><text><t>Проверить</t></text></comment></commentList></comments>"
    );
    let frames = "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><v:shape id=\"s1\"><x:ClientData ObjectType=\"Note\"><x:Anchor>1, 15, 4, 2, 3, 15, 8, 16</x:Anchor><x:Row>5</x:Row><x:Column>0</x:Column></x:ClientData></v:shape></xml>";
    Parts {
        first,
        second: second.into(),
        workbook: "<definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">Данные!$A$1:$C$10</definedName>\
            <definedName name=\"_xlnm.Print_Titles\" localSheetId=\"0\">Данные!$4:$4</definedName>\
            <definedName name=\"Суммы\">Данные!$C$5:$C$8</definedName></definedNames>".into(),
        objects: vec![
            ("tables/table1.xml", "spreadsheetml.table", "table", table),
            ("comments1.xml", "spreadsheetml.comments", "comments", comments),
            ("drawings/vmlDrawing1.vml", "vmlDrawing", "vmlDrawing", frames.into()),
        ],
        extra: Vec::new(),
    }
}

impl Opened {
    fn restructure(&mut self, sheet: &str, edit: StructureEdit) {
        let sheet = self.key(&format!("{sheet}!A1")).sheet;
        let edit = self.session.model().edit_structure(sheet, edit).unwrap();
        self.session.commit(edit).unwrap();
    }

    fn rename(&mut self, from: &str, to: &str) {
        let sheet = self.key(&format!("{from}!A1")).sheet;
        let edit = self.session.model().rename_sheet(sheet, to);
        self.session.commit(edit).unwrap();
    }

    fn formula(&self, address: &str) -> String {
        let key = self.key(address);
        self.session.model().edit_text(key, Language::English)
    }
}

fn contains(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "нет {part} в {text}");
    }
}

#[test]
fn inserted_rows_move_everything_on_the_sheet() {
    let mut opened = open(rich());
    opened.restructure("Данные", StructureEdit::InsertRows { at: 5, count: 2 });
    let (package, saved) = opened.save();
    assert_eq!(saved.value("Данные!C12"), Value::Number(260.0));
    assert_eq!(saved.formula("Данные!C12"), "=SUM(C5:C10)");
    assert_eq!(saved.formula("Итоги!B1"), "=SUM(Данные!C5:C8)");
    assert_eq!(saved.formula("Итоги!B4"), "=Данные!C8*2");
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    contains(
        &sheet,
        &[
            "<dimension ref=\"A1:C12\"/>",
            "ySplit=\"4\" topLeftCell=\"A5\"",
            "<row r=\"12\" ht=\"30\" customHeight=\"1\">",
            "<mergeCell ref=\"A14:A15\"/>",
            "sqref=\"C5:C10\"",
            "C5&gt;$C$12/4",
            "sqref=\"A5:A10\"",
            "ref=\"A10\" location=\"Итоги!B1\"",
            "<brk id=\"10\"",
            "<xm:f>Данные!C5:C10</xm:f><xm:sqref>D8</xm:sqref>",
        ],
    );
    let table = part(&package, "xl/tables/table1.xml");
    contains(&table, &["ref=\"B4:C10\"><autoFilter ref=\"B4:C10\"/>"]);
    contains(&part(&package, "xl/comments1.xml"), &["ref=\"A8\""]);
    contains(
        &part(&package, "xl/drawings/vmlDrawing1.vml"),
        &["1, 15, 6, 2, 3, 15, 10, 16", "<x:Row>7</x:Row>"],
    );
    contains(
        &part(&package, "xl/workbook.xml"),
        &["Данные!$A$1:$C$12", "Данные!$4:$4", "Данные!$C$5:$C$10"],
    );
    assert!(!package.contains("xl/calcChain.xml"));
    // Формулы вне затронутых строк остались общей группой или стали своими,
    // а чужие части файла прежние.
    for name in ["xl/styles.xml", "xl/sharedStrings.xml"] {
        assert_eq!(part(&package, name), original(&opened, name));
    }
}

#[test]
fn deleted_rows_take_their_objects_away() {
    let mut opened = open(rich());
    opened.restructure("Данные", StructureEdit::DeleteRows { at: 5, count: 1 });
    let (package, saved) = opened.save();
    assert_eq!(saved.value("Данные!C9"), Value::Number(200.0));
    assert_eq!(saved.formula("Итоги!B1"), "=SUM(Данные!C5:C5)");
    assert_eq!(saved.formula("Итоги!B4"), "=Данные!#REF!*2");
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    contains(
        &sheet,
        &["sqref=\"C5:C7\"", "C5&gt;$C$9/4", "ref=\"A7\" location"],
    );
    for gone in ["A6=A5", "sparkline", "location=\"Данные!A1\"", "extLst"] {
        assert!(!sheet.contains(gone), "{gone} осталось в {sheet}");
    }
    assert!(!part(&package, "xl/comments1.xml").contains("<comment "));
    assert!(!part(&package, "xl/drawings/vmlDrawing1.vml").contains("shape"));
}

#[test]
fn lost_frozen_rows_and_print_titles_disappear() {
    let mut parts = rich();
    parts.objects.clear();
    parts.first = parts.first.replace(
        "<legacyDrawing r:id=\"rId3\"/><tableParts count=\"1\"><tablePart r:id=\"rId1\"/></tableParts>",
        "",
    );
    let mut opened = open(parts);
    opened.restructure("Данные", StructureEdit::DeleteRows { at: 0, count: 4 });
    let (package, saved) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("<pane") && !sheet.contains("<selection"));
    contains(
        &sheet,
        &["<mergeCells count=\"1\"><mergeCell ref=\"A8:A9\"/>"],
    );
    let book = part(&package, "xl/workbook.xml");
    assert!(!book.contains("Print_Titles"));
    contains(&book, &["Данные!$A$1:$C$6"]);
    assert_eq!(saved.value("Данные!A1"), Value::Number(5.0));
}

#[test]
fn columns_move_charts_widths_and_filters() {
    let mut parts = Parts::default();
    parts.second = parts.second.replace(
        "<drawing",
        "<autoFilter ref=\"A1:B5\"><filterColumn colId=\"1\"><filters><filter val=\"37.5\"/></filters></filterColumn></autoFilter><drawing",
    );
    let mut opened = open(parts);
    opened.restructure("Данные", StructureEdit::InsertColumns { at: 1, count: 1 });
    opened.restructure("Итоги", StructureEdit::InsertColumns { at: 1, count: 2 });
    opened.enter("Данные!B2", "7");
    let (package, saved) = opened.save();
    assert_eq!(saved.formula("Итоги!D1"), "=Данные!A2*Данные!C2");
    assert_eq!(saved.formula("Итоги!D4"), "=$D$1+ROW()");
    assert_eq!(saved.value("Данные!C1"), Value::text("Цена"));
    contains(
        &part(&package, "xl/worksheets/sheet1.xml"),
        &["<c r=\"B2\"><v>7</v></c>", "<c r=\"C2\" s=\"1\">"],
    );
    contains(
        &part(&package, "xl/worksheets/sheet2.xml"),
        &["<autoFilter ref=\"A1:D5\"><filterColumn colId=\"3\">"],
    );
    contains(
        &part(&package, "xl/charts/chart1.xml"),
        &["Итоги!$A$1", "Итоги!$D$1", "<c:v>37.5</c:v>"],
    );
    contains(
        &part(&package, "xl/drawings/drawing1.xml"),
        &["<xdr:col>5</xdr:col>", "<xdr:col>11</xdr:col>"],
    );
    let layout = &saved.session.model().layouts[0];
    assert_eq!(layout.widths.len(), 4);
}

#[test]
fn renamed_sheet_keeps_every_link() {
    let mut opened = open(rich());
    opened.rename("Данные", "Продажи 2027");
    opened.rename("Итоги", "Итог");
    let (package, saved) = opened.save();
    assert_eq!(saved.formula("Итог!B1"), "=SUM('Продажи 2027'!C5:C6)");
    contains(
        &part(&package, "xl/workbook.xml"),
        &[
            "<sheet name=\"Продажи 2027\"",
            "<sheet name=\"Итог\"",
            "'Продажи 2027'!$C$5:$C$8",
            "'Продажи 2027'!$4:$4",
        ],
    );
    contains(
        &part(&package, "xl/worksheets/sheet1.xml"),
        &[
            "Итог!$A$1:$A$3",
            "location=\"Итог!B1\"",
            "location=\"'Продажи 2027'!A1\"",
            "'Продажи 2027'!C5:C8",
        ],
    );
    contains(&part(&package, "xl/charts/chart1.xml"), &["Итог!$B$1"]);
    // Имена нельзя повторить, а прежнее после переименования свободно.
    let model = opened.session.model();
    let sheet = model.first_sheet().unwrap();
    let twice = model.rename_sheet(sheet, "итог");
    assert!(opened.session.commit(twice).is_err());
}

#[test]
fn undone_changes_leave_the_file_untouched() {
    let mut opened = open(rich());
    opened.restructure("Данные", StructureEdit::DeleteRows { at: 5, count: 2 });
    opened.rename("Данные", "Другой");
    opened.restructure("Другой", StructureEdit::InsertColumns { at: 0, count: 1 });
    assert_eq!(opened.session.model().structure().len(), 3);
    while opened.session.undo() {}
    assert!(opened.session.model().structure().is_empty());
    let bytes = opened.file.write(opened.session.model()).unwrap();
    assert!(bytes == opened.bytes, "файл изменился после отмены");
    // Повтор записывает то же самое, что и первая правка.
    while opened.session.redo() {}
    let (_, saved) = opened.save();
    assert_eq!(saved.formula("Другой!D8"), "=SUM(D5:D6)");
}

#[test]
fn rule_formulas_follow_the_first_cell() {
    let mut parts = Parts::default();
    parts.first = parts.first.replace(
        "sqref=\"A2\"><cfRule type=\"cellIs\" priority=\"1\" operator=\"greaterThan\"><formula>5</formula>",
        "sqref=\"A2:A9\"><cfRule type=\"expression\" priority=\"1\"><formula>A2&lt;&gt;A1</formula>",
    );
    let rule = |edits: &[StructureEdit]| {
        let mut opened = open(Parts {
            first: parts.first.clone(),
            ..Parts::default()
        });
        for edit in edits {
            opened.restructure("Данные", *edit);
        }
        let (package, _) = opened.save();
        let sheet = part(&package, "xl/worksheets/sheet1.xml");
        let start = sheet.find("sqref=").unwrap();
        let end = sheet.find("</formula>").unwrap();
        sheet[start..end].replace(
            "\"><cfRule type=\"expression\" priority=\"1\"><formula>",
            " ",
        )
    };
    let insert = |at| StructureEdit::InsertRows { at, count: 1 };
    let delete = |at, count| StructureEdit::DeleteRows { at, count };
    // Правило сравнивает ячейку с соседом сверху, куда бы ни встала строка.
    assert_eq!(rule(&[insert(0)]), "sqref=\"A3:A10 A3&lt;&gt;A2");
    assert_eq!(rule(&[insert(1)]), "sqref=\"A3:A10 A3&lt;&gt;A2");
    assert_eq!(rule(&[insert(4)]), "sqref=\"A2:A10 A2&lt;&gt;A1");
    assert_eq!(rule(&[delete(1, 1)]), "sqref=\"A2:A8 A2&lt;&gt;A1");
    assert_eq!(rule(&[delete(0, 1)]), "sqref=\"A1:A8 A1&lt;&gt;A1048576");
    assert_eq!(
        rule(&[delete(0, 1), insert(0)]),
        "sqref=\"A2:A9 A2&lt;&gt;A1"
    );
}

#[test]
fn several_print_areas_and_lost_rules_do_not_prevent_changes() {
    let mut parts = Parts {
        workbook: "<definedNames><definedName name=\"_xlnm.Print_Titles\" localSheetId=\"0\">Данные!$A:$B,Данные!$2:$3</definedName></definedNames>".into(),
        ..Parts::default()
    };
    parts.first.push_str("<extLst><ext uri=\"{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\"><x14:dataValidations count=\"1\" xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\"><x14:dataValidation type=\"list\"><x14:formula1><xm:f>#REF!</xm:f></x14:formula1><xm:sqref>#REF!</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst>");
    let mut opened = open(parts);
    opened.restructure("Данные", StructureEdit::InsertRows { at: 0, count: 1 });
    let (package, _) = opened.save();
    contains(
        &part(&package, "xl/workbook.xml"),
        &[">Данные!$A:$B,Данные!$3:$4<"],
    );
    contains(
        &part(&package, "xl/worksheets/sheet1.xml"),
        &["<xm:sqref>#REF!</xm:sqref>"],
    );
}

#[test]
fn a_sheet_is_added_beside_form_controls() {
    let mut parts = Parts::default();
    parts
        .first
        .push_str("<controls><control shapeId=\"1\" r:id=\"rId9\"/></controls>");
    let mut opened = open(parts);
    let edit = opened.session.model().add_sheet(Some("Новый"), None);
    opened.session.commit(edit.unwrap()).unwrap();
    let (package, _) = opened.save();
    contains(
        &part(&package, "xl/workbook.xml"),
        &["name=\"Новый\" sheetId=\"3\""],
    );
    contains(
        &part(&package, "xl/worksheets/sheet1.xml"),
        &["<control shapeId=\"1\""],
    );
}

#[test]
fn locks_explain_what_prevents_the_change() {
    let attempt = |parts: Parts, rename: bool| {
        let opened = open(parts);
        let mut session = opened.session;
        let sheet = session.model().first_sheet().unwrap();
        let edit = if rename {
            session.model().rename_sheet(sheet, "Новый")
        } else {
            let edit = StructureEdit::InsertRows { at: 0, count: 1 };
            session.model().edit_structure(sheet, edit).unwrap()
        };
        match session.commit(edit) {
            Ok(_) => None,
            Err(EditError::Locked(reason) | EditError::Protected(reason)) => {
                Some(reason.get(Language::Russian))
            }
            Err(error) => panic!("{error:?}"),
        }
    };
    let with_first = |text: &str| {
        let mut parts = Parts::default();
        parts.first.push_str(text);
        parts
    };
    let protected = || {
        let mut parts = Parts::default();
        let at = parts.first.find("<conditionalFormatting").unwrap();
        parts.first.insert_str(at, "<sheetProtection sheet=\"1\"/>");
        parts
    };
    assert_eq!(attempt(protected(), false), Some("вставка строк"));
    assert_eq!(attempt(protected(), true), None);
    let book = || Parts {
        workbook: "<workbookProtection lockStructure=\"1\"/>".into(),
        ..Parts::default()
    };
    assert_eq!(attempt(book(), false), None);
    assert_eq!(attempt(book(), true), Some("защита структуры книги"));
    let broken = || Parts {
        workbook:
            "<definedNames><definedName name=\"Имя\">Данные!A1:::B2</definedName></definedNames>"
                .into(),
        ..Parts::default()
    };
    let reason = "формула правила, имени или диаграммы, которую RustOffice не распознал";
    assert_eq!(attempt(broken(), false), Some(reason));
    assert_eq!(attempt(broken(), true), Some(reason));
    let controls = with_first("<controls><control shapeId=\"1\" r:id=\"rId9\"/></controls>");
    assert!(
        attempt(controls, true)
            .unwrap()
            .contains("элементы управления")
    );
    let pivot = Parts {
        objects: vec![(
            "pivotTables/pivotTable1.xml",
            "spreadsheetml.pivotTable",
            "pivotTable",
            format!("<pivotTableDefinition {MAIN} name=\"Сводная\"/>"),
        )],
        ..Parts::default()
    };
    assert_eq!(attempt(pivot, false), Some("сводная таблица на листе"));
}

#[test]
fn pivot_sources_follow_their_data() {
    let mut opened = open(Parts {
        extra: vec![(
            "pivotCache/pivotCacheDefinition1.xml",
            "spreadsheetml.pivotCacheDefinition",
            "pivotCacheDefinition",
            format!(
                "<pivotCacheDefinition {MAIN}><cacheSource type=\"worksheet\"><worksheetSource ref=\"A1:B2\" sheet=\"Данные\"/></cacheSource></pivotCacheDefinition>"
            ),
        )],
        ..Parts::default()
    });
    opened.restructure("Данные", StructureEdit::InsertRows { at: 1, count: 3 });
    opened.rename("Данные", "Новый");
    let (package, _) = opened.save();
    contains(
        &part(&package, "xl/pivotCache/pivotCacheDefinition1.xml"),
        &["ref=\"A1:B5\" sheet=\"Новый\""],
    );
}

/// Случайные правки структуры вперемешку с вводом: запись проходит проверку,
/// а отмена возвращает исходный файл.
#[test]
fn random_structure_edits_survive_saving() {
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = |limit: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % limit) as u32
    };
    let visible = |model: &Workbook| {
        let layouts = model.layouts.iter();
        layouts
            .filter(|layout| layout.visibility == SheetVisibility::Visible)
            .map(|layout| layout.id)
            .collect::<Vec<_>>()
    };
    for round in 0..40 {
        let mut opened = open(if round % 2 == 0 {
            rich()
        } else {
            Parts::default()
        });
        let mut applied = 0;
        for _ in 0..6 {
            let sheets = visible(opened.session.model());
            let sheet = sheets[random(sheets.len() as u64) as usize];
            let (at, count) = (random(12), 1 + random(3));
            let edit = match random(5) {
                0 => StructureEdit::InsertRows { at, count },
                1 => StructureEdit::DeleteRows { at, count },
                2 => StructureEdit::InsertColumns { at: at / 3, count },
                3 => StructureEdit::DeleteColumns { at: at / 3, count },
                _ => {
                    let cell = ro_calc::Cell::new(at, random(4));
                    let key = CellKey::new(sheet, cell);
                    let model = opened.session.model();
                    let edit = model.enter(key, "=A1+1", Language::English).unwrap();
                    applied += u32::from(opened.session.commit(edit).is_ok());
                    continue;
                }
            };
            let Ok(edit) = opened.session.model().edit_structure(sheet, edit) else {
                continue;
            };
            applied += u32::from(opened.session.commit(edit).is_ok());
        }
        // Запись сама читает результат и сравнивает его с моделью.
        let bytes = opened.file.write(opened.session.model()).unwrap();
        XlsxFile::open(bytes, Limits::default(), environment()).unwrap();
        for _ in 0..applied {
            assert!(opened.session.undo());
        }
        let bytes = opened.file.write(opened.session.model()).unwrap();
        let (before, after) = (
            Package::open(opened.bytes.clone(), Limits::default()).unwrap(),
            Package::open(bytes, Limits::default()).unwrap(),
        );
        for name in before.part_names() {
            assert_eq!(part(&before, name), part(&after, name), "{round}: {name}");
        }
    }
}
