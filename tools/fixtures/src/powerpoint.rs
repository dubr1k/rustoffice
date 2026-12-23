//! Презентации PowerPoint.

use ro_documents::DocumentKind;
use ro_i18n::Language;

use crate::archive::{Archive, OFFICE};
use crate::excel::chart_data;

const SPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const GROUP: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
     <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";
const COLORS: &str = "bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" \
     accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"";

/// Заполнитель макета с текстом. Каждая строка — отдельный абзац.
fn holder(id: u32, name: &str, place: &str, text: &str) -> String {
    let lines: String = text
        .lines()
        .map(|line| format!("<a:p><a:r><a:rPr lang=\"ru-RU\"/><a:t>{line}</a:t></a:r></a:p>"))
        .collect();
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {place}/></p:nvPr></p:nvSpPr>\
         <p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{lines}</p:txBody></p:sp>"
    )
}

fn slide(shapes: &str, tail: &str) -> String {
    format!(
        "<p:sld {SPACES}><p:cSld><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{tail}</p:sld>"
    )
}

/// Образец заметок и сами заметки слайда.
fn add_notes(archive: &mut Archive, slide: &str, text: &str) {
    let master = "ppt/notesMasters/notesMaster1.xml";
    let kind = |name: &str| format!("{OFFICE}.presentationml.{name}+xml");
    archive.add(
        master,
        &kind("notesMaster"),
        &format!(
            "<p:notesMaster {SPACES}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg><p:spTree>{GROUP}</p:spTree></p:cSld><p:clrMap {COLORS}/></p:notesMaster>"
        ),
    );
    archive.copy(
        "ppt/theme/theme1.xml",
        "ppt/theme/theme2.xml",
        &format!("{OFFICE}.theme+xml"),
    );
    archive.link(master, "theme", "ppt/theme/theme2.xml");
    let id = archive.link("ppt/presentation.xml", "notesMaster", master);
    archive.change(
        "ppt/presentation.xml",
        "</p:sldMasterIdLst>",
        &format!("</p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id=\"{id}\"/></p:notesMasterIdLst>"),
    );
    let notes = "ppt/notesSlides/notesSlide1.xml";
    let body = holder(2, "Заметки 1", "type=\"body\" idx=\"1\"", text);
    archive.add(
        notes,
        &kind("notesSlide"),
        &format!(
            "<p:notes {SPACES}><p:cSld><p:spTree>{GROUP}{body}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
        ),
    );
    archive.link(notes, "notesMaster", master);
    archive.link(notes, "slide", slide);
    archive.link(slide, "notesSlide", notes);
}

/// Титульный слайд с итогом, второй слайд с пунктами и заметками.
pub fn report(language: Language) -> Vec<u8> {
    let pick = |russian, english| language.pick(russian, english);
    let mut archive = Archive::new(DocumentKind::Slides, language);
    let title = holder(
        2,
        pick("Заголовок 1", "Title 1"),
        "type=\"ctrTitle\"",
        pick("Итог месяца: 37,5", "Monthly total: 37.5"),
    );
    let subtitle = holder(
        3,
        pick("Подзаголовок 2", "Subtitle 2"),
        "type=\"subTitle\" idx=\"1\"",
        pick("Март 2026", "March 2026"),
    );
    archive.replace(
        "ppt/slides/slide1.xml",
        &slide(&format!("{title}{subtitle}"), ""),
    );
    let title = holder(
        2,
        pick("Заголовок 1", "Title 1"),
        "type=\"title\"",
        pick("Что сделано", "What was done"),
    );
    let list = holder(
        3,
        pick("Текст 2", "Content 2"),
        "idx=\"1\"",
        pick(
            "Накладные собраны\nОтчёт сверен",
            "Invoices are collected\nThe report is checked",
        ),
    );
    let second = "ppt/slides/slide2.xml";
    archive.replace(second, &slide(&format!("{title}{list}"), ""));
    add_notes(
        &mut archive,
        second,
        pick("Напомнить о сроках", "Mention the deadlines"),
    );
    archive.into_bytes()
}

