//! Документы Word.

use ro_documents::DocumentKind;
use ro_i18n::Language;

use crate::archive::{Archive, OFFICE};
use crate::load::Prose;

const SPACES: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" \
     xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\" \
     xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" \
     xmlns:x=\"urn:rustoffice:sample\" mc:Ignorable=\"x\"";
/// Страница A4 с полями как в обычном документе Word.
const SECTION: &str = "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
     <w:pgMar w:top=\"1134\" w:right=\"850\" w:bottom=\"1134\" w:left=\"1701\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr>";

fn run(text: &str) -> String {
    format!("<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
}

fn paragraph(text: &str) -> String {
    format!("<w:p>{}</w:p>", run(text))
}

fn heading(level: u8, runs: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"Heading{level}\"/></w:pPr>{runs}</w:p>")
}

/// Таблица с рамками, первая строка выделена жирным.
fn table(rows: &[[&str; 2]]) -> String {
    let sides = ["top", "left", "bottom", "right", "insideH", "insideV"];
    let borders: String = sides
        .iter()
        .map(|side| {
            format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/>")
        })
        .collect();
    let rows: String = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let bold = if index == 0 { "<w:rPr><w:b/></w:rPr>" } else { "" };
            let cells: String = row
                .iter()
                .map(|text| {
                    format!(
                        "<w:tc><w:tcPr><w:tcW w:w=\"3000\" w:type=\"dxa\"/></w:tcPr><w:p><w:r>{bold}<w:t>{text}</w:t></w:r></w:p></w:tc>"
                    )
                })
                .collect();
            format!("<w:tr>{cells}</w:tr>")
        })
        .collect();
    format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"6000\" w:type=\"dxa\"/><w:tblBorders>{borders}</w:tblBorders></w:tblPr>\
         <w:tblGrid><w:gridCol w:w=\"3000\"/><w:gridCol w:w=\"3000\"/></w:tblGrid>{rows}</w:tbl>"
    )
}

fn document(language: Language, body: &str) -> Archive {
    let mut archive = Archive::new(DocumentKind::Writer, language);
    let document = format!("<w:document {SPACES}><w:body>{body}{SECTION}</w:body></w:document>");
    archive.replace("word/document.xml", &document);
    archive
}

pub fn report(language: Language) -> Vec<u8> {
    let pick = |russian, english| language.pick(russian, english);
    let body = [
        heading(1, &run(pick("Отчёт за март", "March report"))),
        paragraph(pick(
            "Итог месяца составил 37,5 рубля.",
            "The monthly total is 37.5 roubles.",
        )),
        table(&[
            [pick("Показатель", "Measure"), pick("Значение", "Value")],
            [pick("Количество", "Quantity"), "3"],
            [pick("Цена", "Price"), pick("12,5", "12.5")],
        ]),
        heading(2, &run(pick("Вывод", "Conclusion"))),
        paragraph(pick(
            "В течение марта отдел снабжения провёл работу по закупке офисной бумаги, и в результате этой работы бумага была закуплена в полном объёме и без каких-либо задержек.",
            "During March the supply department carried out work on purchasing office paper, and as a result of this work the paper was purchased in full and without any delays.",
        )),
    ];
    document(language, &body.concat()).into_bytes()
}

