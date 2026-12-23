//! Книга записывается в XLS и читается обратно такой же.

use std::collections::BTreeMap;
use std::sync::Arc;

use ro_calc::{Cell, ErrorKind, Formula, FormulaKind, Range, Relation, Value};
use ro_charts::{Chart, ChartKind, DataRange, Series, Side};
use ro_codecs::Limits;
use ro_comments::{CommentId, Remark, Signature, Thread};
use ro_figures::{Art, Body, Figure, Frame, Paragraph, Part, Run, Style};
use ro_i18n::Language;
use ro_ledger::{Entry, Ledger, Look, Name, Sheet};
use ro_sheets::{
    ChartAnchor, ChartId, ChartObject, ColumnFilter, Comparison, Condition, ConditionalRule,
    Corner, Criterion, FigureId, Hyperlink, LinkTarget, Message, PictureData, PictureId, Placement,
    RowFilter, RuleFormat, Severity, SheetComment, SheetFigure, SheetPicture, Test, Validation,
};

fn range(text: &str) -> Range {
    let (from, to) = text.split_once(':').unwrap_or((text, text));
    Range::new(Cell::parse(from).unwrap(), Cell::parse(to).unwrap())
}

fn formula(text: &str, kind: FormulaKind) -> Arc<Formula> {
    let own = Formula::parse(text, Language::English, kind, Cell::default());
    Arc::new(own.unwrap())
}

fn anchor() -> ChartAnchor {
    let corner = |row, column| Corner {
        cell: Cell::new(row, column),
        x: 12.0,
        y: 7.5,
    };
    ChartAnchor::Cells {
        from: corner(8, 1),
        to: corner(20, 6),
    }
}

fn chart() -> Chart {
    let values = |formula: &str, points: &[f64]| DataRange {
        formula: Some(formula.to_owned()),
        points: points.iter().copied().map(Some).collect(),
    };
    Chart {
        kind: ChartKind::Column,
        title: Some("Продажи".to_owned()),
        legend: Some(Side::Bottom),
        series: vec![Series {
            name: DataRange {
                formula: None,
                points: vec!["Итог".to_owned()],
            },
            values: values("Данные!$A$1:$A$2", &[-12.5, 7.0]),
            color: Some([0x12, 0x34, 0x56]),
            ..Series::default()
        }],
        ..Chart::default()
    }
}

fn figure() -> Figure {
    let run = Run {
        text: "Надпись".to_owned(),
        style: Style {
            bold: true,
            ..Style::sized(1400)
        },
    };
    let body = Body {
        paragraphs: vec![Paragraph::new(
            ro_figures::Side::Center,
            vec![run],
            Style::default(),
        )],
        ..Body::default()
    };
    Figure {
        is_text_box: true,
        body: Some(body),
        ..Figure::default()
    }
}

