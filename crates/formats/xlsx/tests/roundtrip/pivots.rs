use ro_calc::{Cell, CellKey, Range, Value};
use ro_sheets::charts::ChartChange;
use ro_sheets::{
    PivotEdit, PivotId, PivotPlace, PivotSource, PivotSpec, PivotTotal, PivotValueSpec, Selection,
    SlicerEdit, TableEdit,
};

use crate::support::{Opened, Parts, open, part};

fn fill(opened: &mut Opened) {
    let rows = [
        ["Город", "Год", "Сумма"],
        ["Тверь", "2025", "10"],
        ["Псков", "2025", "20"],
        ["Тверь", "2026", "30"],
    ];
    for (row, values) in rows.into_iter().enumerate() {
        for (column, value) in ["H", "I", "J"].into_iter().zip(values) {
            opened.enter(&format!("Данные!{column}{}", row + 1), value);
        }
    }
}

fn create(opened: &mut Opened) -> PivotId {
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    let source = PivotSource::Cells {
        sheet,
        range: Range::parse("H1:J4").unwrap(),
    };
    create_from(opened, source)
}

fn create_from(opened: &mut Opened, source: PivotSource) -> PivotId {
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    let spec = PivotSpec {
        name: Some("По городам".into()),
        rows: vec!["Город".into()],
        columns: vec!["Год".into()],
        values: vec![PivotValueSpec {
            field: "Сумма".into(),
            total: Some(PivotTotal::Sum),
            ..PivotValueSpec::default()
        }],
        ..PivotSpec::default()
    };
    let place = PivotPlace::Cell(CellKey::new(sheet, Cell::parse("L3").unwrap()));
    let edit = book.add_pivot(source, place, &spec).unwrap();
    opened.session.commit(edit).unwrap();
    let (_, own) = opened.session.model().pivots().next().unwrap();
    own.id
}

#[test]
fn a_pivot_table_is_created_refreshed_and_removed() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    create(&mut opened);
    // Псков, Тверь и общий итог под двумя строками заголовков.
    assert_eq!(opened.value("Данные!M5"), Value::Number(20.0));
    assert_eq!(opened.value("Данные!N6"), Value::Number(30.0));
    assert_eq!(opened.value("Данные!O7"), Value::Number(60.0));
    let formula = "=GETPIVOTDATA(\"Сумма\";L3;\"Город\";\"Тверь\")";
    opened.enter("Данные!Q1", formula);
    assert_eq!(opened.value("Данные!Q1"), Value::Number(40.0));

    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
    assert!(xml.contains("<location ref=\"L3:O7\""), "{xml}");
    let main = part(&package, "xl/workbook.xml");
    assert!(main.contains("<pivotCaches>"), "{main}");
    let records = part(&package, "xl/pivotCache/pivotCacheRecords1.xml");
    assert!(records.contains("count=\"3\""), "{records}");

    again.enter("Данные!J2", "15");
    let id = again.session.model().pivots().next().unwrap().1.id;
    let edit = again.session.model().edit_pivot(id, &[PivotEdit::Refresh]);
    again.session.commit(edit.unwrap()).unwrap();
    assert_eq!(again.value("Данные!O7"), Value::Number(65.0));
    let (_, third) = again.save();
    assert_eq!(third.value("Данные!O7"), Value::Number(65.0));

    let mut third = third;
    let id = third.session.model().pivots().next().unwrap().1.id;
    let edit = third.session.model().remove_pivot(id).unwrap();
    third.session.commit(edit).unwrap();
    let (package, _) = third.save();
    assert!(!package.contains("xl/pivotCache/pivotCacheDefinition1.xml"));
    let main = part(&package, "xl/workbook.xml");
    assert!(!main.contains("pivotCaches"), "{main}");
}

#[test]
fn a_pivot_table_outlives_the_table_it_was_built_on() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let book = opened.session.model();
    let cell = Cell::parse("H1").unwrap();
    let selection = Selection {
        sheet: book.first_sheet().unwrap(),
        active: cell,
        anchor: cell,
    };
    let edit = book.add_table(&selection, Some("Продажи"), Some(true), None);
    opened.session.commit(edit.unwrap()).unwrap();
    create_from(&mut opened, PivotSource::Table("Продажи".into()));
    let (package, mut again) = opened.save();
    let cache = "xl/pivotCache/pivotCacheDefinition1.xml";
    assert!(part(&package, cache).contains("<worksheetSource name=\"Продажи\"/>"));

    let book = again.session.model();
    let edit = book.edit_table("Продажи", &TableEdit::ToRange).unwrap();
    again.session.commit(edit).unwrap();
    let (package, last) = again.save();
    let xml = part(&package, cache);
    let source = "<worksheetSource ref=\"H1:J4\" sheet=\"Данные\"/>";
    assert!(xml.contains(source), "{xml}");
    assert_eq!(last.value("Данные!O7"), Value::Number(60.0));
}

