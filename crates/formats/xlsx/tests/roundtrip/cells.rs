//! Ячейки, стили, имена и кэш диаграмм.

use ro_calc::{CalculationState, Cell, CellKey, ErrorKind, FormulaKind, Range, Value, ValueSource};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_sheets::{HorizontalAlign, Operation, Selection, SheetsSession, Workbook};
use ro_xlsx::XlsxFile;

use crate::support::{CHART, Parts, environment, open, original, part};

#[test]
fn reads_values_formats_and_charts() {
    let opened = open(Parts::default());
    let model = opened.session.model();
    assert_eq!(opened.value("Данные!A1"), Value::text("Количество"));
    assert_eq!(opened.value("Данные!B1"), Value::text("Цена"));
    assert_eq!(opened.value("Итоги!B5"), Value::Number(42.5));
    let view = model.book.view(opened.key("Итоги!B1"));
    assert_eq!(
        (view.source, view.state),
        (ValueSource::Cached, CalculationState::Current)
    );
    assert_eq!(
        model.edit_text(opened.key("Итоги!B4"), Language::Russian),
        "=$B$1+СТРОКА()"
    );
    let price = model.shown(opened.key("Данные!B2"), Language::Russian);
    assert_eq!(
        (price.text.as_str(), price.color),
        ("12,50 ₽", Some([192, 0, 0]))
    );
    assert!(model.format(opened.key("Данные!B2")).bold);
    let chart = &model.layouts[1].charts[0];
    assert_eq!(chart.chart.title.as_deref(), Some("Итог месяца"));
    assert_eq!(chart.chart.series[0].values.points, [Some(37.5)]);
    assert_eq!(
        model.book.names().len(),
        1,
        "служебные имена не попадают в расчёт"
    );
    // Условное форматирование показывается, предупреждать не о чем.
    assert!(opened.file.notices().is_empty());
    // 12 цифр и поля: 89 пикселей.
    assert_eq!(model.layouts[0].width(0), 66.75);
}

#[test]
fn untouched_workbook_keeps_every_byte() {
    let opened = open(Parts::default());
    assert_eq!(
        opened.file.write(opened.session.model()).unwrap(),
        opened.bytes
    );
}

/// X01: количество 3 → 4, итог 37,5 → 50, диаграмма следует за ячейкой.
#[test]
fn quantity_changes_total_and_chart_cache() {
    let mut opened = open(Parts::default());
    opened.enter("Данные!A2", "4");
    assert_eq!(opened.value("Итоги!B1"), Value::Number(50.0));
    let (package, saved) = opened.save();
    let first = original(&opened, "xl/worksheets/sheet1.xml");
    let expected = first.replace("<c r=\"A2\"><v>3</v></c>", "<c r=\"A2\"><v>4</v></c>");
    assert_eq!(part(&package, "xl/worksheets/sheet1.xml"), expected);
    let second = part(&package, "xl/worksheets/sheet2.xml");
    assert!(
        second.contains("<c r=\"B1\"><f>Данные!A2*Данные!B2</f><v>50</v></c>"),
        "{second}"
    );
    assert!(
        second.contains("<f t=\"shared\" si=\"0\"/><v>55</v>"),
        "{second}"
    );
    let chart = part(&package, "xl/charts/chart1.xml");
    assert_eq!(chart, CHART.replace("<c:v>37.5</c:v>", "<c:v>50</c:v>"));
    assert!(part(&package, "xl/workbook.xml").contains("fullCalcOnLoad=\"1\""));
    let names: Vec<&str> = package.part_names().collect();
    assert!(
        names.contains(&"xl/calcChain.xml"),
        "состав формул не менялся"
    );
    assert_eq!(saved.value("Итоги!B1"), Value::Number(50.0));
    opened.session.undo();
    assert_eq!(opened.save().1.bytes, opened.bytes);
}

