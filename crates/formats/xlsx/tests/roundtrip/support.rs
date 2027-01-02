//! Синтетическая книга из двух листов и действия с ней.

use ro_calc::{CellKey, Environment, Value};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::Package;
use ro_sheets::SheetsSession;
use ro_xlsx::XlsxFile;

const ROOT: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const KIND: &str = "application/vnd.openxmlformats-officedocument";

/// Части книги: данные на первом листе, итог и диаграмма на втором.
pub struct Parts {
    pub first: String,
    pub second: String,
    pub workbook: String,
    /// Имя, тип содержимого, отношение и тело частей книги.
    pub extra: Vec<Extra>,
    /// То же для частей первого листа.
    pub objects: Vec<Extra>,
}

type Extra = (&'static str, &'static str, &'static str, String);

impl Default for Parts {
    fn default() -> Self {
        Self {
            first: "<cols><col min=\"1\" max=\"3\" width=\"12.7109375\" customWidth=\"1\"/></cols><sheetData>\
                <row r=\"1\" spans=\"1:2\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c></row>\
                <row r=\"2\"><c r=\"A2\"><v>3</v></c><c r=\"B2\" s=\"1\"><v>12.5</v></c></row></sheetData>\
                <conditionalFormatting sqref=\"A2\"><cfRule type=\"cellIs\" priority=\"1\" operator=\"greaterThan\"><formula>5</formula></cfRule></conditionalFormatting>".into(),
            second: "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Итог</t></is></c>\
                <c r=\"B1\"><f>Данные!A2*Данные!B2</f><v>37.5</v></c></row>\
                <row r=\"3\"><c r=\"B3\"><f t=\"shared\" ref=\"B3:B5\" si=\"0\">$B$1+ROW()</f><v>40.5</v></c></row>\
                <row r=\"4\"><c r=\"B4\"><f t=\"shared\" si=\"0\"/><v>41.5</v></c></row>\
                <row r=\"5\"><c r=\"B5\"><f t=\"shared\" si=\"0\"/><v>42.5</v></c></row></sheetData><drawing r:id=\"rId1\"/>".into(),
            workbook: "<definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">Данные!$A$1:$B$2</definedName>\
                <definedName name=\"Цена\">Данные!$B$2</definedName></definedNames><calcPr calcId=\"191029\"/>".into(),
            extra: Vec::new(),
            objects: Vec::new(),
        }
    }
}

pub const CHART: &str = "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
    xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Итог месяца</a:t></a:r></a:p></c:rich></c:tx></c:title>\
    <c:plotArea><c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:ser><c:idx val=\"0\"/>\
    <c:cat><c:strRef><c:f>Итоги!$A$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Итог</c:v></c:pt></c:strCache></c:strRef></c:cat>\
    <c:val><c:numRef><c:f>Итоги!$B$1</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>37.5</c:v></c:pt></c:numCache></c:numRef></c:val>\
    </c:ser></c:barChart></c:plotArea><c:legend/></c:chart></c:chartSpace>";

const DRAWING: &str = "<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
    xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
    <xdr:twoCellAnchor><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
    <xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>15</xdr:row><xdr:rowOff>12700</xdr:rowOff></xdr:to>\
    <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"Диаграмма 1\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
    <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
    <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"rId1\"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>";

const STYLES: &str = "<numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"#,##0.00\\ &quot;₽&quot;\"/></numFmts>\
    <fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/><scheme val=\"minor\"/></font><font><b/><sz val=\"11\"/><color rgb=\"FFC00000\"/><name val=\"Calibri\"/></font></fonts>\
    <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
    <borders count=\"1\"><border><left/><right/><top/><bottom/></border></borders><cellStyleXfs count=\"1\"><xf/></cellStyleXfs>\
    <cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
    <xf numFmtId=\"164\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyProtection=\"1\"><alignment indent=\"1\"/><protection locked=\"0\"/></xf></cellXfs>";

pub fn package(parts: Parts) -> Vec<u8> {
    let relation = |id: u32, kind: &str, target: &str| {
        format!("<Relationship Id=\"rId{id}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>")
    };
    let relations = |items: String| {
        format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{items}</Relationships>"
        )
    };
    let mut types = String::new();
    let mut book_relations = [
        relation(1, "worksheet", "worksheets/sheet1.xml"),
        relation(2, "worksheet", "worksheets/sheet2.xml"),
        relation(3, "styles", "styles.xml"),
        relation(4, "sharedStrings", "sharedStrings.xml"),
        relation(5, "calcChain", "calcChain.xml"),
    ]
    .concat();
    let mut declare = |name: &str, kind: &str| {
        types.push_str(&format!(
            "<Override PartName=\"/{name}\" ContentType=\"{KIND}.{kind}+xml\"/>"
        ));
    };
    declare("xl/workbook.xml", "spreadsheetml.sheet.main");
    declare("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet");
    declare("xl/worksheets/sheet2.xml", "spreadsheetml.worksheet");
    declare("xl/styles.xml", "spreadsheetml.styles");
    declare("xl/sharedStrings.xml", "spreadsheetml.sharedStrings");
    declare("xl/calcChain.xml", "spreadsheetml.calcChain");
    declare("xl/drawings/drawing1.xml", "drawing");
    declare("xl/charts/chart1.xml", "drawingml.chart");
    for (index, (name, kind, relationship, _)) in parts.extra.iter().enumerate() {
        declare(&format!("xl/{name}"), kind);
        book_relations.push_str(&relation(index as u32 + 10, relationship, name));
    }
    let mut sheet_relations = String::new();
    for (index, (name, kind, relationship, _)) in parts.objects.iter().enumerate() {
        declare(&format!("xl/{name}"), kind);
        let target = format!("../{name}");
        sheet_relations.push_str(&relation(index as u32 + 1, relationship, &target));
    }
    let mut files = vec![
        (
            "[Content_Types].xml".to_owned(),
            format!(
                "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>{types}</Types>"
            ),
        ),
        (
            "_rels/.rels".to_owned(),
            relations(relation(1, "officeDocument", "xl/workbook.xml")),
        ),
        (
            "xl/workbook.xml".to_owned(),
            format!(
                "<workbook {ROOT}><sheets><sheet name=\"Данные\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Итоги\" sheetId=\"2\" r:id=\"rId2\"/></sheets>{}</workbook>",
                parts.workbook
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            relations(book_relations),
        ),
        (
            "xl/worksheets/sheet1.xml".to_owned(),
            format!("<worksheet {ROOT}>{}</worksheet>", parts.first),
        ),
        (
            "xl/worksheets/sheet2.xml".to_owned(),
            format!("<worksheet {ROOT}>{}</worksheet>", parts.second),
        ),
        (
            "xl/worksheets/_rels/sheet2.xml.rels".to_owned(),
            relations(relation(1, "drawing", "../drawings/drawing1.xml")),
        ),
        ("xl/drawings/drawing1.xml".to_owned(), DRAWING.to_owned()),
        (
            "xl/drawings/_rels/drawing1.xml.rels".to_owned(),
            relations(relation(1, "chart", "../charts/chart1.xml")),
        ),
        ("xl/charts/chart1.xml".to_owned(), CHART.to_owned()),
        (
            "xl/styles.xml".to_owned(),
            format!("<styleSheet {ROOT}>{STYLES}</styleSheet>"),
        ),
        (
            "xl/sharedStrings.xml".to_owned(),
            format!(
                "<sst {ROOT} count=\"2\" uniqueCount=\"2\"><si><t>Количество</t></si><si><r><rPr><b/></rPr><t>Це</t></r><r><t>на</t></r></si></sst>"
            ),
        ),
        (
            "xl/calcChain.xml".to_owned(),
            format!("<calcChain {ROOT}><c r=\"B1\" i=\"2\"/></calcChain>"),
        ),
    ];
    if !parts.objects.is_empty() {
        files.push((
            "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
            relations(sheet_relations),
        ));
    }
    for (name, _, _, body) in parts.extra.into_iter().chain(parts.objects) {
        files.push((format!("xl/{name}"), body));
    }
    let files = files
        .into_iter()
        .map(|(name, body)| (name, body.into_bytes()));
    Package::from_parts(files, Limits::default())
        .unwrap()
        .to_bytes()
        .unwrap()
}

pub struct Opened {
    pub file: XlsxFile,
    pub session: SheetsSession,
    pub bytes: Vec<u8>,
}

pub fn environment() -> Environment {
    Environment {
        now: 46_375.5,
        language: Language::Russian,
        ..Environment::default()
    }
}

pub fn open(parts: Parts) -> Opened {
    let bytes = package(parts);
    let (file, workbook) = XlsxFile::open(bytes.clone(), Limits::default(), environment()).unwrap();
    Opened {
        file,
        session: SheetsSession::new(workbook),
        bytes,
    }
}

impl Opened {
    pub fn key(&self, address: &str) -> CellKey {
        let model = self.session.model();
        let (sheet, range) = model
            .parse_range(address, model.first_sheet().unwrap())
            .unwrap();
        CellKey::new(sheet, range.start)
    }

    pub fn enter(&mut self, address: &str, text: &str) {
        let key = self.key(address);
        let edit = self
            .session
            .model()
            .enter(key, text, Language::Russian)
            .unwrap();
        self.session.commit(edit).unwrap();
    }

    pub fn value(&self, address: &str) -> Value {
        self.session.model().book.value(self.key(address))
    }

    /// Открывает пакет, в котором изменили часть.
    pub fn from_package(package: &Package) -> Self {
        let bytes = package.to_bytes().unwrap();
        let (file, workbook) =
            XlsxFile::open(bytes.clone(), Limits::default(), environment()).unwrap();
        Self {
            file,
            session: SheetsSession::new(workbook),
            bytes,
        }
    }

    pub fn save(&self) -> (Package, Opened) {
        let bytes = self.file.write(self.session.model()).unwrap();
        let (file, workbook) =
            XlsxFile::open(bytes.clone(), Limits::default(), environment()).unwrap();
        let package = Package::open(bytes.clone(), Limits::default()).unwrap();
        (
            package,
            Opened {
                file,
                session: SheetsSession::new(workbook),
                bytes,
            },
        )
    }
}

pub fn part(package: &Package, name: &str) -> String {
    String::from_utf8(package.part(name).unwrap().to_vec()).unwrap()
}

pub fn original(opened: &Opened, name: &str) -> String {
    part(
        &Package::open(opened.bytes.clone(), Limits::default()).unwrap(),
        name,
    )
}