#[test]
fn a_pivot_chart_follows_its_table() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    let source = (sheet, Range::parse("L3").unwrap());
    let edit = book.insert_chart(source, None, &ChartChange::default(), None);
    opened.session.commit(edit.unwrap()).unwrap();
    let series = |opened: &Opened| {
        let own = opened.session.model().charts_on(sheet).last().unwrap();
        let titles = own.chart.series.iter().map(|own| own.title());
        (own.pivot, titles.collect::<Vec<_>>())
    };
    let years = vec!["2025".to_owned(), "2026".to_owned()];
    assert_eq!(series(&opened), (Some(id), years));

    let axes = PivotEdit::Axes {
        rows: vec![1, 0],
        columns: Vec::new(),
        pages: Vec::new(),
    };
    let edit = opened.session.model().edit_pivot(id, &[axes]).unwrap();
    opened.session.commit(edit).unwrap();
    let own = opened.session.model().charts_on(sheet).last().unwrap();
    // Строки групп и общий итог на диаграмму не попадают.
    assert_eq!(own.chart.series[0].values.points.len(), 3);
    assert_eq!(own.chart.series[0].categories.points[0], "2025 - Псков");

    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/charts/chart2.xml");
    assert!(xml.contains("]Данные!По городам</c:name>"), "{xml}");
    let id = again.session.model().pivots().next().unwrap().1.id;
    let edit = again.session.model().remove_pivot(id).unwrap();
    again.session.commit(edit).unwrap();
    let (package, last) = again.save();
    assert!(!part(&package, "xl/charts/chart2.xml").contains("pivotSource"));
    let own = last.session.model().charts_on(sheet).last().unwrap();
    assert_eq!(own.chart.series[0].values.points[0], Some(20.0));
}

#[test]
fn cells_of_a_pivot_table_are_not_typed_over() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    create(&mut opened);
    let book = opened.session.model();
    let key = CellKey::new(book.first_sheet().unwrap(), Cell::parse("M5").unwrap());
    let edit = book.set_value(key, Value::Number(1.0));
    assert!(opened.session.commit(edit).is_err());
}

#[test]
fn a_slicer_filters_its_pivot_table_and_survives_saving() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let edit = opened.session.model().add_slicer(id, 1, None).unwrap();
    opened.session.commit(edit).unwrap();
    let state = |opened: &Opened| {
        let book = opened.session.model();
        let (_, own) = book.slicers().next().unwrap();
        let items = book.slicer_items(own).into_iter();
        (own.id, items.map(|item| item.is_on).collect::<Vec<_>>())
    };
    let (slicer, shown) = state(&opened);
    assert_eq!(shown, [true, true]);
    let book = opened.session.model();
    let own = book.slicer(slicer).unwrap().1;
    let last = book.slicer_items(own).pop().unwrap().value;
    let edit = book.edit_slicer(slicer, &SlicerEdit::Pick(vec![last]));
    opened.session.commit(edit.unwrap()).unwrap();
    // Остался один год: Тверь и общий итог.
    assert_eq!(opened.value("Данные!M5"), Value::Number(30.0));

    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/slicers/slicer1.xml");
    assert!(xml.contains("caption=\"Год\""), "{xml}");
    assert!(package.contains("xl/slicerCaches/slicerCache1.xml"));
    let (slicer, shown) = state(&again);
    assert_eq!(shown, [false, true]);

    let edit = again
        .session
        .model()
        .edit_slicer(slicer, &SlicerEdit::Remove);
    again.session.commit(edit.unwrap()).unwrap();
    let (package, last) = again.save();
    assert!(!package.contains("xl/slicers/slicer1.xml"));
    assert!(!package.contains("xl/slicerCaches/slicerCache1.xml"));
    assert_eq!(last.session.model().slicers().count(), 0);
}

#[test]
fn pivot_index_uses_filtered_totals_and_keeps_number_format() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let book = opened.session.model();
    let mut values = book.pivots().next().unwrap().1.values.clone();
    values[0].show = ro_sheets::PivotShow::Index;
    let edit = book.edit_pivot(id, &[PivotEdit::Values(values)]).unwrap();
    opened.session.commit(edit).unwrap();
    // Псков: 20 × 60 / (20 × 30). Пустое пересечение остаётся пустым.
    assert_eq!(opened.value("Данные!M5"), Value::Number(2.0));
    assert_eq!(opened.value("Данные!N5"), Value::Blank);
    assert_eq!(opened.value("Данные!M6"), Value::Number(0.5));
    assert_eq!(opened.value("Данные!O7"), Value::Number(1.0));
    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
    assert!(xml.contains("showDataAs=\"index\""));
    assert!(!xml.contains("numFmtId=\"10\""));
    let book = again.session.model();
    let pivot = book.pivots().next().unwrap().1;
    assert_eq!(pivot.values[0].show, ro_sheets::PivotShow::Index);
    let edit = book.add_slicer(pivot.id, 1, None).unwrap();
    again.session.commit(edit).unwrap();
    let book = again.session.model();
    let slicer = book.slicers().next().unwrap().1;
    let last = book.slicer_items(slicer).pop().unwrap().value;
    let edit = book
        .edit_slicer(slicer.id, &SlicerEdit::Pick(vec![last]))
        .unwrap();
    again.session.commit(edit).unwrap();
    let (_, mut filtered) = again.save();
    assert_eq!(filtered.value("Данные!M5"), Value::Number(1.0));
    filtered.enter("Данные!J4", "0");
    let book = filtered.session.model();
    let pivot = book.pivots().next().unwrap().1;
    let edit = book.edit_pivot(pivot.id, &[PivotEdit::Refresh]).unwrap();
    filtered.session.commit(edit).unwrap();
    assert_eq!(
        filtered.value("Данные!M5"),
        Value::Error(ro_calc::ErrorKind::Div0)
    );
}