#[test]
fn new_cells_keep_order_and_styles() {
    let mut opened = open(Parts::default());
    opened.enter("Данные!D2", "=СУММ(A2:B2)");
    opened.enter("Данные!C2", " текст <&> ");
    opened.enter("Данные!A5", "5%");
    opened.enter("Данные!A4", "Количество");
    opened.enter("Данные!B4", "19.12.2026");
    let selection = Selection::cell(opened.key("Данные!B2"));
    let edit = opened
        .session
        .model()
        .restyle(&selection, |format| {
            format.italic = true;
            format.fill = Some([255, 255, 0]);
            format.horizontal = HorizontalAlign::Center;
        })
        .unwrap();
    opened.session.commit(edit).unwrap();
    let (package, saved) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<c r=\"C2\" t=\"inlineStr\"><is><t xml:space=\"preserve\"> текст &lt;&amp;&gt; </t></is></c><c r=\"D2\"><f>SUM(A2:B2)</f><v>15.5</v></c></row>"), "{sheet}");
    assert!(
        sheet.contains("<row r=\"4\"><c r=\"A4\" t=\"s\"><v>0</v></c>"),
        "{sheet}"
    );
    assert!(sheet.contains("<conditionalFormatting"));
    let styles = part(&package, "xl/styles.xml");
    assert!(styles.contains("<cellXfs count=\"5\">"), "{styles}");
    assert!(
        styles
            .contains("<alignment indent=\"1\" horizontal=\"center\"/><protection locked=\"0\"/>"),
        "{styles}"
    );
    assert!(!package.contains("xl/calcChain.xml"), "появилась формула");
    let model = saved.session.model();
    assert_eq!(
        model.shown(saved.key("B4"), Language::Russian).text,
        "19.12.2026"
    );
    assert_eq!(model.shown(saved.key("A5"), Language::Russian).text, "5%");
    let format = model.format(saved.key("B2"));
    assert!(format.bold && format.italic && format.fill == Some([255, 255, 0]));
    assert_eq!(format.number.code(), "#,##0.00\\ \"₽\"");
}

#[test]
fn sparse_rows_keep_height_and_empty_styled_cells_between_values() {
    let opened = open(Parts::default());
    let mut model = opened.session.model().clone();
    let left = opened.key("A10");
    let right = opened.key("F10");
    let style = model.style(opened.key("B2"));
    model.layouts[0].heights.insert(7, 27.0);
    model.layouts[0].styles.insert(Cell::new(9, 2), style);
    model.layouts[0].styles.insert(right.cell, style);
    model.book.set_value(right, Value::Number(12.0)).unwrap();
    model.book.set_value(left, Value::Number(8.0)).unwrap();
    let bytes = opened.file.write(&model).unwrap();
    let (_, saved) = XlsxFile::open(bytes, Limits::default(), environment()).unwrap();
    assert_eq!(saved.layouts[0].heights.get(&7), Some(&27.0));
    assert_eq!(saved.style(opened.key("C10")), style);
    assert_eq!(saved.style(right), style);
    assert_eq!(saved.book.value(left), Value::Number(8.0));
    assert_eq!(saved.book.value(right), Value::Number(12.0));
}

#[test]
fn replacing_first_shared_formula_keeps_the_rest() {
    let mut opened = open(Parts::default());
    opened.enter("Итоги!B3", "7");
    let (package, saved) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet2.xml");
    assert!(
        sheet.contains("<c r=\"B4\"><f>$B$1+ROW()</f><v>41.5</v></c>"),
        "{sheet}"
    );
    assert!(!sheet.contains("t=\"shared\""), "{sheet}");
    let text = saved
        .session
        .model()
        .edit_text(saved.key("Итоги!B5"), Language::English);
    assert_eq!(text, "=$B$1+ROW()");
}

/// X03: разлив с занятой ячейкой и старая формула массива.
#[test]
fn dynamic_array_spills_and_survives_saving() {
    let parts = Parts {
        first: "<sheetData><row r=\"1\"><c r=\"A1\"/><c r=\"D1\"><f t=\"array\" ref=\"D1:D2\">B5:B6*2</f><v>0</v></c></row>\
            <row r=\"2\"><c r=\"B2\"><v>9</v></c><c r=\"D2\"><v>0</v></c></row></sheetData>".into(),
        ..Parts::default()
    };
    let mut opened = open(parts);
    opened.enter("A1", "=ПОСЛЕД(2;2)");
    assert_eq!(opened.value("A1"), Value::Error(ErrorKind::Spill));
    // Освобождение ячейки действует и после повторного открытия.
    let (package, mut opened) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<c r=\"A1\" t=\"e\" cm=\"1\"><f t=\"array\" ref=\"A1\">_xlfn.SEQUENCE(2,2)</f><v>#VALUE!</v></c>"), "{sheet}");
    opened.enter("B2", "");
    for (address, number) in [("A1", 1.0), ("B1", 2.0), ("A2", 3.0), ("B2", 4.0)] {
        assert_eq!(opened.value(address), Value::Number(number));
    }
    let (package, mut saved) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("ref=\"A1:B2\""), "{sheet}");
    assert!(part(&package, "xl/metadata.xml").contains("fDynamic=\"1\""));
    let model = saved.session.model();
    assert_eq!(
        model.book.formula(saved.key("A1")).unwrap().kind,
        FormulaKind::Dynamic
    );
    assert_eq!(
        model.book.spill_range(saved.key("A1")),
        Range::parse("A1:B2")
    );
    let array = FormulaKind::Array {
        rows: 2,
        columns: 1,
    };
    assert_eq!(model.book.formula(saved.key("D1")).unwrap().kind, array);
    // Вторая запись меняет только область разлива.
    saved.enter("A1", "=ПОСЛЕД(3;1)");
    let (package, last) = saved.save();
    assert!(part(&package, "xl/worksheets/sheet1.xml").contains("ref=\"A1:A3\""));
    assert_eq!(last.value("B2"), Value::Blank);
    assert_eq!(last.value("A3"), Value::Number(3.0));
}