/// Две страницы: заголовок, рисунок, таблица, сноска и комментарий.
pub fn w01() -> Vec<u8> {
    let picture = "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
        <wp:extent cx=\"2286000\" cy=\"1143000\"/><wp:docPr id=\"1\" name=\"Рисунок 1\" descr=\"Три столбца\"/>\
        <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic>\
        <pic:nvPicPr><pic:cNvPr id=\"1\" name=\"picture.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
        <pic:blipFill><a:blip r:embed=\"PICTURE\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
        <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2286000\" cy=\"1143000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
        </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>";
    let title = "<w:r><w:t xml:space=\"preserve\">Отчёт за </w:t></w:r><w:r><w:rPr><w:lang w:val=\"ru-RU\"/></w:rPr><w:t>Июнь</w:t></w:r><w:r><w:t xml:space=\"preserve\"> 2026</w:t></w:r>";
    let noted = format!(
        "<w:p>{}<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteReference w:id=\"1\"/></w:r>{}</w:p>",
        run("Продажи выросли"),
        run(" по сравнению с маем.")
    );
    let commented = format!(
        "<w:p>{}<w:commentRangeStart w:id=\"0\"/>{}<w:commentRangeEnd w:id=\"0\"/><w:r><w:commentReference w:id=\"0\"/></w:r>{}</w:p>",
        run("Сумма "),
        run("37,5 рубля"),
        run(" проверена.")
    );
    let body = [
        heading(1, title),
        noted,
        picture.to_owned(),
        table(&[["Показатель", "Значение"], ["Количество", "3"], ["Цена", "12,5"]]),
        "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>".to_owned(),
        heading(2, &run("Подробности")),
        commented,
        "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>Первый пункт</w:t></w:r></w:p>".to_owned(),
        "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>Второй пункт</w:t></w:r></w:p>".to_owned(),
    ];
    let mut archive = document(Language::Russian, &body.concat());
    let main = "word/document.xml";
    let kind = |name: &str| format!("{OFFICE}.wordprocessingml.{name}+xml");
    archive.add(
        "word/footnotes.xml",
        &kind("footnotes"),
        &format!(
            "<w:footnotes {SPACES}><w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>\
             <w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>\
             <w:footnote w:id=\"1\"><w:p><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteRef/></w:r>{}</w:p></w:footnote></w:footnotes>",
            run(" По данным склада.")
        ),
    );
    archive.link(main, "footnotes", "word/footnotes.xml");
    archive.add(
        "word/comments.xml",
        &kind("comments"),
        &format!(
            "<w:comments {SPACES}><w:comment w:id=\"0\" w:author=\"Анна\" w:date=\"2026-07-01T10:00:00Z\" w:initials=\"А\">{}</w:comment></w:comments>",
            paragraph("Сверено с накладной")
        ),
    );
    archive.link(main, "comments", "word/comments.xml");
    archive.add_bytes(
        "word/media/image1.png",
        "image/png",
        crate::PICTURE.to_vec(),
    );
    let id = archive.link(main, "image", "word/media/image1.png");
    archive.change(main, "PICTURE", &id);
    archive.into_bytes()
}

/// Формула OMML, правки двух авторов и незнакомое расширение в том же абзаце.
pub fn w02() -> Vec<u8> {
    let math = "<m:oMath><m:f><m:num><m:sSub><m:e><m:r><m:t>a</m:t></m:r></m:e><m:sub><m:r><m:t>1</m:t></m:r></m:sub></m:sSub></m:num>\
        <m:den><m:r><m:t>b+c</m:t></m:r></m:den></m:f></m:oMath>";
    let body = [
        heading(1, &run("Формула и правки")),
        format!(
            "<w:p>{}{math}{}</w:p>",
            run("Доля равна "),
            run(" в каждом месяце.")
        ),
        format!(
            "<w:p x:note=\"1\">{}<w:del w:id=\"10\" w:author=\"Анна\" w:date=\"2026-07-01T10:00:00Z\"><w:r><w:delText xml:space=\"preserve\">старый </w:delText></w:r></w:del>\
             <w:ins w:id=\"11\" w:author=\"Борис\" w:date=\"2026-07-02T10:00:00Z\"><w:r><w:t xml:space=\"preserve\">новый </w:t></w:r></w:ins>\
             {}<x:mark x:value=\"сохранить\"/></w:p>",
            run("Берём "),
            run("расчёт.")
        ),
    ];
    document(Language::Russian, &body.concat()).into_bytes()
}