/// Группы дат записываются как в Excel: отдельными полями со ссылкой на столбец,
/// и после открытия сводная остаётся живой.
#[test]
fn date_groups_survive_saving() {
    use ro_sheets::{DatePart, PivotOrder};
    let mut opened = open(Parts::default());
    for (row, values) in [
        ["Дата", "Сумма"],
        ["15.01.2024", "1"],
        ["15.08.2024", "2"],
        ["15.01.2026", "4"],
    ]
    .into_iter()
    .enumerate()
    {
        for (column, value) in ["H", "I"].into_iter().zip(values) {
            opened.enter(&format!("Данные!{column}{}", row + 1), value);
        }
    }
    let book = opened.session.model();
    let sheet = book.first_sheet().unwrap();
    let source = PivotSource::Cells {
        sheet,
        range: Range::parse("H1:I4").unwrap(),
    };
    let spec = PivotSpec {
        rows: vec!["Дата".into()],
        values: vec![PivotValueSpec {
            field: "Сумма".into(),
            ..PivotValueSpec::default()
        }],
        ..PivotSpec::default()
    };
    let place = PivotPlace::Cell(CellKey::new(sheet, Cell::parse("L3").unwrap()));
    let edit = book.add_pivot(source, place, &spec).unwrap();
    opened.session.commit(edit).unwrap();
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let group = PivotEdit::Group {
        field: 0,
        parts: DatePart::CALENDAR.to_vec(),
    };
    let edit = opened
        .session
        .model()
        .edit_pivot(pivot(&opened).id, &[group]);
    opened.session.commit(edit.unwrap()).unwrap();

    let (package, mut again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    for text in [
        "<cacheFields count=\"5\">",
        "</sharedItems><fieldGroup par=\"4\"/></cacheField>",
        "name=\"Месяцы (Дата)\" numFmtId=\"0\" databaseField=\"0\"><fieldGroup base=\"0\">",
        "<rangePr groupBy=\"quarters\" startDate=\"2024-01-15T00:00:00\" endDate=\"2026-01-16T00:00:00\"/>",
        "<groupItems count=\"14\"><s v=\"&lt;15.01.2024\"/><s v=\"янв\"/>",
        "<groupItems count=\"5\"><s v=\"&lt;15.01.2024\"/><s v=\"2024\"/><s v=\"2025\"/><s v=\"2026\"/><s v=\"&gt;16.01.2026\"/>",
    ] {
        assert!(cache.contains(text), "{text}\n{cache}");
    }
    let records = part(&package, "xl/pivotCache/pivotCacheRecords1.xml");
    assert!(
        records.contains("<r><x v=\"0\"/><n v=\"1\"/></r>"),
        "{records}"
    );

    let own = pivot(&again);
    assert_eq!(own.lock, None);
    assert_eq!(own.fields[own.rows[0]].order, PivotOrder::Ascending);
    assert_eq!(own.parts_of(0).len(), 3);
    // В списке годов видны только занятые: без пустых дат и 2025 года.
    let years = own.fields[own.rows[0]].items.iter();
    let used: Vec<_> = years.filter(|own| !own.is_empty).collect();
    assert_eq!(used.len(), 2);
    assert_eq!(again.value("Данные!L4"), Value::text("2024"));
    again.enter("Данные!I2", "10");
    let edit = again
        .session
        .model()
        .edit_pivot(own.id, &[PivotEdit::Refresh]);
    again.session.commit(edit.unwrap()).unwrap();
    assert_eq!(again.value("Данные!M4"), Value::Number(12.0));
    let (_, third) = again.save();
    assert_eq!(pivot(&third).lock, None);
}

/// Вычисляемое поле хранится формулой на английском и остаётся живым.
#[test]
fn a_calculated_field_survives_saving() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let own = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let formula = |text: &str| PivotEdit::Formula {
        name: "Налог & сбор".into(),
        formula: Some(text.to_owned()),
        language: ro_i18n::Language::Russian,
    };
    let edit = opened
        .session
        .model()
        .edit_pivot(id, &[formula("=ОКРУГЛ(Сумма*0,15;0)")]);
    opened.session.commit(edit.unwrap()).unwrap();
    let spec = PivotValueSpec {
        field: "Налог & сбор".into(),
        ..PivotValueSpec::default()
    };
    let before = own(&opened);
    let value = opened.session.model().pivot_value(&before, &spec).unwrap();
    let edit = opened
        .session
        .model()
        .edit_pivot(id, &[PivotEdit::Values(vec![value])]);
    opened.session.commit(edit.unwrap()).unwrap();
    let total = own(&opened).range.end.to_string();
    assert_eq!(opened.value(&format!("Данные!{total}")), Value::Number(9.0));

    let (package, mut again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    let field = "<cacheField name=\"Налог &amp; сбор\" numFmtId=\"0\" formula=\"ROUND(Сумма*0.15,0)\" databaseField=\"0\"/>";
    assert!(cache.contains(field), "{cache}");
    let table = part(&package, "xl/pivotTables/pivotTable1.xml");
    assert!(
        table.contains("dataField=\"1\" showAll=\"0\" defaultSubtotal=\"0\" dragToRow=\"0\""),
        "{table}"
    );
    let known = own(&again);
    assert_eq!(known.lock, None);
    let field = known.field("Налог & сбор").unwrap();
    let shown = known.formula_of(field, ro_i18n::Language::Russian);
    assert_eq!(shown.as_deref(), Some("=ОКРУГЛ(Сумма*0,15;0)"));
    let edit = again
        .session
        .model()
        .edit_pivot(known.id, &[formula("=Сумма*2")]);
    again.session.commit(edit.unwrap()).unwrap();
    assert_eq!(
        again.value(&format!("Данные!{total}")),
        Value::Number(120.0)
    );
    let (_, third) = again.save();
    assert_eq!(own(&third).lock, None);
}

/// Дополнительные вычисления записываются атрибутами, а новые — расширением
/// Excel 2010.
#[test]
fn comparisons_survive_saving() {
    use ro_sheets::{PivotBase, PivotNeighbour, PivotShow};
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let own = pivot(&opened);
    let base = |field: &str, item| {
        Some(PivotBase {
            field: field.to_owned(),
            item,
        })
    };
    let town = PivotNeighbour::Item(Value::text("Тверь"));
    let all = [
        (PivotShow::Percent, base("Город", town)),
        (PivotShow::Difference, base("Год", PivotNeighbour::Previous)),
        (
            PivotShow::PercentDifference,
            base("Год", PivotNeighbour::Next),
        ),
        (
            PivotShow::RunningTotal,
            base("Год", PivotNeighbour::Previous),
        ),
        (
            PivotShow::PercentOfRunningTotal,
            base("Год", PivotNeighbour::Previous),
        ),
        (PivotShow::PercentOfParentRow, None),
        (PivotShow::PercentOfParentColumn, None),
        (
            PivotShow::PercentOfParent,
            base("Город", PivotNeighbour::Previous),
        ),
        (
            PivotShow::RankDescending,
            base("Город", PivotNeighbour::Previous),
        ),
    ];
    let values = all.into_iter().enumerate().map(|(at, (show, base))| {
        let mut value = own.values[0].clone();
        value.name = format!("Значение {at}");
        (value.show, value.base) = (show, base);
        value
    });
    let edit = PivotEdit::Values(values.collect());
    let edit = opened.session.model().edit_pivot(id, &[edit]).unwrap();
    opened.session.commit(edit).unwrap();
    let (package, again) = opened.save();
    let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
    for text in [
        "showDataAs=\"percent\" baseField=\"0\" baseItem=\"1\" numFmtId=\"10\"/>",
        "showDataAs=\"difference\" baseField=\"1\" baseItem=\"1048828\"/>",
        "showDataAs=\"percentDiff\" baseField=\"1\" baseItem=\"1048829\"",
        "showDataAs=\"runTotal\" baseField=\"1\" baseItem=\"0\"/>",
        "<ext uri=\"{E15A36E0-9728-4e99-A89B-3F7291B0FE68}\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\"><x14:dataField pivotShowAs=\"percentOfParentRow\"/></ext>",
    ] {
        assert!(xml.contains(text), "{text}\n{xml}");
    }
    let (before, after) = (pivot(&opened), pivot(&again));
    assert_eq!(after.lock, None);
    assert_eq!(after.values, before.values);
}

/// Свои функции итогов записываются атрибутами поля, его пунктами и строками
/// готовой области.
#[test]
fn own_group_totals_survive_saving() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let edits = [
        PivotEdit::Axes {
            rows: vec![0, 1],
            columns: Vec::new(),
            pages: Vec::new(),
        },
        PivotEdit::Subtotals {
            field: 0,
            totals: vec![PivotTotal::Sum, PivotTotal::Count, PivotTotal::Numbers],
        },
    ];
    let edit = opened.session.model().edit_pivot(id, &edits).unwrap();
    opened.session.commit(edit).unwrap();
    let (package, mut again) = opened.save();
    let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
    for text in [
        " sumSubtotal=\"1\" countASubtotal=\"1\" countSubtotal=\"1\">",
        "<items count=\"5\"><item x=\"",
        "<item t=\"sum\"/><item t=\"countA\"/><item t=\"count\"/></items>",
        "<i t=\"sum\"><x/></i><i t=\"countA\"><x/></i><i t=\"count\"><x/></i>",
    ] {
        assert!(xml.contains(text), "{text}\n{xml}");
    }
    let (before, after) = (pivot(&opened), pivot(&again));
    assert_eq!(after.lock, None);
    assert_eq!(after.fields[0].subtotals, before.fields[0].subtotals);
    assert_eq!(after.row_lines, before.row_lines);

    // Обычный итог возвращается без следов прежних функций.
    let reset = PivotEdit::Subtotals {
        field: 0,
        totals: Vec::new(),
    };
    let edit = again.session.model().edit_pivot(after.id, &[reset]);
    again.session.commit(edit.unwrap()).unwrap();
    let (package, last) = again.save();
    let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
    assert!(!xml.contains("Subtotal="), "{xml}");
    assert!(xml.contains("<item t=\"default\"/>"), "{xml}");
    assert_eq!(pivot(&last).lock, None);
}