/// X04: имя через LAMBDA, LET и ручной пересчёт.
#[test]
fn names_and_manual_calculation() {
    let parts = Parts {
        workbook: "<calcPr calcMode=\"manual\"/>".into(),
        ..Parts::default()
    };
    let mut opened = open(parts);
    let edit = opened
        .session
        .model()
        .set_name("Удвоить", "=LAMBDA(x;x*2)", Language::Russian)
        .unwrap();
    opened.session.commit(edit).unwrap();
    opened.enter("A3", "=LET(n;Удвоить(A2);n+1)");
    assert_eq!(opened.value("A3"), Value::Number(7.0));
    opened.enter("A2", "10");
    let stale = opened.session.model().book.view(opened.key("A3"));
    assert_eq!(
        (stale.value, stale.state),
        (Value::Number(7.0), CalculationState::Stale)
    );
    let (package, saved) = opened.save();
    let book = part(&package, "xl/workbook.xml");
    assert!(
        book.contains(
            "<definedName name=\"Удвоить\">_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)</definedName>"
        ),
        "{book}"
    );
    assert!(
        !book.contains("fullCalcOnLoad"),
        "ручной режим не нарушается: {book}"
    );
    let mut workbook: Workbook = saved.session.model().clone();
    workbook.book.calculate_all();
    assert_eq!(workbook.book.value(saved.key("A3")), Value::Number(21.0));
}

#[test]
fn byrow_preserves_the_function_argument_across_xlsx() {
    let mut opened = open(Parts::default());
    opened.enter("A3", "=BYROW({1;2:3;4};СУММ)");
    let (package, saved) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("_xlfn.BYROW({1,2;3,4},_xleta.SUM)"));
    let mut wb = saved.session.model().clone();
    wb.book.calculate_all();
    assert_eq!(wb.book.value(saved.key("A3")), Value::Number(3.0));
    assert_eq!(wb.book.value(saved.key("A4")), Value::Number(7.0));
}

#[test]
fn optional_lambda_parameters_survive_reopening_and_recalculation() {
    let mut opened = open(Parts::default());
    opened.enter("A3", "=LAMBDA(a;[b];ЕСЛИ(ISOMITTED(b);a;a+b))(4)");
    opened.enter("A4", "=LAMBDA(a;[b];ЕСЛИ(ISOMITTED(b);a;a+b))(4;6)");
    let (package, saved) = opened.save();
    let sheet = part(&package, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("_xlfn.LAMBDA(_xlpm.a,_xlop.b,IF(_xlfn.ISOMITTED(_xlpm.b)"));
    let mut wb = saved.session.model().clone();
    wb.book.calculate_all();
    assert_eq!(wb.book.value(saved.key("A3")), Value::Number(4.0));
    assert_eq!(wb.book.value(saved.key("A4")), Value::Number(10.0));
}

/// X05: внешняя ссылка и пользовательская функция не вычисляются и не теряются.
#[test]
fn external_sources_stay_cached() {
    let parts = Parts {
        second: "<sheetData><row r=\"1\"><c r=\"B1\"><f>[1]Лист1!$A$1+Данные!A2</f><v>100</v></c>\
            <c r=\"C1\"><f>МояФункция(Данные!A2)</f><v>5</v></c><c r=\"D1\"><f>((</f><v>8</v></c></row></sheetData>".into(),
        ..Parts::default()
    };
    let mut opened = open(parts);
    opened.enter("Данные!A2", "4");
    for (address, number) in [("Итоги!B1", 100.0), ("Итоги!C1", 5.0), ("Итоги!D1", 8.0)]
    {
        assert_eq!(opened.value(address), Value::Number(number));
    }
    let state = |address: &str| opened.session.model().book.view(opened.key(address)).state;
    assert!(matches!(
        state("Итоги!B1"),
        CalculationState::Unsupported(_)
    ));
    assert!(matches!(
        state("Итоги!C1"),
        CalculationState::Unsupported(_)
    ));
    let (package, _) = opened.save();
    assert_eq!(
        part(&package, "xl/worksheets/sheet2.xml"),
        original(&opened, "xl/worksheets/sheet2.xml")
    );
}

