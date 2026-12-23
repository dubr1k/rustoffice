//! Цикл «открыть, исправить, записать, прочитать снова» для презентаций.

use std::collections::BTreeMap;

use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::Package;
use ro_pptx::PptxFile;
use ro_slides::{
    Align, Anchor, Bullet, Caret, Count, Digits, Frame, Part, Placeholder, Presentation, Selection,
    Shape, ShapeId, ShapeKind, Slide, SlideId, SlidesSession, Spacing, TabKind, TabStop, Tabs,
    TextPlace, TextSpan,
};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const KIND: &str = "application/vnd.openxmlformats-officedocument";
const SPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const GROUP: &str =
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>";

/// Заголовок с двумя участками, поле номера и перевод строки.
const TITLE: &str = "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Заголовок 1\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr/>\
    <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"ru-RU\" b=\"1\"><a:effectLst/><a:hlinkClick r:id=\"rId9\"/></a:rPr><a:t>Итоги </a:t></a:r>\
    <a:r><a:rPr lang=\"ru-RU\" dirty=\"0\"/><a:t>июня</a:t></a:r><a:endParaRPr lang=\"ru-RU\"/></a:p></p:txBody></p:sp>";
const CONTENT: &str = "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Текст 2\"/><p:cNvSpPr/><p:nvPr><p:ph idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/>\
    <p:txBody><a:bodyPr><a:normAutofit fontScale=\"85000\" lnSpcReduction=\"10000\"/></a:bodyPr><a:lstStyle/><a:p><a:pPr><a:lnSpc><a:spcPts val=\"3000\"/></a:lnSpc></a:pPr><a:r><a:t>Выручка</a:t></a:r><a:br/><a:r><a:t>выросла</a:t></a:r></a:p>\
    <a:p><a:pPr lvl=\"1\"><a:buNone/></a:pPr><a:r><a:t>Слайд </a:t></a:r><a:fld id=\"{0}\" type=\"slidenum\"><a:rPr/><a:t>2</a:t></a:fld></a:p></p:txBody></p:sp>";
const CHART_FRAME: &str = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"4\" name=\"Диаграмма 3\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
    <p:xfrm><a:off x=\"100\" y=\"200\"/><a:ext cx=\"3000\" cy=\"4000\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
    <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"rId3\"/></a:graphicData></a:graphic></p:graphicFrame>";
const TIMING: &str = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst><p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst>\
    <p:par><p:cTn id=\"3\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:childTnLst><p:par><p:cTn id=\"4\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>\
    <p:par><p:cTn id=\"5\" presetID=\"2\" presetClass=\"entr\" presetSubtype=\"4\" fill=\"hold\" nodeType=\"clickEffect\"><p:stCondLst><p:cond delay=\"250\"/></p:stCondLst><p:childTnLst>\
    <p:set><p:cBhvr><p:cTn id=\"6\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"3\"><p:txEl><p:pRg st=\"0\" end=\"0\"/></p:txEl></p:spTgt></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"visible\"/></p:to></p:set>\
    <p:anim calcmode=\"lin\" valueType=\"num\"><p:cBhvr additive=\"base\"><p:cTn id=\"7\" dur=\"500\" fill=\"hold\"/><p:tgtEl><p:spTgt spid=\"3\"><p:txEl><p:pRg st=\"0\" end=\"0\"/></p:txEl></p:spTgt></p:tgtEl><p:attrNameLst><p:attrName>ppt_y</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm=\"0\"><p:val><p:strVal val=\"1+#ppt_h/2\"/></p:val></p:tav><p:tav tm=\"100000\"><p:val><p:strVal val=\"#ppt_y\"/></p:val></p:tav></p:tavLst></p:anim>\
    </p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
const CHART: &str = "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart><c:plotArea><c:barChart><c:barDir val=\"col\"/><c:ser><c:idx val=\"0\"/>\
    <c:cat><c:strRef><c:f>Лист1!$A$2:$A$3</c:f><c:strCache><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>Май</c:v></c:pt><c:pt idx=\"1\"><c:v>Июнь</c:v></c:pt></c:strCache></c:strRef></c:cat>\
    <c:val><c:numRef><c:f>Лист1!$B$2:$B$3</c:f><c:numCache><c:ptCount val=\"2\"/><c:pt idx=\"0\"><c:v>10</c:v></c:pt><c:pt idx=\"1\"><c:v>50</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>";