/// Значения на строках записываются внутренним полем строк и после открытия
/// остаются живыми во всех формах.
#[test]
fn values_on_rows_survive_saving() {
    use ro_sheets::PivotForm;
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let mut second = pivot(&opened).values[0].clone();
    second.name = "Строк".to_owned();
    second.total = PivotTotal::Count;
    let values = vec![pivot(&opened).values[0].clone(), second];
    for form in [PivotForm::Compact, PivotForm::Outline, PivotForm::Tabular] {
        for rows in [vec![], vec![0], vec![1, 0]] {
            let edits = [
                PivotEdit::Form(form),
                PivotEdit::Values(values.clone()),
                PivotEdit::ValuesOnRows(true),
                PivotEdit::Axes {
                    rows: rows.clone(),
                    columns: Vec::new(),
                    pages: Vec::new(),
                },
            ];
            let edit = opened.session.model().edit_pivot(id, &edits).unwrap();
            opened.session.commit(edit).unwrap();
            let (package, again) = opened.save();
            let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
            assert!(xml.contains(" dataOnRows=\"1\""), "{xml}");
            assert!(xml.contains("<field x=\"-2\"/></rowFields>"), "{xml}");
            assert!(!xml.contains("<colFields"), "{xml}");
            let (before, after) = (pivot(&opened), pivot(&again));
            assert_eq!(after.lock, None, "{form:?} {rows:?}");
            assert!(after.values_on_rows);
            assert_eq!(after.row_lines, before.row_lines, "{form:?} {rows:?}");
            assert_eq!(after.column_lines, before.column_lines);
        }
    }
}