fn sample() -> Ledger {
    let mut ledger = Ledger {
        looks: vec![Look::default()],
        ..Ledger::default()
    };
    let mut marked = Look {
        number: "#,##0.00\" ₽\"".into(),
        fill: Some([0xAB, 0xCD, 0xEF]),
        ..Look::default()
    };
    marked.font.bold = true;
    let marked = ledger.look(marked);
    let mut sheet = Sheet {
        name: "Данные".to_owned(),
        frozen: Cell::new(1, 0),
        zoom: Some(120),
        tab: Some([0xC0, 0x10, 0x20]),
        ..Sheet::default()
    };
    let mut put = |at: &str, value: Value, own: Option<Arc<Formula>>, look: usize| {
        let entry = Entry {
            value,
            formula: own,
            look,
            ..Entry::default()
        };
        sheet.cells.insert(Cell::parse(at).unwrap(), entry);
    };
    put("A1", Value::Number(-12.5), None, marked);
    put("A2", Value::Number(7.0), None, 0);
    put("A3", Value::text("обычный текст"), None, 0);
    put("A4", Value::Bool(true), None, 0);
    put("A5", Value::Error(ErrorKind::Na), None, 0);
    let single = FormulaKind::default();
    let sum = formula("SUM(A1:A2,'Второй лист'!B1)*Ставка", single);
    put("B1", Value::Number(-5.5), Some(sum), 0);
    let text = formula("IF(A1>0,\"да\",\"нет\")", single);
    put("B2", Value::text("нет"), Some(text), 0);
    let array = FormulaKind::Array {
        rows: 2,
        columns: 1,
    };
    let array = formula("A1:A2*2", array);
    put("C1", Value::Number(-25.0), Some(array), 0);
    put("C2", Value::Number(14.0), None, 0);
    // Такой функции Excel 2003 не знал, но имя её хранит.
    let modern = formula("IFNA(A5,1)", single);
    put("D1", Value::Number(1.0), Some(modern), 0);
    sheet.merged = vec![range("A7:B7")];
    let extras = &mut sheet.extras;
    extras.links.push(Hyperlink {
        range: range("A3"),
        target: LinkTarget::Address("https://example.org/a#b".to_owned()),
        tip: "подсказка".to_owned(),
    });
    extras.rules.push(ConditionalRule {
        ranges: vec![range("A1:A2")],
        condition: Condition::Compare {
            comparison: Comparison::Greater,
            first: "5".to_owned(),
            second: None,
        },
        format: RuleFormat {
            bold: Some(true),
            fill: Some([0xFF, 0, 0]),
            ..RuleFormat::default()
        },
        stops: false,
    });
    extras.validations.push(Validation {
        ranges: vec![range("B5:B6")],
        criterion: Criterion::List {
            source: "\"да,нет\"".to_owned(),
            has_arrow: true,
        },
        skips_blank: true,
        prompt: Message::default(),
        shows_prompt: false,
        alert: Message::default(),
        severity: Severity::Stop,
        shows_alert: true,
        ime_mode: None,
    });
    let signature = Signature::new("Автор", String::new());
    let remark = Remark::new(CommentId(1), &signature, "Заметка").unwrap();
    extras.comments.push(SheetComment {
        cell: Cell::new(1, 0),
        thread: Thread::new(remark),
        is_note: true,
    });
    extras.filter = Some(RowFilter {
        range: range("A1:C5"),
        columns: BTreeMap::from([(
            0,
            ColumnFilter::Tests {
                first: Test {
                    relation: Relation::Greater,
                    operand: "1".to_owned(),
                },
                second: None,
            },
        )]),
    });
    extras.figures.push(SheetFigure {
        id: FigureId::default(),
        name: "Рамка".to_owned(),
        description: String::new(),
        anchor: anchor(),
        placement: Placement::MoveAndSize,
        art: Art::from(figure()),
        origin: None,
    });
    extras.charts.push(ChartObject {
        id: ChartId::default(),
        name: "Диаграмма".to_owned(),
        anchor: anchor(),
        placement: Placement::Move,
        chart: chart(),
        pivot: None,
        origin: None,
        place: None,
    });
    let mut second = Sheet {
        name: "Второй лист".to_owned(),
        ..Sheet::default()
    };
    second.cells.insert(
        Cell::parse("B1").unwrap(),
        Entry {
            value: Value::Number(0.0),
            ..Entry::default()
        },
    );
    ledger.sheets = vec![sheet, second];
    ledger.names = vec![Name {
        name: "Ставка".to_owned(),
        sheet: None,
        formula: formula("'Второй лист'!$B$1", single),
        is_hidden: false,
    }];
    ledger
}

fn again(ledger: &Ledger) -> Ledger {
    let (bytes, notices) =
        ro_xls::write(ledger, None, Language::English, &Limits::default()).unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    let root = ro_compound::open(&bytes, &Limits::default()).unwrap();
    ro_xls::read(&root, &[]).unwrap().ledger
}