const MASTER: &str = "<p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill></p:bgPr></p:bg><p:spTree>GROUP\
    <p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"Полоса\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"12192000\" cy=\"90000\"/></a:xfrm>\
    <a:prstGeom prst=\"rect\"/><a:solidFill><a:schemeClr val=\"accent1\"><a:lumMod val=\"50000\"/></a:schemeClr></a:solidFill></p:spPr></p:sp>\
    <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"T\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"838200\" y=\"365125\"/><a:ext cx=\"10515600\" cy=\"1325563\"/></a:xfrm></p:spPr>\
    <p:txBody><a:bodyPr anchor=\"ctr\" lIns=\"0\"/><a:lstStyle/><a:p/></p:txBody></p:sp>\
    <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"B\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"1\" y=\"2\"/><a:ext cx=\"3\" cy=\"4\"/></a:xfrm></p:spPr>\
    <p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp></p:spTree></p:cSld><p:clrMap bg1=\"dk2\" tx1=\"lt1\"/>\
    <p:txStyles><p:titleStyle><a:lvl1pPr algn=\"ctr\"><a:defRPr sz=\"4400\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mj-lt\"/></a:defRPr></a:lvl1pPr></p:titleStyle>\
    <p:bodyStyle><a:lvl1pPr marL=\"228600\" indent=\"-228600\"><a:lnSpc><a:spcPct val=\"90000\"/></a:lnSpc><a:spcBef><a:spcPts val=\"1000\"/></a:spcBef><a:buChar char=\"–\"/><a:defRPr sz=\"2800\"/></a:lvl1pPr><a:lvl2pPr><a:buAutoNum type=\"arabicParenR\"/><a:defRPr sz=\"2400\"/></a:lvl2pPr></p:bodyStyle></p:txStyles>";
const LAYOUT: &str = "<p:cSld name=\"Заголовок и объект\"><p:spTree>GROUP\
    <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"T\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr i=\"1\"/></a:lvl1pPr></a:lstStyle><a:p/></p:txBody></p:sp>\
    <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"O\"/><p:cNvSpPr/><p:nvPr><p:ph idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"10\" y=\"20\"/><a:ext cx=\"30\" cy=\"40\"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp></p:spTree></p:cSld>";
const THEME: &str = "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:themeElements><a:clrScheme name=\"x\"><a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1>\
    <a:lt1><a:srgbClr val=\"FFFFFF\"/></a:lt1><a:dk2><a:srgbClr val=\"102030\"/></a:dk2><a:lt2><a:srgbClr val=\"EEEEEE\"/></a:lt2><a:accent1><a:srgbClr val=\"0000FF\"/></a:accent1></a:clrScheme>\
    <a:fontScheme name=\"x\"><a:majorFont><a:latin typeface=\"Cambria\"/></a:majorFont><a:minorFont><a:latin typeface=\"Calibri\"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>";

fn relations(items: &[(&str, &str)]) -> String {
    let items: String = items
        .iter()
        .enumerate()
        .map(|(index, (kind, target))| {
            let id = index + 1;
            format!("<Relationship Id=\"rId{id}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>")
        })
        .collect();
    format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{items}</Relationships>"
    )
}

fn slide(shapes: &str, tail: &str) -> String {
    format!("<p:sld {SPACES}><p:cSld><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld>{tail}</p:sld>")
}