/// Вложенные подписи сжатой формы сдвинуты так же, как в Excel: уровень равен
/// отступу ячейки. В табличной форме отступов нет.
#[test]
fn nested_labels_are_indented() {
    use ro_sheets::PivotForm;
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let indent = |opened: &Opened, at: &str| {
        let book = opened.session.model();
        let key = CellKey::new(book.first_sheet().unwrap(), Cell::parse(at).unwrap());
        book.format(key).shown_indent()
    };
    let axes = PivotEdit::Axes {
        rows: vec![0, 1],
        columns: Vec::new(),
        pages: Vec::new(),
    };
    let edit = opened.session.model().edit_pivot(id, &[axes]).unwrap();
    opened.session.commit(edit).unwrap();
    // Псков, 2025, Тверь, 2025, 2026, общий итог.
    let places = ["L4", "L5", "L6", "L7", "L8", "L9"];
    let shown = |opened: &Opened| places.map(|at| indent(opened, at));
    assert_eq!(shown(&opened), [0, 1, 0, 1, 1, 0]);
    let (package, again) = opened.save();
    let styles = part(&package, "xl/styles.xml");
    assert!(
        styles.contains("horizontal=\"left\" indent=\"1\""),
        "{styles}"
    );
    assert_eq!(shown(&again), [0, 1, 0, 1, 1, 0]);

    let form = PivotEdit::Form(PivotForm::Tabular);
    let edit = opened.session.model().edit_pivot(id, &[form]).unwrap();
    opened.session.commit(edit).unwrap();
    assert_eq!(shown(&opened), [0; 6]);
}

/// Условия записываются элементами `filters` и читаются обратно без потерь.
#[test]
fn condition_filters_survive_saving() {
    use ro_sheets::{PivotRule, PivotTest, PivotTop};
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let label = |test: PivotTest, first: &str, second: &str| PivotRule::Label {
        test,
        first: first.to_owned(),
        second: second.to_owned(),
    };
    let value = |test: PivotTest, first: f64, second: f64| PivotRule::Value {
        value: 0,
        test,
        first,
        second,
    };
    let top = |count: f64, unit: PivotTop, is_bottom: bool| PivotRule::Top {
        value: 0,
        count,
        unit,
        is_bottom,
    };
    for (rule, text) in [
        (
            label(PivotTest::NotBegins, "П&", ""),
            "type=\"captionNotBeginsWith\" evalOrder=\"-1\" id=\"1\" stringValue1=\"П&amp;\"><autoFilter ref=\"A1\"><filterColumn colId=\"0\"><customFilters><customFilter operator=\"notEqual\" val=\"П&amp;*\"/>",
        ),
        (
            label(PivotTest::Between, "А", "Я"),
            "type=\"captionBetween\"",
        ),
        (
            value(PivotTest::GreaterEqual, 12.5, 0.0),
            "type=\"valueGreaterThanOrEqual\" evalOrder=\"-1\" id=\"1\" iMeasureFld=\"0\"><autoFilter ref=\"A1\"><filterColumn colId=\"0\"><customFilters><customFilter operator=\"greaterThanOrEqual\" val=\"12.5\"/>",
        ),
        (
            value(PivotTest::NotBetween, 21.0, 30.0),
            "type=\"valueNotBetween\"",
        ),
        (
            top(1.0, PivotTop::Items, true),
            "type=\"count\" evalOrder=\"-1\" id=\"1\" iMeasureFld=\"0\"><autoFilter ref=\"A1\"><filterColumn colId=\"0\"><top10 top=\"0\" val=\"1\"/>",
        ),
        (
            top(50.0, PivotTop::Percent, false),
            "<top10 percent=\"1\" val=\"50\"/>",
        ),
    ] {
        let edit = PivotEdit::Rule {
            field: 0,
            rule: Some(rule.clone()),
        };
        let edit = opened.session.model().edit_pivot(id, &[edit]).unwrap();
        opened.session.commit(edit).unwrap();
        let (package, mut again) = opened.save();
        let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
        assert!(xml.contains(text), "{text}\n{xml}");
        let after = pivot(&again);
        assert_eq!(after.lock, None, "{rule:?}");
        assert_eq!(after.fields[0].rule.as_ref(), Some(&rule));

        // Снятое условие из открытого файла уходит совсем.
        let none = PivotEdit::Rule {
            field: 0,
            rule: None,
        };
        let edit = again.session.model().edit_pivot(after.id, &[none]);
        again.session.commit(edit.unwrap()).unwrap();
        let (package, last) = again.save();
        let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
        assert!(
            !xml.contains("filters") && !xml.contains("measureFilter"),
            "{xml}"
        );
        assert_eq!(pivot(&last).fields[0].rule, None);
    }
}

