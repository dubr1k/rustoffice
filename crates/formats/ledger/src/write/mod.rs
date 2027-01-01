//! Сборка книги XLSX.

mod sheet;
mod styles;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ro_calc::{Environment, SheetId};
use ro_codecs::Limits;
use ro_codecs::xml::escape_attribute;
use ro_drawing::{THEME_TYPE, usual_theme_xml};
use ro_opc::Package;
use ro_sheets::{
    ChartAnchor, ChartId, FigureId, PictureId, Placement, RowFilter, SheetVisibility, Workbook,
};
use ro_xlsx::{XlsxError, XlsxFile};

use crate::Ledger;

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MAIN: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const KIND: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

/// Собирает из книги файл XLSX и открывает его обычным путём.
pub fn open(
    ledger: &Ledger,
    limits: &Limits,
    environment: Environment,
) -> Result<(XlsxFile, Workbook), XlsxError> {
    let mut package = Package::from_parts(parts(ledger), *limits)?;
    ro_properties_format::write(&mut package, &ledger.properties)?;
    let (file, mut workbook) = XlsxFile::open(package.to_bytes()?, *limits, environment)?;
    workbook.protection.clone_from(&ledger.protection);
    let (mut picture, mut chart, mut figure) = (0, 0, 0);
    for (sheet, layout) in ledger.sheets.iter().zip(&mut workbook.layouts) {
        let extras = &sheet.extras;
        layout.protection.clone_from(&extras.protection);
        layout.scenarios.clone_from(&extras.scenarios);
        layout.rules.clone_from(&extras.rules);
        layout.validations.clone_from(&extras.validations);
        layout.links.clone_from(&extras.links);
        layout.comments.clone_from(&extras.comments);
        layout.figures.clone_from(&extras.figures);
        for own in &mut layout.figures {
            figure += 1;
            own.id = FigureId(figure);
            (own.anchor, own.placement) = settled(own.anchor, own.placement);
            own.origin = None;
        }
        layout.print.clone_from(&extras.print);
        layout.pictures.clone_from(&extras.pictures);
        for own in &mut layout.pictures {
            picture += 1;
            own.id = PictureId(picture);
            (own.anchor, own.placement) = settled(own.anchor, own.placement);
            own.origin = None;
        }
        layout.charts.clone_from(&extras.charts);
        for own in &mut layout.charts {
            chart += 1;
            own.id = ChartId(chart);
            (own.anchor, own.placement) = settled(own.anchor, own.placement);
            (own.origin, own.place) = (None, None);
        }
    }
    let sheets: Vec<SheetId> = workbook.layouts.iter().map(|layout| layout.id).collect();
    for (sheet, id) in ledger.sheets.iter().zip(sheets) {
        if let Some(filter) = &sheet.extras.filter {
            restore_filter(&mut workbook, id, filter);
        }
    }
    workbook.refresh_charts();
    Ok((file, workbook))
}

/// Место, каким его хранит XLSX: объект с заданным размером всегда привязан к
/// ячейке.
fn settled(anchor: ChartAnchor, placement: Placement) -> (ChartAnchor, Placement) {
    let placement = match anchor {
        ChartAnchor::Sized { .. } => Placement::Move,
        ChartAnchor::Cells { .. } => placement,
    };
    (anchor.settled(), placement)
}

/// Возвращает отбор строк. В описании книги спрятанная им строка не отличается
/// от скрытой вручную. Если условие даёт другой набор, строки остаются как в
/// файле, а отбор снимается: приписать ему чужие строки нельзя.
fn restore_filter(workbook: &mut Workbook, sheet: SheetId, filter: &RowFilter) {
    let Some(data) = workbook.book.sheet(sheet) else {
        return;
    };
    let hidden = data.hidden_rows.clone();
    let body = filter.range.start.row..=filter.range.end.row;
    let (own, rest): (BTreeSet<u32>, BTreeSet<u32>) =
        hidden.iter().copied().partition(|row| body.contains(row));
    workbook.book.set_hidden_rows(sheet, rest, own.clone());
    let found = workbook.filter_rows(sheet, filter).ok();
    let Some((_, inputs)) = found.filter(|(rows, _)| *rows == own) else {
        return workbook.book.set_hidden_rows(sheet, hidden, []);
    };
    if let Some(layout) = workbook.layouts.iter_mut().find(|own| own.id == sheet) {
        layout.filter = Some(filter.clone());
        layout.filter_inputs = inputs;
    }
}

/// Общие строки книги.
#[derive(Default)]
struct Strings {
    known: HashMap<String, usize>,
    items: Vec<String>,
}