/// P01: три слайда с общим образцом, заметками, диаграммой и анимацией.
/// Порядок показа не совпадает с номерами частей.
fn deck() -> Vec<u8> {
    let types = [
        ("presentation", "presentationml.presentation.main"),
        ("slideMasters/m", "presentationml.slideMaster"),
        ("slideLayouts/l", "presentationml.slideLayout"),
        ("slides/slide1", "presentationml.slide"),
        ("slides/slide2", "presentationml.slide"),
        ("slides/slide3", "presentationml.slide"),
        ("notesSlides/n", "presentationml.notesSlide"),
        ("charts/c", "drawingml.chart"),
        ("theme/t", "theme"),
    ];
    let types: String = types
        .iter()
        .map(|(name, kind)| {
            format!("<Override PartName=\"/ppt/{name}.xml\" ContentType=\"{KIND}.{kind}+xml\"/>")
        })
        .collect();
    let own = |name: &str, body: &str| {
        format!(
            "<p:{name} {SPACES}>{}</p:{name}>",
            body.replace("GROUP", GROUP)
        )
    };
    let parts = vec![
        (
            "[Content_Types].xml",
            format!(
                "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{types}</Types>"
            ),
        ),
        (
            "_rels/.rels",
            relations(&[("officeDocument", "ppt/presentation.xml")]),
        ),
        (
            "ppt/presentation.xml",
            own(
                "presentation",
                "<p:sldIdLst><p:sldId id=\"256\" r:id=\"rId3\"/><p:sldId id=\"300\" r:id=\"rId2\"/><p:sldId id=\"257\" r:id=\"rId4\"/></p:sldIdLst><p:sldSz cx=\"9144000\" cy=\"6858000\"/>",
            ),
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            relations(&[
                ("slideMaster", "slideMasters/m.xml"),
                ("slide", "slides/slide1.xml"),
                ("slide", "slides/slide2.xml"),
                ("slide", "slides/slide3.xml"),
            ]),
        ),
        ("ppt/slideMasters/m.xml", own("sldMaster", MASTER)),
        (
            "ppt/slideMasters/_rels/m.xml.rels",
            relations(&[
                ("theme", "../theme/t.xml"),
                ("slideLayout", "../slideLayouts/l.xml"),
            ]),
        ),
        ("ppt/slideLayouts/l.xml", own("sldLayout", LAYOUT)),
        (
            "ppt/slideLayouts/_rels/l.xml.rels",
            relations(&[("slideMaster", "../slideMasters/m.xml")]),
        ),
        (
            "ppt/slides/slide1.xml",
            slide(&format!("{TITLE}{CONTENT}{CHART_FRAME}"), TIMING),
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            relations(&[
                ("slideLayout", "../slideLayouts/l.xml"),
                ("notesSlide", "../notesSlides/n.xml"),
                ("chart", "../charts/c.xml"),
            ]),
        ),
        ("ppt/slides/slide2.xml", slide(TITLE, "")),
        (
            "ppt/slides/_rels/slide2.xml.rels",
            relations(&[("slideLayout", "../slideLayouts/l.xml")]),
        ),
        (
            "ppt/slides/slide3.xml",
            slide("", "").replacen("<p:sld ", "<p:sld show=\"0\" ", 1),
        ),
        (
            "ppt/slides/_rels/slide3.xml.rels",
            relations(&[("slideLayout", "../slideLayouts/l.xml")]),
        ),
        (
            "ppt/notesSlides/n.xml",
            own(
                "notes",
                "<p:cSld><p:spTree>GROUP<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"N\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Сказать о планах</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld>",
            ),
        ),
        ("ppt/charts/c.xml", CHART.to_owned()),
        ("ppt/theme/t.xml", THEME.to_owned()),
    ];
    let parts = parts
        .into_iter()
        .map(|(name, body)| (name.to_owned(), body.into_bytes()));
    Package::from_parts(parts, Limits::default())
        .unwrap()
        .to_bytes()
        .unwrap()
}

fn open(bytes: &[u8]) -> (PptxFile, Presentation) {
    PptxFile::open(bytes, Limits::default()).unwrap()
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let package = Package::open(bytes, Limits::default()).unwrap();
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    names
        .into_iter()
        .map(|name| (name.clone(), package.part(&name).unwrap().to_vec()))
        .collect()
}

/// Имена частей, содержимое которых отличается.
fn changed(before: &[u8], after: &[u8]) -> Vec<String> {
    let (before, after) = (parts(before), parts(after));
    assert!(before.keys().eq(after.keys()));
    before
        .into_iter()
        .filter(|(name, body)| after[name] != *body)
        .map(|(name, _)| name)
        .collect()
}

fn part(bytes: &[u8], name: &str) -> String {
    String::from_utf8(parts(bytes)[name].clone()).unwrap()
}

const SECOND: SlideId = SlideId(300);
const TITLE_ID: ShapeId = ShapeId(2);
const CONTENT_ID: ShapeId = ShapeId(3);

fn second(presentation: &Presentation) -> &Slide {
    presentation.slide(SECOND).unwrap()
}