/// Формулы в том виде, в каком их записывает Word: дробь с индексом, рамка,
/// матрица, сумма с пределами и система уравнений.
pub fn equations() -> Vec<u8> {
    const FONT: &str = "<w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/>";
    let run = |text: &str| format!("<m:r><w:rPr>{FONT}</w:rPr><m:t>{text}</m:t></m:r>");
    let control = format!("<m:ctrlPr><w:rPr>{FONT}<w:i/></w:rPr></m:ctrlPr>");
    let part = |name: &str, inner: &str| format!("<m:{name}>{inner}</m:{name}>");
    let with = |name: &str, own: &str, parts: &str| {
        format!("<m:{name}><m:{name}Pr>{own}{control}</m:{name}Pr>{parts}</m:{name}>")
    };
    let index = |base: &str, sub: &str| {
        with(
            "sSub",
            "",
            &(part("e", &run(base)) + &part("sub", &run(sub))),
        )
    };
    let fraction = with(
        "f",
        "",
        &(part("num", &index("a", "1")) + &part("den", &run("b+c"))),
    );
    let frame = with("borderBox", "", &part("e", &run("E=mc")));
    let row = |cells: [&str; 2]| part("mr", &cells.map(|cell| part("e", &run(cell))).concat());
    let columns = "<m:mcs><m:mc><m:mcPr><m:count m:val=\"2\"/><m:mcJc m:val=\"center\"/></m:mcPr></m:mc></m:mcs>";
    let matrix = with("m", columns, &(row(["1", "0"]) + &row(["0", "1"])));
    let matrix = with("d", "", &part("e", &matrix));
    let limits = part("sub", &run("i=1")) + &part("sup", &run("n"));
    let sum = with(
        "nary",
        "<m:chr m:val=\"∑\"/><m:limLoc m:val=\"undOvr\"/>",
        &(limits + &part("e", &index("a", "i"))),
    );
    let lines = part("e", &run("x+y&amp;=3")) + &part("e", &run("x-y&amp;=1"));
    let system = with(
        "d",
        "<m:begChr m:val=\"{\"/><m:endChr m:val=\"\"/>",
        &part("e", &with("eqArr", "", &lines)),
    );
    let math = |inner: &str| part("oMath", inner);
    let alone = |inner: &str| format!("<w:p>{}</w:p>", part("oMathPara", &math(inner)));
    let body = [
        heading(1, &self::run("Формулы")),
        format!(
            "<w:p>{}{}{}{}</w:p>",
            self::run("Доля "),
            math(&fraction),
            self::run(", энергия "),
            math(&frame)
        ),
        alone(&matrix),
        alone(&sum),
        alone(&system),
    ];
    document(Language::Russian, &body.concat()).into_bytes()
}

/// Документ с макропроектом и внешними ссылками. Вместо проекта заглушка:
/// проверяется сохранность и отсутствие запуска.
pub fn a01() -> Vec<u8> {
    let body = [
        heading(1, &run("Документ с макросом")),
        format!("<w:p><w:hyperlink r:id=\"LINK\">{}</w:hyperlink></w:p>", run("Внешняя ссылка")),
        "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> INCLUDETEXT \"http://example.invalid/part.docx\" </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>Прежний текст</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>".to_owned(),
    ];
    let mut archive = document(Language::Russian, &body.concat());
    let main = "word/document.xml";
    let id = archive.link_outside(main, "hyperlink", "http://example.invalid/report");
    archive.change(main, "LINK", &id);
    archive.change(
        "[Content_Types].xml",
        &format!("{OFFICE}.wordprocessingml.document.main+xml"),
        "application/vnd.ms-word.document.macroEnabled.main+xml",
    );
    let project = b"RustOffice sample: not a real VBA project".to_vec();
    archive.add_bytes(
        "word/vbaProject.bin",
        "application/vnd.ms-office.vbaProject",
        project,
    );
    archive.link_project(main, "word/vbaProject.bin");
    archive.into_bytes()
}

/// Сплошной текст: заголовок и одиннадцать абзацев занимают страницу.
pub fn load(language: Language, pages: usize) -> Vec<u8> {
    let mut prose = Prose::new();
    let mut body = String::new();
    for page in 1..=pages {
        body.push_str(&heading(2, &run(&format!("Раздел {page}"))));
        for _ in 0..11 {
            body.push_str(&paragraph(&format!("{}.", prose.words(32))));
        }
    }
    document(language, &body).into_bytes()
}