/// Диапазоны чисел записываются как в Excel, вместе с подписями групп.
#[test]
fn number_ranges_survive_saving() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let edits = [
        PivotEdit::Axes {
            rows: vec![2],
            columns: Vec::new(),
            pages: Vec::new(),
        },
        PivotEdit::Ranges {
            field: 2,
            steps: Some((Some(0.0), None, 15.0)),
        },
    ];
    let edit = opened.session.model().edit_pivot(id, &edits).unwrap();
    opened.session.commit(edit).unwrap();
    // 10, 20 и 30 по 15 от нуля.
    assert_eq!(opened.value("Данные!L4"), Value::text("0-14"));
    assert_eq!(opened.value("Данные!M5"), Value::Number(50.0));
    let (package, mut again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    for text in [
        "<fieldGroup base=\"2\"><rangePr autoStart=\"0\" startNum=\"0\" endNum=\"30\" groupInterval=\"15\"/>",
        "<groupItems count=\"4\"><s v=\"&lt;0 или (пусто)\"/><s v=\"0-14\"/><s v=\"15-30\"/><s v=\"&gt;30\"/>",
    ] {
        assert!(cache.contains(text), "{text}\n{cache}");
    }
    let own = pivot(&again);
    assert_eq!(own.lock, None);
    assert_eq!(own.fields[2].group, pivot(&opened).fields[2].group);
    again.enter("Данные!J2", "50");
    let edit = again
        .session
        .model()
        .edit_pivot(own.id, &[PivotEdit::Refresh]);
    again.session.commit(edit.unwrap()).unwrap();
    assert_eq!(again.value("Данные!L4"), Value::text("15-29"));
}