#[test]
fn reads_inherited_properties() {
    let (_, deck) = open(&deck());
    assert_eq!(deck.width, 9_144_000);
    let ids: Vec<u32> = deck.slides.iter().map(|slide| slide.id.0).collect();
    assert_eq!(ids, [256, 300, 257]);
    let slide = second(&deck);
    assert_eq!(slide.title(), "Итоги июня");
    assert_eq!(slide.notes, "Сказать о планах");
    assert_eq!(deck.layout_name(slide), "Заголовок и объект");
    assert_eq!(slide.animation_steps(), 1);
    let effect = &slide.effects[0];
    assert_eq!(
        (effect.shape, effect.part),
        (ShapeId(3), Part::Paragraphs(0, 0))
    );
    assert_eq!((effect.preset, effect.variant, effect.delay), (2, 4, 250));
    assert_eq!((effect.actions.len(), effect.length()), (2, Some(500)));
    assert!(effect.reveals());
    // Карта цветов образца переназначает `bg1` на `dk2`.
    let theme = &*deck.theme(slide);
    let background = deck.background(slide).unwrap();
    assert_eq!(background.tone(theme), [0x10, 0x20, 0x30]);
    let backdrop: Vec<&Shape> = deck.backdrop(slide).collect();
    assert_eq!(backdrop.len(), 1);
    let fill = backdrop[0].look.fill.color().unwrap();
    assert_eq!(fill.opaque(theme), [0, 0, 128]);
    assert!(deck.slides[2].hidden);

    let title = slide.shape(TITLE_ID).unwrap();
    assert_eq!(title.placeholder(), Some(Placeholder::Title));
    assert_eq!(
        (title.frame.x, title.frame.width, title.own.frame),
        (838_200, 10_515_600, false)
    );
    assert_eq!(
        (title.anchor, title.insets[0], title.insets[1]),
        (Anchor::Middle, 0, 45_720)
    );
    let level = &title.levels[0];
    assert_eq!(
        (level.align, level.style.centipoints),
        (Align::Center, Some(4400))
    );
    assert_eq!(level.style.italic, Some(true));
    let color = level.style.color.as_ref().unwrap();
    assert_eq!(color.opaque(theme), [255; 3]);
    let font = level.style.font.as_deref().unwrap();
    assert_eq!((font, theme.font(font)), ("+mj-lt", Some("Cambria")));

    let content = slide.shape(CONTENT_ID).unwrap();
    assert_eq!((content.frame.x, content.frame.height), (10, 40));
    assert_eq!(content.levels[0].bullet, Some(Bullet::Text("–".into())));
    assert_eq!(content.levels[1].bullet, Some(Bullet::Number("%)".into())));
    assert_eq!(content.shrink, (15_000, 10_000));
    let spacing = (content.levels[0].line, content.levels[0].before);
    assert_eq!(
        spacing,
        (Some(Spacing::Percent(90_000)), Some(Spacing::Exact(1000)))
    );
    let text = content.text.as_ref().unwrap();
    assert_eq!(text[0].line, Some(Spacing::Exact(3000)));
    assert_eq!((text[1].level, &text[1].bullet), (1, &Some(None)));
    assert!(text[1].runs[1].locked);
    assert_eq!(content.plain_text(), "Выручка\nвыросла\nСлайд 2");

    let chart = slide.shape(ShapeId(4)).unwrap();
    assert_eq!(chart.kind, ShapeKind::Chart);
    let values = &chart.chart.as_ref().unwrap().series[0].values.points;
    assert_eq!(values.len(), 2);
}

#[test]
fn untouched_presentation_is_saved_byte_for_byte() {
    let bytes = deck();
    let (file, deck) = open(&bytes);
    assert!(changed(&bytes, &file.write(&deck).unwrap()).is_empty());
}

#[test]
fn title_edit_changes_one_text_node() {
    let bytes = deck();
    let (file, deck) = open(&bytes);
    let mut session = SlidesSession::new(deck);
    let at = "Итоги ".len();
    let edit =
        session
            .model()
            .replace_text((SECOND, TITLE_ID), 0, at..at + "июня".len(), "июля & года");
    session.commit(edit.unwrap()).unwrap();
    let saved = file.write(session.model()).unwrap();
    assert_eq!(changed(&bytes, &saved), ["ppt/slides/slide1.xml"]);
    let expected = part(&bytes, "ppt/slides/slide1.xml").replace("июня", "июля &amp; года");
    assert_eq!(part(&saved, "ppt/slides/slide1.xml"), expected);
    let (_, reopened) = open(&saved);
    assert_eq!(second(&reopened).title(), "Итоги июля & года");
    assert_eq!(second(&reopened).notes, "Сказать о планах");

    assert!(session.undo());
    assert!(changed(&bytes, &file.write(session.model()).unwrap()).is_empty());
}

