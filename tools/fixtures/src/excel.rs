//! Книги Excel.

use ro_documents::DocumentKind;
use ro_i18n::Language;

use crate::archive::{Archive, OFFICE};

const SPACES: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Одна ячейка: адрес, формула и сохранённое значение.
enum Cell<'a> {
    Text(&'a str, &'a str),
    Number(&'a str, &'a str),
    Formula(&'a str, &'a str, &'a str),
}

/// Строки листа. Ячейки заранее идут по порядку.
fn rows(cells: &[Cell<'_>]) -> String {
    let mut output = String::new();
    let mut current = "";
    for cell in cells {
        let (Cell::Text(at, _) | Cell::Number(at, _) | Cell::Formula(at, _, _)) = cell;
        let row = at.trim_start_matches(|letter: char| letter.is_ascii_alphabetic());
        if row != current {
            if !current.is_empty() {
                output.push_str("</row>");
            }
            output.push_str(&format!("<row r=\"{row}\">"));
            current = row;
        }
        output.push_str(&match cell {
            Cell::Text(at, text) => {
                format!("<c r=\"{at}\" t=\"inlineStr\"><is><t>{text}</t></is></c>")
            }
            Cell::Number(at, value) => format!("<c r=\"{at}\"><v>{value}</v></c>"),
            Cell::Formula(at, formula, value) => {
                format!("<c r=\"{at}\"><f>{formula}</f><v>{value}</v></c>")
            }
        });
    }
    if !current.is_empty() {
        output.push_str("</row>");
    }
    format!("<sheetData>{output}</sheetData>")
}

/// Книга из листов с именами. Хвост книги — имена и настройки пересчёта.
fn book(language: Language, sheets: &[(&str, String)], tail: &str) -> Archive {
    let mut archive = Archive::new(DocumentKind::Sheets, language);
    let mut list = String::new();
    for (index, (name, body)) in sheets.iter().enumerate() {
        let number = index + 1;
        let part = format!("xl/worksheets/sheet{number}.xml");
        let sheet = format!("<worksheet {SPACES}>{body}</worksheet>");
        let id = match index {
            0 => {
                archive.replace(&part, &sheet);
                "rId1".to_owned()
            }
            _ => {
                archive.add(
                    &part,
                    &format!("{OFFICE}.spreadsheetml.worksheet+xml"),
                    &sheet,
                );
                archive.link("xl/workbook.xml", "worksheet", &part)
            }
        };
        list.push_str(&format!(
            "<sheet name=\"{name}\" sheetId=\"{number}\" r:id=\"{id}\"/>"
        ));
    }
    archive.replace(
        "xl/workbook.xml",
        &format!("<workbook {SPACES}><sheets>{list}</sheets>{tail}</workbook>"),
    );
    archive
}

/// Столбчатая диаграмма итога на втором листе.
fn add_chart(archive: &mut Archive, title: &str, sheet: &str) {
    let chart = format!(
        "<c:chartSpace xmlns:c=\"{CHART}\" xmlns:a=\"{DRAWING}\"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{title}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>\
         <c:plotArea><c:layout/><c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>\
         <c:ser><c:idx val=\"0\"/><c:order val=\"0\"/>\
         <c:cat><c:strRef><c:f>{sheet}!$A$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{title}</c:v></c:pt></c:strCache></c:strRef></c:cat>\
         <c:val><c:numRef><c:f>{sheet}!$B$1</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>37.5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>\
         <c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart>\
         <c:catAx><c:axId val=\"1\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:catAx>\
         <c:valAx><c:axId val=\"2\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:crossAx val=\"1\"/></c:valAx>\
         </c:plotArea><c:plotVisOnly val=\"1\"/></c:chart></c:chartSpace>"
    );
    let anchor = |name: &str, column: u32, row: u32| {
        format!(
            "<xdr:{name}><xdr:col>{column}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:{name}>"
        )
    };
    let drawing = format!(
        "<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"{DRAWING}\"><xdr:twoCellAnchor>{}{}\
         <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"{title}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
         <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"{CHART}\">\
         <c:chart xmlns:c=\"{CHART}\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId1\"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>",
        anchor("from", 3, 1),
        anchor("to", 9, 15),
    );
    let part = "xl/drawings/drawing1.xml";
    archive.add(part, &format!("{OFFICE}.drawing+xml"), &drawing);
    archive.add(
        "xl/charts/chart1.xml",
        &format!("{OFFICE}.drawingml.chart+xml"),
        &chart,
    );
    archive.link(part, "chart", "xl/charts/chart1.xml");
    let second = "xl/worksheets/sheet2.xml";
    let id = archive.link(second, "drawing", part);
    archive.change(
        second,
        "</worksheet>",
        &format!("<drawing r:id=\"{id}\"/></worksheet>"),
    );
}

/// Количество и цена на первом листе, итог и диаграмма на втором.
pub fn report(language: Language) -> Vec<u8> {
    let pick = |russian, english| language.pick(russian, english);
    let (data, totals) = (pick("Данные", "Data"), pick("Итоги", "Totals"));
    let total = pick("Итог месяца", "Monthly total");
    let formula = format!("{data}!A2*{data}!B2");
    let first = rows(&[
        Cell::Text("A1", pick("Количество", "Quantity")),
        Cell::Text("B1", pick("Цена", "Price")),
        Cell::Number("A2", "3"),
        Cell::Number("B2", "12.5"),
    ]);
    let second = rows(&[
        Cell::Text("A1", total),
        Cell::Formula("B1", &formula, "37.5"),
        Cell::Text("A2", pick("С налогом", "With tax")),
        Cell::Formula("B2", "ROUND(B1*1.2,2)", "45"),
    ]);
    let mut archive = book(language, &[(data, first), (totals, second)], "");
    add_chart(&mut archive, total, totals);
    archive.into_bytes()
}

pub fn x01() -> Vec<u8> {
    report(Language::Russian)
}

/// Смешанные ссылки, имя диапазона и ссылка между листами.
pub fn x02() -> Vec<u8> {
    let first = rows(&[
        Cell::Number("B1", "10"),
        Cell::Number("C1", "20"),
        Cell::Number("A2", "2"),
        Cell::Formula("B2", "$A2*B$1", "20"),
        Cell::Formula("C2", "$A2*C$1", "40"),
        Cell::Number("A3", "3"),
        Cell::Formula("B3", "SUM(Числа)", "5"),
    ]);
    let second = rows(&[Cell::Formula("A1", "'Исходный лист'!B2+1", "21")]);
    let names = "<definedNames><definedName name=\"Числа\">'Исходный лист'!$A$2:$A$3</definedName></definedNames>";
    let sheets = [("Исходный лист", first), ("Сводка", second)];
    book(Language::Russian, &sheets, names).into_bytes()
}

/// Занятая ячейка на пути динамического массива и старая формула массива.
pub fn x03() -> Vec<u8> {
    let sheet = "<sheetData><row r=\"2\"><c r=\"B2\" t=\"inlineStr\"><is><t>занято</t></is></c></row>\
        <row r=\"4\"><c r=\"A4\"><v>1</v></c><c r=\"C4\"><f t=\"array\" ref=\"C4:C5\">A4:A5*10</f><v>10</v></c></row>\
        <row r=\"5\"><c r=\"A5\"><v>2</v></c><c r=\"C5\"><v>20</v></c></row></sheetData>";
    let sheets = [("Массивы", sheet.to_owned())];
    book(Language::Russian, &sheets, "").into_bytes()
}

/// Имя с LAMBDA, вызов вместе с LET и ручной пересчёт.
pub fn x04() -> Vec<u8> {
    let sheet = rows(&[
        Cell::Number("A1", "3"),
        Cell::Number("B1", "4"),
        Cell::Formula("C1", "Площадь(A1,B1)", "12"),
        Cell::Formula("D1", "_xlfn.LET(_xlpm.s,Площадь(A1,B1),_xlpm.s+1)", "13"),
    ]);
    let tail = "<definedNames><definedName name=\"Площадь\">_xlfn.LAMBDA(_xlpm.a,_xlpm.b,_xlpm.a*_xlpm.b)</definedName></definedNames>\
        <calcPr calcMode=\"manual\" calcId=\"191029\"/>";
    book(Language::Russian, &[("Лист1", sheet)], tail).into_bytes()
}

/// Внешняя книга, пользовательская функция и сохранённые значения.
pub fn x05() -> Vec<u8> {
    let sheet = rows(&[
        Cell::Number("A1", "2"),
        Cell::Formula("B1", "[1]Курсы!$A$1*A1", "180"),
        Cell::Formula("C1", "MyTax(A1)", "0.4"),
        Cell::Formula("D1", "A1*10", "20"),
    ]);
    let tail = "<externalReferences><externalReference r:id=\"OUTSIDE\"/></externalReferences>";
    let mut archive = book(Language::Russian, &[("Лист1", sheet)], tail);
    let part = "xl/externalLinks/externalLink1.xml";
    let body = format!(
        "<externalLink {SPACES}><externalBook r:id=\"rId1\"><sheetNames><sheetName val=\"Курсы\"/></sheetNames>\
         <sheetDataSet><sheetData sheetId=\"0\"><row r=\"1\"><cell r=\"A1\"><v>90</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"
    );
    archive.add(
        part,
        &format!("{OFFICE}.spreadsheetml.externalLink+xml"),
        &body,
    );
    archive.link_outside(
        part,
        "externalLinkPath",
        "http://example.invalid/rates.xlsx",
    );
    let id = archive.link("xl/workbook.xml", "externalLink", part);
    archive.change("xl/workbook.xml", "OUTSIDE", &id);
    archive.into_bytes()
}

/// Книга с данными диаграммы для слайда.
pub(crate) fn chart_data() -> Vec<u8> {
    let sheet = rows(&[
        Cell::Text("B1", "Выручка"),
        Cell::Text("A2", "Май"),
        Cell::Number("B2", "30"),
        Cell::Text("A3", "Июнь"),
        Cell::Number("B3", "37.5"),
    ]);
    book(Language::Russian, &[("Лист1", sheet)], "").into_bytes()
}

/// Девять столбцов чисел, сумма каждой строки и общий итог в L1. Правка любого
/// числа пересчитывает две формулы.
pub fn load(language: Language, cells: usize) -> Vec<u8> {
    let count = cells / 10;
    let mut output = String::new();
    let mut total = 0;
    for row in 1..=count {
        output.push_str(&format!("<row r=\"{row}\">"));
        let mut sum = 0;
        for (index, column) in ('A'..='I').enumerate() {
            let value = (row * 7 + index * 13) % 100;
            sum += value;
            output.push_str(&format!("<c r=\"{column}{row}\"><v>{value}</v></c>"));
        }
        total += sum;
        output.push_str(&format!(
            "<c r=\"J{row}\"><f>SUM(A{row}:I{row})</f><v>{sum}</v></c>"
        ));
        if row == 1 {
            output.push_str("<c r=\"L1\"><f>SUM(J:J)</f><v>TOTAL</v></c>");
        }
        output.push_str("</row>");
    }
    let body = output.replacen("TOTAL", &total.to_string(), 1);
    let body = format!("<sheetData>{body}</sheetData>");
    book(language, &[("Данные", body)], "").into_bytes()
}