/// Недели, дни и часы записываются так же, как их описывает Excel, и читаются
/// обратно.
#[test]
fn days_and_hours_survive_saving() {
    use ro_sheets::DatePart;
    let mut opened = open(Parts::default());
    fill(&mut opened);
    for (row, text) in ["05.01.2026 9:30", "06.01.2026 13:45", "20.01.2026"]
        .into_iter()
        .enumerate()
    {
        opened.enter(&format!("Данные!J{}", row + 2), text);
    }
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let change = |opened: &mut Opened, edits: &[PivotEdit]| {
        let edit = opened.session.model().edit_pivot(id, edits).unwrap();
        opened.session.commit(edit).unwrap();
    };
    let rows = PivotEdit::Axes {
        rows: vec![2],
        columns: Vec::new(),
        pages: Vec::new(),
    };
    let weeks = PivotEdit::Ranges {
        field: 2,
        steps: Some((None, None, 7.0)),
    };
    change(&mut opened, &[rows, weeks]);
    assert_eq!(
        opened.value("Данные!L4"),
        Value::text("05.01.2026 - 11.01.2026")
    );
    let (package, again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    let wanted = "groupBy=\"days\" startDate=\"2026-01-05T00:00:00\" endDate=\"2026-01-21T00:00:00\" groupInterval=\"7\"/><groupItems count=\"5\">";
    assert!(cache.contains(wanted), "{cache}");
    let own = pivot(&again);
    assert_eq!(own.lock, None);
    assert_eq!(own.fields[2].group, pivot(&opened).fields[2].group);

    let none = PivotEdit::Ranges {
        field: 2,
        steps: None,
    };
    change(&mut opened, &[none]);
    let parts = PivotEdit::Group {
        field: 2,
        parts: vec![DatePart::Days, DatePart::Hours],
    };
    change(&mut opened, &[parts]);
    assert_eq!(opened.value("Данные!L4"), Value::text("05.янв"));
    assert_eq!(opened.value("Данные!L5"), Value::text("09"));
    let (package, again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    for text in ["<groupItems count=\"368\">", "<groupItems count=\"26\">"] {
        assert!(cache.contains(text), "{text}\n{cache}");
    }
    let (own, known) = (pivot(&again), pivot(&opened));
    assert_eq!(own.lock, None);
    let groups = |own: &ro_sheets::PivotTable| {
        own.fields
            .iter()
            .map(|own| own.group.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(groups(&own), groups(&known));
    assert_eq!(again.value("Данные!L5"), Value::text("09"));
}

/// Отрезки времени записываются под именами Excel и читаются обратно.
#[test]
fn periods_survive_saving() {
    use ro_sheets::{PeriodUnit, PivotPeriod, PivotRule};
    let mut opened = open(Parts::default());
    fill(&mut opened);
    for (row, text) in ["05.01.2026", "06.02.2026", "20.05.2026"]
        .into_iter()
        .enumerate()
    {
        opened.enter(&format!("Данные!J{}", row + 2), text);
    }
    let id = create(&mut opened);
    let change = |opened: &mut Opened, edits: &[PivotEdit]| {
        let edit = opened.session.model().edit_pivot(id, edits).unwrap();
        opened.session.commit(edit).unwrap();
    };
    let rows = PivotEdit::Axes {
        rows: vec![2],
        columns: Vec::new(),
        pages: Vec::new(),
    };
    change(&mut opened, &[rows]);
    let near = |unit: PeriodUnit, shift: i8| PivotPeriod::Near { unit, shift };
    for (period, name) in [
        (near(PeriodUnit::Day, 1), "tomorrow"),
        (near(PeriodUnit::Quarter, -1), "lastQuarter"),
        (PivotPeriod::YearToDate, "yearToDate"),
        (PivotPeriod::Month(5), "M5"),
    ] {
        let rule = Some(PivotRule::Period(period));
        let edit = PivotEdit::Rule {
            field: 2,
            rule: rule.clone(),
        };
        change(&mut opened, &[edit]);
        let (package, again) = opened.save();
        let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
        for text in [
            format!("<filter fld=\"2\" type=\"{name}\""),
            format!("<dynamicFilter type=\"{name}\"/>"),
        ] {
            assert!(xml.contains(&text), "{text}\n{xml}");
        }
        let own = again.session.model().pivots().next().unwrap().1;
        assert_eq!(own.lock, None);
        assert_eq!(own.fields[2].rule, rule);
    }
}

/// Собранная вручную группа записывается с номерами значений, как в Excel.
#[test]
fn joined_items_survive_saving() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let pivot = |opened: &Opened| opened.session.model().pivots().next().unwrap().1.clone();
    let own = pivot(&opened);
    let field = own.rows[0];
    let items: Vec<Value> = own.fields[field]
        .items
        .iter()
        .take(2)
        .map(|own| own.value.clone())
        .collect();
    let join = PivotEdit::Join {
        field,
        items,
        name: Some("Свои".into()),
    };
    let edit = opened.session.model().edit_pivot(id, &[join]).unwrap();
    opened.session.commit(edit).unwrap();
    let (package, mut again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(cache.contains("<discretePr count="), "{cache}");
    assert!(cache.contains("<s v=\"Свои\"/>"), "{cache}");
    let (own, known) = (pivot(&again), pivot(&opened));
    assert_eq!(own.lock, None);
    assert_eq!(own.rows, known.rows);
    let tidy = |own: &ro_sheets::PivotTable| {
        let group = own.fields[own.rows[0]].group.as_ref();
        group.unwrap().tidy()
    };
    assert_eq!(tidy(&own), tidy(&known));
    // После повторного открытия группа разбирается.
    let release = PivotEdit::Release {
        field: own.rows[0],
        items: Vec::new(),
    };
    let edit = again.session.model().edit_pivot(own.id, &[release]);
    again.session.commit(edit.unwrap()).unwrap();
    assert_eq!(pivot(&again).rows.len(), known.rows.len() - 1);
}

/// Макет прежних версий Excel: имя значения в углу, над числами «Итог». Высота
/// заголовка и тексты взяты из книг, которые сохранил Excel.
#[test]
fn classic_layout_is_kept() {
    const PART: &str = "xl/pivotTables/pivotTable1.xml";
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let axes = [
        PivotEdit::Axes {
            rows: vec![0],
            columns: Vec::new(),
            pages: Vec::new(),
        },
        PivotEdit::SubtotalsBelow(true),
        PivotEdit::RepeatLabels(true),
        PivotEdit::Blank(Some("0".into())),
    ];
    let edit = opened.session.model().edit_pivot(id, &axes).unwrap();
    opened.session.commit(edit).unwrap();
    let (mut package, _) = opened.save();
    let xml = part(&package, PART);
    assert!(xml.contains(" subtotalTop=\"0\""), "{xml}");
    assert!(
        xml.contains("<x14:pivotField fillDownLabels=\"1\"/>"),
        "{xml}"
    );
    assert!(xml.contains("<location ref=\"L3:M6\""), "{xml}");
    let classic = xml
        .replacen(
            " name=",
            " gridDropZones=\"1\" customListSort=\"0\" name=",
            1,
        )
        .replace("ref=\"L3:M6\"", "ref=\"L3:M7\"")
        .replace("firstDataRow=\"1\"", "firstDataRow=\"2\"");
    package.replace(PART, classic.into_bytes()).unwrap();
    let mut again = Opened::from_package(&package);
    let own = again.session.model().pivots().next().unwrap().1.clone();
    assert_eq!(own.lock, None);
    assert!(own.is_classic && own.fields[0].subtotal_below && own.fields[0].repeats_label);
    assert_eq!(own.captions.blank.as_deref(), Some("0"));
    assert!(own.ignores_lists);
    let edit = again
        .session
        .model()
        .edit_pivot(own.id, &[PivotEdit::Refresh]);
    again.session.commit(edit.unwrap()).unwrap();
    for (at, text) in [
        ("L3", "Сумма по полю Сумма"),
        ("L4", "Названия строк"),
        ("M4", "Итог"),
        ("L7", "Общий итог"),
    ] {
        assert_eq!(again.value(&format!("Данные!{at}")), Value::text(text));
    }
    let (package, _) = again.save();
    let xml = part(&package, PART);
    assert!(xml.contains("gridDropZones=\"1\""), "{xml}");
    assert!(
        xml.contains("<location ref=\"L3:M7\" firstHeaderRow=\"1\" firstDataRow=\"2\""),
        "{xml}"
    );
}

/// Объединённые подписи пишутся и свойством сводной, и областями листа.
#[test]
fn merged_labels_survive_saving() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let id = create(&mut opened);
    let edits = [
        PivotEdit::Axes {
            rows: vec![1, 0],
            columns: Vec::new(),
            pages: Vec::new(),
        },
        PivotEdit::Form(ro_sheets::PivotForm::Tabular),
        PivotEdit::MergeLabels(true),
    ];
    let edit = opened.session.model().edit_pivot(id, &edits).unwrap();
    opened.session.commit(edit).unwrap();
    let merged = |opened: &Opened| {
        let book = opened.session.model();
        let layout = book.layout(book.first_sheet().unwrap()).unwrap();
        let mut all: Vec<String> = layout.merged.iter().map(|own| own.to_string()).collect();
        all.sort_unstable();
        all
    };
    let known = merged(&opened);
    assert!(!known.is_empty());
    let (package, again) = opened.save();
    let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
    assert!(xml.contains(" mergeItem=\"1\""), "{xml}");
    assert_eq!(merged(&again), known);
    let own = again.session.model().pivots().next().unwrap().1;
    assert!(own.merges_labels && own.lock.is_none());
}

/// Без источника сводная меняется по копии из файла. Описание источника и
/// сами записи при этом не теряются.
#[test]
fn a_saved_copy_replaces_a_missing_source() {
    const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";
    let mut opened = open(Parts::default());
    fill(&mut opened);
    create(&mut opened);
    let (mut package, _) = opened.save();
    let xml = part(&package, CACHE);
    let start = xml.find("<cacheSource").unwrap();
    let end = xml.find("</cacheSource>").unwrap();
    let outside = "<cacheSource type=\"worksheet\"><worksheetSource name=\"Чужая\"/>";
    let broken = format!("{}{outside}{}", &xml[..start], &xml[end..]);
    let broken = broken.replace(" refreshOnLoad=\"1\"", "");
    package.replace(CACHE, broken.into_bytes()).unwrap();

    let mut again = Opened::from_package(&package);
    // Ячейки источника очистили: они больше ничего не решают.
    again.enter("Данные!J2", "1000");
    let own = again.session.model().pivots().next().unwrap().1.clone();
    assert_eq!((own.lock, &own.source), (None, &PivotSource::Outside));
    let edits = [PivotEdit::Axes {
        rows: vec![1],
        columns: Vec::new(),
        pages: Vec::new(),
    }];
    let edit = again.session.model().edit_pivot(own.id, &edits).unwrap();
    again.session.commit(edit).unwrap();
    assert_eq!(again.value("Данные!L4"), opened.value("Данные!I2"));
    assert_eq!(again.value("Данные!M6"), Value::Number(60.0));
    let (package, last) = again.save();
    let xml = part(&package, CACHE);
    assert!(
        xml.contains(outside) && !xml.contains("refreshOnLoad"),
        "{xml}"
    );
    let own = last.session.model().pivots().next().unwrap().1;
    assert_eq!(own.lock, None);
    assert_eq!(
        own.records,
        again.session.model().pivots().next().unwrap().1.records
    );
    // Общее обновление такую сводную не трогает.
    assert_eq!(last.session.model().refresh_pivots().unwrap().1, 1);
}

/// Источник может быть именем книги. Растущее имя захватывает новые строки.
#[test]
fn a_defined_name_is_a_source() {
    let mut opened = open(Parts::default());
    fill(&mut opened);
    let sheet = opened.session.model().first_sheet().unwrap();
    let formula = "OFFSET(Данные!$H$1,0,0,COUNTA(Данные!$H$1:$H$100),3)";
    let operation = ro_sheets::Operation::SetName {
        name: "Продажи".into(),
        scope: None,
        formula: Some(formula.into()),
    };
    let edit =
        ro_sheets::SheetsTransaction::new(ro_i18n::Phrase::new("имя", "name"), vec![operation]);
    opened.session.commit(edit).unwrap();
    let area = opened.session.model().named_area("продажи");
    assert_eq!(area, Some((sheet, Range::parse("H1:J4").unwrap())));
    create_from(&mut opened, PivotSource::Table("Продажи".into()));
    let (package, mut again) = opened.save();
    let cache = part(&package, "xl/pivotCache/pivotCacheDefinition1.xml");
    assert!(
        cache.contains("<worksheetSource name=\"Продажи\"/>"),
        "{cache}"
    );
    let own = again.session.model().pivots().next().unwrap().1.clone();
    assert_eq!(own.lock, None);
    assert_eq!(own.source, PivotSource::Table("Продажи".into()));
    for (at, text) in [("H5", "Псков"), ("I5", "2025"), ("J5", "5")] {
        again.enter(&format!("Данные!{at}"), text);
    }
    let edit = again
        .session
        .model()
        .edit_pivot(own.id, &[PivotEdit::Refresh]);
    again.session.commit(edit.unwrap()).unwrap();
    let total = |opened: &Opened| {
        let (_, own) = opened.session.model().pivots().next().unwrap();
        let end = own.range.end;
        let key = CellKey::new(sheet, end);
        opened.session.model().book.value(key)
    };
    let (Value::Number(before), Value::Number(after)) = (total(&opened), total(&again)) else {
        panic!("нет общего итога");
    };
    assert_eq!(after - before, 5.0);
}

/// Правый столбец итогов выключает `colGrandTotals`, нижнюю строку —
/// `rowGrandTotals`. Так записаны пять книг, которые сохранил Excel.
#[test]
fn grand_totals_are_named_like_in_excel() {
    for (edit, name, other) in [
        (
            PivotEdit::RowTotals(false),
            "colGrandTotals",
            "rowGrandTotals",
        ),
        (
            PivotEdit::ColumnTotals(false),
            "rowGrandTotals",
            "colGrandTotals",
        ),
    ] {
        let mut opened = open(Parts::default());
        fill(&mut opened);
        let id = create(&mut opened);
        let edit = opened.session.model().edit_pivot(id, &[edit]).unwrap();
        opened.session.commit(edit).unwrap();
        let (package, again) = opened.save();
        let xml = part(&package, "xl/pivotTables/pivotTable1.xml");
        assert!(
            xml.contains(&format!(" {name}=\"0\"")) && !xml.contains(other),
            "{xml}"
        );
        let columns = xml.find("<colItems").unwrap();
        let has_bottom = xml[..columns].contains("t=\"grand\"");
        assert_eq!(has_bottom, name == "colGrandTotals");
        let (own, known) = (&again, &opened);
        let totals = |opened: &Opened| {
            let (_, own) = opened.session.model().pivots().next().unwrap();
            (own.row_totals, own.column_totals)
        };
        assert_eq!(totals(own), totals(known));
    }
}