impl Strings {
    fn add(&mut self, item: String) -> usize {
        if let Some(index) = self.known.get(&item) {
            return *index;
        }
        self.items.push(item.clone());
        self.known.insert(item, self.items.len() - 1);
        self.items.len() - 1
    }
}

fn parts(ledger: &Ledger) -> Vec<(String, Vec<u8>)> {
    let mut strings = Strings::default();
    let mut parts = BTreeMap::new();
    let mut types = String::new();
    let mut relations = Vec::new();
    let mut list = String::new();
    let mut add = |name: &str, kind: &str, text: String| {
        types.push_str(&format!(
            "<Override PartName=\"/xl/{name}.xml\" ContentType=\"{KIND}.{kind}+xml\"/>"
        ));
        parts.insert(format!("xl/{name}.xml"), HEADER.to_owned() + &text);
    };
    for (index, sheet) in ledger.sheets.iter().enumerate() {
        let number = index + 1;
        let name = format!("worksheets/sheet{number}");
        let is_active = index == ledger.active;
        add(
            &name,
            "worksheet",
            sheet::sheet(ledger, sheet, is_active, &mut strings),
        );
        relations.push(("worksheet", format!("{name}.xml")));
        let state = match sheet.visibility {
            SheetVisibility::Visible => "",
            SheetVisibility::Hidden => " state=\"hidden\"",
            SheetVisibility::VeryHidden => " state=\"veryHidden\"",
        };
        list += &format!(
            "<sheet name=\"{}\" sheetId=\"{number}\"{state} r:id=\"rId{number}\"/>",
            escape_attribute(&sheet.name)
        );
    }
    add("styles", "styles", styles::styles(&ledger.looks));
    relations.push(("styles", "styles.xml".to_owned()));
    let items: String = strings.items.concat();
    add(
        "sharedStrings",
        "sharedStrings",
        format!("<sst {MAIN}>{items}</sst>"),
    );
    relations.push(("sharedStrings", "sharedStrings.xml".to_owned()));
    relations.push(("theme", "theme/theme1.xml".to_owned()));
    let dates = if ledger.is_1904 {
        "<workbookPr date1904=\"1\"/>"
    } else {
        ""
    };
    let iteration = ledger.iteration.map(|(count, delta)| {
        format!("<calcPr iterate=\"1\" iterateCount=\"{count}\" iterateDelta=\"{delta}\"/>")
    });
    let iteration = iteration.unwrap_or_default();
    add(
        "workbook",
        "sheet.main",
        format!(
            "<workbook {MAIN} xmlns:r=\"{REL}\">{dates}<bookViews><workbookView activeTab=\"{}\"/></bookViews>\
             <sheets>{list}</sheets>{}{iteration}</workbook>",
            ledger.active,
            names(ledger)
        ),
    );
    // Без темы другие программы рисуют диаграммы без цветов прозрачными.
    parts.insert(
        "xl/theme/theme1.xml".to_owned(),
        HEADER.to_owned() + &usual_theme_xml(),
    );
    types += &format!("<Override PartName=\"/xl/theme/theme1.xml\" ContentType=\"{THEME_TYPE}\"/>");
    let related = |items: &[(&str, String)]| {
        let items = items.iter().enumerate().map(|(index, (kind, target))| {
            format!(
                "<Relationship Id=\"rId{}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>",
                index + 1
            )
        });
        format!(
            "{HEADER}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
            items.collect::<String>()
        )
    };
    let head = format!(
        "{HEADER}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>{types}</Types>"
    );
    let root = related(&[("officeDocument", "xl/workbook.xml".to_owned())]);
    let mut output = vec![
        ("[Content_Types].xml".to_owned(), head.into_bytes()),
        ("_rels/.rels".to_owned(), root.into_bytes()),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            related(&relations).into_bytes(),
        ),
    ];
    output.extend(
        parts
            .into_iter()
            .map(|(name, text)| (name, text.into_bytes())),
    );
    output
}

fn names(ledger: &Ledger) -> String {
    let names = ledger.names.iter().map(|name| {
        let sheet = name.sheet.map(|sheet| format!(" localSheetId=\"{sheet}\""));
        let hidden = if name.is_hidden { " hidden=\"1\"" } else { "" };
        format!(
            "<definedName name=\"{}\"{}{hidden}>{}</definedName>",
            escape_attribute(&name.name),
            sheet.unwrap_or_default(),
            ro_xlsx::text::encode(&name.formula.for_file())
        )
    });
    let names: String = names.collect();
    match names.is_empty() {
        true => names,
        false => format!("<definedNames>{names}</definedNames>"),
    }
}