/// Три слайда с общим образцом, заметками, диаграммой и анимацией.
pub fn p01() -> Vec<u8> {
    let mut archive = Archive::new(DocumentKind::Slides, Language::Russian);
    let shapes = [
        holder(2, "Заголовок 1", "type=\"ctrTitle\"", "Отчёт за июнь"),
        holder(
            3,
            "Подзаголовок 2",
            "type=\"subTitle\" idx=\"1\"",
            "Отдел снабжения",
        ),
    ];
    archive.replace("ppt/slides/slide1.xml", &slide(&shapes.concat(), ""));
    let frame = format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"4\" name=\"Диаграмма 3\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
         <p:xfrm><a:off x=\"838200\" y=\"1825625\"/><a:ext cx=\"10515600\" cy=\"4351338\"/></p:xfrm><a:graphic><a:graphicData uri=\"{CHART}\">\
         <c:chart xmlns:c=\"{CHART}\" r:id=\"CHARTID\"/></a:graphicData></a:graphic></p:graphicFrame>"
    );
    // Диаграмма появляется по щелчку.
    let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst>\
        <p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst><p:par><p:cTn id=\"3\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:childTnLst>\
        <p:par><p:cTn id=\"4\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst><p:par><p:cTn id=\"5\" presetID=\"1\" presetClass=\"entr\" presetSubtype=\"0\" fill=\"hold\" nodeType=\"clickEffect\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>\
        <p:set><p:cBhvr><p:cTn id=\"6\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"visible\"/></p:to></p:set>\
        </p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn><p:prevCondLst><p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq>\
        </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
    let title = holder(2, "Заголовок 1", "type=\"title\"", "Выручка по месяцам");
    let second = "ppt/slides/slide2.xml";
    archive.replace(second, &slide(&format!("{title}{frame}"), timing));
    add_chart(&mut archive, second);
    add_notes(&mut archive, second, "Рассказать о росте в июне");

    let third = "ppt/slides/slide3.xml";
    let shapes = [
        holder(2, "Заголовок 1", "type=\"title\"", "Следующие шаги"),
        holder(
            3,
            "Текст 2",
            "idx=\"1\"",
            "Сверить накладные\nЗакрыть месяц",
        ),
    ];
    let kind = format!("{OFFICE}.presentationml.slide+xml");
    archive.add(third, &kind, &slide(&shapes.concat(), ""));
    archive.link(third, "slideLayout", "ppt/slideLayouts/slideLayout2.xml");
    let id = archive.link("ppt/presentation.xml", "slide", third);
    archive.change(
        "ppt/presentation.xml",
        "</p:sldIdLst>",
        &format!("<p:sldId id=\"258\" r:id=\"{id}\"/></p:sldIdLst>"),
    );
    archive.into_bytes()
}

fn add_chart(archive: &mut Archive, slide: &str) {
    let part = "ppt/charts/chart1.xml";
    let body = format!(
        "<c:chartSpace xmlns:c=\"{CHART}\" {SPACES}><c:chart><c:autoTitleDeleted val=\"1\"/><c:plotArea><c:layout/>\
         <c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/>\
         <c:tx><c:strRef><c:f>Лист1!$B$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Выручка</c:v></c:pt></c:strCache></c:strRef></c:tx>\
         <c:cat><c:strRef><c:f>Лист1!$A$2:$A$3</c:f><c:strCache><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>Май</c:v></c:pt><c:pt idx=\"1\"><c:v>Июнь</c:v></c:pt></c:strCache></c:strRef></c:cat>\
         <c:val><c:numRef><c:f>Лист1!$B$2:$B$3</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>30</c:v></c:pt><c:pt idx=\"1\"><c:v>37.5</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>\
         <c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart>\
         <c:catAx><c:axId val=\"1\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:catAx>\
         <c:valAx><c:axId val=\"2\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:crossAx val=\"1\"/></c:valAx></c:plotArea>\
         <c:plotVisOnly val=\"1\"/></c:chart><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData></c:chartSpace>"
    );
    archive.add(part, &format!("{OFFICE}.drawingml.chart+xml"), &body);
    let data = "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx";
    archive.add_bytes(data, &format!("{OFFICE}.spreadsheetml.sheet"), chart_data());
    archive.link(part, "package", data);
    let id = archive.link(slide, "chart", part);
    archive.change(slide, "CHARTID", &id);
}

/// Один слайд с сеткой подписанных прямоугольников.
pub fn load(language: Language, count: usize) -> Vec<u8> {
    let mut archive = Archive::new(DocumentKind::Slides, language);
    let shapes: String = (0..count)
        .map(|index| {
            let (id, accent) = (index + 2, index % 6 + 1);
            let (x, y) = (300_000 + index % 20 * 580_000, 300_000 + index / 20 * 620_000);
            format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Прямоугольник {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
                 <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"580000\" cy=\"620000\"/></a:xfrm>\
                 <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val=\"accent{accent}\"/></a:solidFill></p:spPr>\
                 <p:txBody><a:bodyPr lIns=\"0\" rIns=\"0\"/><a:lstStyle/><a:p><a:r><a:rPr lang=\"ru-RU\" sz=\"900\"/><a:t>№ {id}</a:t></a:r></a:p></p:txBody></p:sp>"
            )
        })
        .collect();
    archive.replace("ppt/slides/slide1.xml", &slide(&shapes, ""));
    archive.into_bytes()
}