#[test]
fn inherited_frame_becomes_own() {
    let bytes = deck();
    let (file, deck) = open(&bytes);
    let mut session = SlidesSession::new(deck);
    for shape in [TITLE_ID, ShapeId(4)] {
        let edit = session
            .model()
            .move_shape(SECOND, shape, 12_700, -100)
            .unwrap();
        session.commit(edit).unwrap();
    }
    let saved = file.write(session.model()).unwrap();
    let xml = part(&saved, "ppt/slides/slide1.xml");
    assert!(xml.contains("<p:spPr><a:xfrm><a:off x=\"850900\" y=\"365025\"/><a:ext cx=\"10515600\" cy=\"1325563\"/></a:xfrm></p:spPr>"));
    assert!(xml.contains("<p:xfrm><a:off x=\"12800\" y=\"100\"/>"));
    let (_, reopened) = open(&saved);
    let title = second(&reopened).shape(TITLE_ID).unwrap();
    assert!(title.own.frame);
    // Остальные слайды по-прежнему следуют образцу.
    assert!(!reopened.slides[0].shapes[0].own.frame);
}

#[test]
fn formatting_keeps_unknown_properties_and_schema_order() {
    let bytes = deck();
    let (file, deck) = open(&bytes);
    let mut session = SlidesSession::new(deck);
    let edit = session.model().restyle(
        (SECOND, TITLE_ID),
        &TextSpan::within(0, 0.."Ито".len()),
        |style| {
            style.bold = None;
            style.centipoints = Some(3200);
            style.color = Some([192, 0, 0].into());
            style.font = Some("Arial".into());
        },
    );
    session.commit(edit.unwrap()).unwrap();
    let saved = file.write(session.model()).unwrap();
    let xml = part(&saved, "ppt/slides/slide1.xml");
    assert!(xml.contains("<a:rPr lang=\"ru-RU\" sz=\"3200\"><a:solidFill><a:srgbClr val=\"C00000\"/></a:solidFill><a:effectLst/><a:latin typeface=\"Arial\"/><a:hlinkClick r:id=\"rId9\"/></a:rPr><a:t>Ито</a:t>"), "{xml}");
    assert!(
        xml.contains("b=\"1\"><a:effectLst/><a:hlinkClick r:id=\"rId9\"/></a:rPr><a:t>ги </a:t>")
    );
}

#[test]
fn tab_stops_and_numbers_are_written_and_read() {
    let (file, deck) = open(&deck());
    let place = TextPlace::new(SECOND, CONTENT_ID);
    let mut session = SlidesSession::new(deck);
    let stop = |at, kind| TabStop { at, kind };
    let tabs = Tabs {
        step: Some(457_200),
        stops: Some(vec![
            stop(914_400, TabKind::Start),
            stop(2_743_200, TabKind::Decimal),
        ]),
    };
    let count = Count {
        digits: Digits::SmallRoman,
        start: 5,
        ..Count::from("%.")
    };
    let first = TextSpan::caret(Caret::new(0, 0));
    let edit = session.model().reshape(place, &first, |line| {
        line.tabs = tabs.clone();
        line.bullet = Some(Some(Bullet::Number(count.clone())));
    });
    session.commit(edit.unwrap()).unwrap();
    let saved = file.write(session.model()).unwrap();
    let xml = part(&saved, "ppt/slides/slide1.xml");
    assert!(xml.contains("defTabSz=\"457200\""), "{xml}");
    assert!(
        xml.contains("<a:tab pos=\"914400\" algn=\"l\"/><a:tab pos=\"2743200\" algn=\"dec\"/>")
    );
    let (_, again) = open(&saved);
    let text = second(&again).shape(CONTENT_ID).unwrap().text.as_ref();
    let line = &text.unwrap()[0];
    assert_eq!(line.tabs, tabs);
    assert_eq!(line.bullet, Some(Some(Bullet::Number(count))));
}