#[test]
fn a_book_is_read_back() {
    let source = sample();
    let ledger = again(&source);
    assert!(ledger.has_same_content(&source));
    let sheet = &ledger.sheets[0];
    let look = &ledger.looks[sheet.cells[&Cell::new(0, 0)].look];
    assert_eq!(look.number, "#,##0.00\" ₽\"");
    assert!(look.font.bold);
    assert_eq!(look.fill, Some([0xAB, 0xCD, 0xEF]));
    assert_eq!(sheet.frozen, Cell::new(1, 0));
    assert_eq!(
        (sheet.zoom, sheet.tab),
        (Some(120), Some([0xC0, 0x10, 0x20]))
    );
    let names: Vec<_> = ledger.names.iter().map(|own| own.name.as_str()).collect();
    assert_eq!(names, ["Ставка"]);
}

#[test]
fn an_old_name_does_not_turn_into_a_cell_address() {
    let mut ledger = sample();
    ledger.names[0].name = "On_".to_owned();
    let at = Cell::parse("H40").unwrap();
    ledger.sheets[0].cells.insert(
        at,
        Entry {
            value: Value::Number(0.0),
            formula: Some(formula("SUM(On_)", FormulaKind::default())),
            ..Entry::default()
        },
    );
    let (mut bytes, _) =
        ro_xls::write(&ledger, None, Language::English, &Limits::default()).unwrap();
    // Старый Excel разрешал имя `On2`: столбца ON в нём не было. Формулы
    // хранят номер имени, поэтому само имя стоит в файле один раз.
    let places: Vec<_> = (0..bytes.len())
        .filter(|at| bytes[*at..].starts_with(b"On_"))
        .collect();
    assert_eq!(places.len(), 1);
    bytes[places[0] + 2] = b'2';
    let root = ro_compound::open(&bytes, &Limits::default()).unwrap();
    let ledger = ro_xls::read(&root, &[]).unwrap().ledger;
    assert_eq!(ledger.names[0].name, "_On2");
    let own = ledger.sheets[0].cells[&at].formula.as_ref().unwrap();
    assert_eq!(own.source, "SUM(_On2)");
}

#[test]
fn everything_over_the_cells_is_read_back() {
    let source = sample();
    let ledger = again(&source);
    let (own, other) = (&source.sheets[0].extras, &ledger.sheets[0].extras);
    assert_eq!(own.links, other.links);
    assert_eq!(own.rules, other.rules);
    assert_eq!(own.validations, other.validations);
    assert_eq!(own.filter, other.filter);
    let comment = &other.comments[0];
    assert_eq!(comment.cell, Cell::new(1, 0));
    assert_eq!(comment.thread.remark.text, "Заметка");
    assert_eq!(comment.thread.remark.signature.author, "Автор");
    let figure = &other.figures[0];
    assert_eq!(
        (figure.name.as_str(), figure.art.text()),
        ("Рамка", "Надпись".to_owned())
    );
    let chart = &other.charts[0];
    assert_eq!(
        (chart.name.as_str(), chart.placement),
        ("Диаграмма", Placement::Move)
    );
    let (own, chart) = (&own.charts[0].chart, &chart.chart);
    assert_eq!((own.kind, own.legend), (chart.kind, chart.legend));
    assert_eq!(own.title, chart.title);
    assert_eq!(own.series[0].values, chart.series[0].values);
    assert_eq!(own.series[0].color, chart.series[0].color);
}

#[test]
fn data_beyond_the_old_sheet_stops_the_export() {
    let mut ledger = sample();
    let entry = Entry {
        value: Value::Number(1.0),
        ..Entry::default()
    };
    ledger.sheets[0].cells.insert(Cell::new(70_000, 0), entry);
    let error = ro_xls::write(&ledger, None, Language::English, &Limits::default()).unwrap_err();
    assert_eq!(error, ro_xls::XlsError::TooWide("Данные".to_owned()));
}