#[test]
fn column_width_and_clearing() {
    let mut opened = open(Parts::default());
    let sheet = opened.key("A1").sheet;
    let change =
        |operation| ro_sheets::SheetsTransaction::single(ro_i18n::Phrase::new("ш", "w"), operation);
    let width = Operation::SetWidth {
        sheet,
        column: 1,
        width: Some(150.0),
    };
    opened.session.commit(change(width)).unwrap();
    let height = Operation::SetHeight {
        sheet,
        row: 1,
        height: Some(30.0),
    };
    opened.session.commit(change(height)).unwrap();
    opened.enter("B2", "");
    opened.enter("A2", "");
    let (package, saved) = opened.save();
    let xml = part(&package, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<col min=\"1\" max=\"1\" width=\"12.7109375\" customWidth=\"1\"/><col min=\"2\" max=\"2\" width=\"28.5703125\" customWidth=\"1\"/><col min=\"3\" max=\"3\""), "{xml}");
    assert!(
        xml.contains("<row customHeight=\"1\" ht=\"30\" r=\"2\"><c r=\"B2\" s=\"1\"/></row>")
            || xml
                .contains("<row ht=\"30\" customHeight=\"1\" r=\"2\"><c r=\"B2\" s=\"1\"/></row>"),
        "{xml}"
    );
    assert_eq!(saved.session.model().layouts[0].width(1), 150.0);
    assert_eq!(saved.value("Итоги!B1"), Value::Number(0.0));
}

#[test]
fn blank_workbook_accepts_edits() {
    let (file, workbook) = XlsxFile::blank(environment()).unwrap();
    let mut session = SheetsSession::new(workbook);
    let key = CellKey::new(
        session.model().first_sheet().unwrap(),
        Cell::parse("B2").unwrap(),
    );
    let edit = session
        .model()
        .enter(key, "=1/3", Language::Russian)
        .unwrap();
    session.commit(edit).unwrap();
    let bytes = file.write(session.model()).unwrap();
    let (_, saved) = XlsxFile::open(bytes, Limits::default(), environment()).unwrap();
    assert_eq!(saved.book.value(key), Value::Number(1.0 / 3.0));
    assert_eq!(saved.book.sheets()[0].name, "Лист1");
}

/// Случайные правки: каждую запись сверяет сам `write`.
#[test]
fn random_edits_survive_saving() {
    let mut state = 0x2026_1219_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit as u64) as usize
    };
    let entries = [
        "",
        "1,5",
        "текст",
        "'007",
        "=A1&B2",
        "=СУММ(A1:B5)",
        "=ПОСЛЕД(2;2)",
        "истина",
        "#Н/Д",
        "12%",
        "01.02.2026",
        "=B3*2",
        "=СОРТ(A1:A5)",
        "a\nb",
        "=1/0",
    ];
    for _ in 0..40 {
        let mut opened = open(Parts::default());
        for _ in 0..12 {
            let sheet = ["Данные", "Итоги"][random(2)];
            let address = format!(
                "{sheet}!{}{}",
                ["A", "B", "C", "D"][random(4)],
                random(7) + 1
            );
            let key = opened.key(&address);
            let model = opened.session.model();
            let corner = Cell::new(
                key.cell.row + random(3) as u32,
                key.cell.column + random(2) as u32,
            );
            let selection = Selection {
                sheet: key.sheet,
                active: key.cell,
                anchor: corner,
            };
            let edit = match random(6) {
                0 => model.fill(&selection),
                1 => model.clear(&selection),
                2 => model.restyle(&selection, |format| format.bold = !format.bold),
                _ => model.enter(key, entries[random(entries.len())], Language::Russian),
            };
            let Ok(edit) = edit else { continue };
            if opened.session.commit(edit).is_ok() && random(5) == 0 {
                opened.session.undo();
            }
        }
        if let Err(error) = opened.file.write(opened.session.model()) {
            panic!("{error}");
        }
        while opened.session.undo() {}
        assert_eq!(opened.save().1.bytes, opened.bytes);
    }
}

#[test]
fn extreme_numbers_use_short_lossless_xml_for_values_and_formula_results() {
    let mut opened = open(Parts::default());
    opened.enter("Данные!D1", "1E300");
    // У литерала точное представление одинаковое. Результат powf может
    // отличаться на несколько младших битов между macOS и Windows GNU.
    opened.enter("Данные!D2", "=-1E-290");
    opened.enter("Данные!D3", "=ФАКТР(170)");
    opened.enter("Данные!D4", "=-(10^-290)");
    let (package, saved) = opened.save();
    let xml = part(&package, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<v>1E300</v>"), "{xml}");
    assert!(xml.contains("<v>-1E-290</v>"), "{xml}");
    assert!(xml.contains("E306</v>"), "{xml}");
    for key in ["Данные!D1", "Данные!D2", "Данные!D3", "Данные!D4"] {
        assert_eq!(saved.value(key), opened.value(key));
    }
}