#[test]
fn paragraphs_split_join_and_hide() {
    let bytes = deck();
    let (file, deck) = open(&bytes);
    let mut session = SlidesSession::new(deck);
    let edit = session
        .model()
        .replace_text((SECOND, CONTENT_ID), 1, 0..0, "Первая\nВторая\n");
    session.commit(edit.unwrap()).unwrap();
    let hide = session.model().set_hidden(SECOND, true);
    session.commit(hide).unwrap();
    let saved = file.write(session.model()).unwrap();
    let (again, reopened) = open(&saved);
    assert!(second(&reopened).hidden);
    let content = second(&reopened).shape(CONTENT_ID).unwrap();
    assert_eq!(
        content.plain_text(),
        "Выручка\nвыросла\nПервая\nВторая\nСлайд 2"
    );
    let text = content.text.as_ref().unwrap();
    assert!(text[1..].iter().all(|paragraph| paragraph.level == 1));

    let mut session = SlidesSession::new(reopened);
    let selection = Selection {
        text: Some(TextSpan::caret(Caret::new(3, 0))),
        ..Selection::shape(SECOND, CONTENT_ID)
    };
    let edit = session.model().delete_backward(&selection).unwrap();
    session.commit(edit).unwrap();
    let (_, joined) = open(&again.write(session.model()).unwrap());
    let content = second(&joined).shape(CONTENT_ID).unwrap();
    assert_eq!(
        content.plain_text(),
        "Выручка\nвыросла\nПервая\nВтораяСлайд 2"
    );
}

#[test]
fn blank_presentation_is_editable_in_both_languages() {
    for (language, name) in [
        (Language::Russian, "Титульный слайд"),
        (Language::English, "Title Slide"),
    ] {
        let (file, deck) = PptxFile::blank(language).unwrap();
        assert_eq!(
            (deck.slides.len(), deck.layout_name(&deck.slides[0])),
            (2, name)
        );
        let mut session = SlidesSession::new(deck);
        let first = session.model().slides[0].id;
        let edit = session.model().set_title(first, "Отчёт").unwrap();
        session.commit(edit).unwrap();
        let edit = session
            .model()
            .set_text((first, CONTENT_ID), "Июнь\n2026")
            .unwrap();
        session.commit(edit).unwrap();
        let (_, reopened) = open(&file.write(session.model()).unwrap());
        assert_eq!(reopened.slides[0].title(), "Отчёт");
        assert_eq!(reopened.slides[0].shapes[1].plain_text(), "Июнь\n2026");
    }
}

#[test]
fn random_edits_survive_saving() {
    let mut state = 0x2026_1219_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    let words = [
        "слово",
        " ",
        "a b",
        "\n",
        "\tтаб",
        "é",
        "<&>\"",
        "\n\n",
        "",
        "\u{B}",
    ];
    let bytes = deck();
    for _ in 0..60 {
        let (file, deck) = open(&bytes);
        let mut session = SlidesSession::new(deck);
        for _ in 0..12 {
            let shape = [TITLE_ID, CONTENT_ID][random(2)];
            let model = session.model();
            let text = model.shape(SECOND, shape).unwrap().text.clone().unwrap();
            let at = random(text.len());
            let line = text[at].text();
            let mut edges: Vec<usize> = line.char_indices().map(|(at, _)| at).collect();
            edges.push(line.len());
            let (a, b) = (edges[random(edges.len())], edges[random(edges.len())]);
            let range = a.min(b)..a.max(b);
            let edit = match random(6) {
                0 => {
                    let caret = Caret::new(at, range.start);
                    model.delete_backward(&Selection {
                        text: Some(TextSpan::caret(caret)),
                        ..Selection::shape(SECOND, shape)
                    })
                }
                1 => model.restyle((SECOND, shape), &TextSpan::within(at, range), |style| {
                    style.italic = Some(true);
                    style.color = Some([1, 2, 3].into());
                }),
                2 => model.set_frame(
                    SECOND,
                    shape,
                    Frame {
                        x: random(99) as i64,
                        y: 5,
                        width: 7,
                        height: 9,
                        rotation: random(2) as i64 * 60_000,
                        flips: (random(2) == 0, false),
                    },
                ),
                _ => model.replace_text((SECOND, shape), at, range, words[random(words.len())]),
            };
            // Правка внутри поля отклоняется, документ остаётся прежним.
            if let Ok(edit) = edit {
                session.commit(edit).unwrap();
            }
            file.write(session.model()).unwrap();
        }
        while session.undo() {}
        assert!(changed(&bytes, &file.write(session.model()).unwrap()).is_empty());
    }
}