/// Книга из другой программы открывается через XLSX. Номера фигур и мелкие
/// доли пункта у неё свои.
#[test]
fn figures_of_a_foreign_book_are_told_apart_and_saved() {
    let own = |width| SheetFigure {
        id: FigureId::default(),
        name: "Фигура".into(),
        description: String::new(),
        anchor: ChartAnchor::Sized {
            from: Corner {
                cell: Cell::default(),
                x: 15.317_840_576_171_875,
                y: 0.0,
            },
            width,
            height: 42.0,
        },
        placement: Placement::Move,
        art: Art::from(figure()),
        origin: None,
    };
    let mut ledger = sample();
    ledger.sheets[0].extras.figures = vec![own(407.742_187_5), own(20.0)];
    let environment = ro_calc::Environment::default();
    let (file, book) = ro_ledger::open(&ledger, &Limits::default(), environment).unwrap();
    let figures = &book.layouts[0].figures;
    assert_eq!(figures.len(), 2);
    assert_ne!(figures[0].id, figures[1].id);
    file.write(&book).unwrap();
}

#[test]
fn a_cropped_picture_of_a_foreign_book_is_saved() {
    let image: &[u8] = b"\x89PNG\r\n\x1a\n";
    let mut ledger = sample();
    ledger.sheets[0].extras.pictures = vec![SheetPicture {
        id: PictureId::default(),
        name: "Рисунок".into(),
        description: String::new(),
        anchor: anchor(),
        placement: Placement::MoveAndSize,
        crop: [20_520, 0, 20_539, 28_462],
        rotation: 0,
        flips: (false, false),
        resource: "image.png".into(),
        data: Some(PictureData(image.into())),
        origin: None,
    }];
    let environment = ro_calc::Environment::default();
    let (file, book) = ro_ledger::open(&ledger, &Limits::default(), environment).unwrap();
    // Запись сверяет обрезку с прочитанной.
    file.write(&book).unwrap();
}

#[test]
fn a_group_of_a_foreign_book_is_saved() {
    let part = |x, width, rotation| Part {
        frame: Frame {
            x,
            y: 0.25,
            width,
            height: 0.5,
        },
        figure: Figure {
            rotation,
            ..figure()
        },
    };
    let mut ledger = sample();
    ledger.sheets[0].extras.figures = vec![SheetFigure {
        id: FigureId::default(),
        name: "Группа".into(),
        description: String::new(),
        anchor: anchor(),
        placement: Placement::MoveAndSize,
        art: Art::Group(vec![part(0.0, 1.0 / 3.0, 0), part(0.6, 0.4, 2_700_000)]),
        origin: None,
    }];
    let environment = ro_calc::Environment::default();
    let (file, book) = ro_ledger::open(&ledger, &Limits::default(), environment).unwrap();
    // Запись сама читает книгу обратно и сверяет части группы.
    file.write(&book).unwrap();
}

#[test]
fn filtered_rows_of_a_foreign_book_stay_filtered() {
    let open = |ledger: &Ledger| {
        let environment = ro_calc::Environment::default();
        ro_ledger::open(ledger, &Limits::default(), environment).unwrap()
    };
    let mut ledger = sample();
    let sheet = &mut ledger.sheets[0];
    for (row, value) in [0.0, 5.0, 20.0, 40.0].into_iter().enumerate() {
        let entry = Entry {
            value: Value::Number(value),
            ..Entry::default()
        };
        sheet.cells.insert(Cell::new(row as u32, 6), entry);
    }
    let first = Test {
        relation: Relation::Greater,
        operand: "6".into(),
    };
    let tests = ColumnFilter::Tests {
        first,
        second: None,
    };
    let filter = RowFilter {
        range: range("G1:G4"),
        columns: BTreeMap::from([(6, tests)]),
    };
    sheet.extras.filter = Some(filter.clone());
    // Условие прячет вторую строку, а в файле она видна: отбор устарел.
    let (file, book) = open(&ledger);
    assert_eq!(book.layouts[0].filter, None);
    file.write(&book).unwrap();

    ledger.sheets[0].rows.entry(1).or_default().is_hidden = true;
    let (file, book) = open(&ledger);
    assert_eq!(book.layouts[0].filter, Some(filter));
    let data = book.book.sheet(book.layouts[0].id).unwrap();
    assert!(data.filtered_rows.contains(&1) && !data.hidden_rows.contains(&1));
    file.write(&book).unwrap();
}

/// Вид ряда и место, которых в XLSX нет, не мешают сохранить диаграмму.
#[test]
fn a_chart_of_a_foreign_book_is_saved() {
    let mut ledger = sample();
    let own = ledger.sheets.iter_mut().find_map(|sheet| {
        let charts = &mut sheet.extras.charts;
        charts.first_mut()
    });
    let own = own.unwrap();
    own.placement = Placement::Fixed;
    own.anchor = ChartAnchor::Sized {
        from: Corner {
            cell: Cell::default(),
            x: 0.1,
            y: 0.0,
        },
        width: 300.3,
        height: 200.0,
    };
    own.chart.kind = ChartKind::Column;
    for series in &mut own.chart.series {
        series.overlay = None;
        series.trace.line = false;
        series.trace.marker = false;
    }
    let environment = ro_calc::Environment::default();
    let (file, book) = ro_ledger::open(&ledger, &Limits::default(), environment).unwrap();
    file.write(&book).unwrap();
}

/// Функции Excel 2007 в старой книге записаны именем с приставкой: без неё
/// и Excel, и LibreOffice ищут макрос.
#[test]
fn functions_of_excel_2007_are_named_as_excel_does() {
    let mut ledger = sample();
    ledger.iteration = Some((50, 0.01));
    let text = "IFERROR(SUMIFS(A1:A3,A1:A3,\">0\"),WORKDAY(1,2))";
    let entry = Entry {
        value: Value::Number(0.0),
        formula: Some(formula(text, FormulaKind::Legacy)),
        ..Entry::default()
    };
    let place = Cell::new(9, 0);
    ledger.sheets[0].cells.insert(place, entry);
    let (bytes, _) = ro_xls::write(&ledger, None, Language::English, &Limits::default()).unwrap();
    // «Пакет анализа» — надстройка: его функции записаны внешними именами.
    let is_there = |name: &[u8]| bytes.windows(name.len()).any(|own| own == name);
    assert!(is_there(b"\x07\0WORKDAY") && !is_there(b"_xlfn.WORKDAY"));
    for name in ["_xlfn.IFERROR", "_xlfn.SUMIFS"] {
        let found = bytes.windows(name.len()).any(|own| own == name.as_bytes());
        assert!(found, "{name}");
    }
    let again = again(&ledger);
    assert_eq!(again.iteration, ledger.iteration);
    let own = again.sheets[0].cells[&place].formula.as_ref().unwrap();
    assert_eq!(own.source, text);
}

#[test]
fn russian_excel_toolpak_names_return_as_calculable_formulas() {
    let mut ledger = sample();
    let at = Cell::new(9, 0);
    let source = "WORKDAY(46375,1)+NETWORKDAYS(46375,46380)+EDATE(46375,1)";
    ledger.sheets[0].cells.insert(
        at,
        Entry {
            formula: Some(formula(source, FormulaKind::Legacy)),
            value: Value::Number(0.0),
            ..Entry::default()
        },
    );
    let limits = Limits::default();
    let (bytes, notes) = ro_xls::write(&ledger, None, Language::Russian, &limits).unwrap();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].get(Language::Russian).contains("LibreOffice"));
    let root = ro_compound::open(&bytes, &limits).unwrap();
    let stream = root.stream("Workbook").unwrap();
    for name in ["РАБДЕНЬ", "ЧИСТРАБДНИ", "ДАТАМЕС"] {
        let utf16: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(stream.windows(utf16.len()).any(|part| part == utf16));
    }
    let book = ro_xls::read(&root, &[]).unwrap().ledger;
    let entry = &book.sheets[0].cells[&at];
    assert_eq!(entry.formula.as_ref().unwrap().source, source);
}
