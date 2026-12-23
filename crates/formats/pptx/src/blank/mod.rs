//! Новая презентация: один образец, привычные макеты и два слайда.

mod layouts;

use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::{Package, ns};

use crate::PptxError;

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const KIND: &str = "application/vnd.openxmlformats-officedocument";

fn root(name: &str, attributes: &str, inner: &str) -> String {
    format!(
        "<p:{name} xmlns:a=\"{}\" xmlns:r=\"{}\" xmlns:p=\"{}\"{attributes}>{inner}</p:{name}>",
        ns::DRAWING,
        ns::REL,
        ns::SLIDE
    )
}

/// Обычный размер слайда: 16:9.
pub(crate) const SIZE: (i64, i64) = (12_192_000, 6_858_000);

pub(crate) fn package(
    language: Language,
    (width, height): (i64, i64),
) -> Result<Package, PptxError> {
    let mut parts = [
        ("[Content_Types].xml", content_types()),
        (
            "_rels/.rels",
            relationships(&[("officeDocument", "ppt/presentation.xml")]),
        ),
        (
            "ppt/presentation.xml",
            root(
                "presentation",
                "",
                &format!(
                    "<p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>\
                     <p:sldIdLst><p:sldId id=\"256\" r:id=\"rId2\"/><p:sldId id=\"257\" r:id=\"rId3\"/></p:sldIdLst>\
                     <p:sldSz cx=\"{width}\" cy=\"{height}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/>"
                ),
            ),
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            relationships(&[
                ("slideMaster", "slideMasters/slideMaster1.xml"),
                ("slide", "slides/slide1.xml"),
                ("slide", "slides/slide2.xml"),
                ("theme", "theme/theme1.xml"),
            ]),
        ),
        ("ppt/slideMasters/slideMaster1.xml", master()),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            master_relationships(),
        ),
        (
            "ppt/slides/slide1.xml",
            slide(
                &(placeholder(
                    2,
                    "Title 1",
                    "type=\"ctrTitle\"",
                    None,
                    language.pick("Название", "Title"),
                    BODY,
                ) + &placeholder(
                    3,
                    "Subtitle 2",
                    "type=\"subTitle\" idx=\"1\"",
                    None,
                    "",
                    BODY,
                )),
            ),
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            relationships(&[("slideLayout", "../slideLayouts/slideLayout1.xml")]),
        ),
        (
            "ppt/slides/slide2.xml",
            slide(
                &(placeholder(
                    2,
                    "Title 1",
                    "type=\"title\"",
                    None,
                    language.pick("Заголовок", "Heading"),
                    BODY,
                ) + &placeholder(
                    3,
                    "Content 2",
                    "idx=\"1\"",
                    None,
                    language.pick("Текст слайда", "Slide text"),
                    BODY,
                )),
            ),
        ),
        (
            "ppt/slides/_rels/slide2.xml.rels",
            relationships(&[("slideLayout", "../slideLayouts/slideLayout2.xml")]),
        ),
        ("ppt/theme/theme1.xml", theme_body()),
    ]
    .map(|(name, body)| (name.to_owned(), body))
    .to_vec();
    for (body, number) in layouts::all(language).zip(1..) {
        let name = format!("ppt/slideLayouts/slideLayout{number}.xml");
        parts.push((name, body));
        parts.push((
            format!("ppt/slideLayouts/_rels/slideLayout{number}.xml.rels"),
            relationships(&[("slideMaster", "../slideMasters/slideMaster1.xml")]),
        ));
    }
    let parts = parts
        .into_iter()
        .map(|(name, body)| (name, (HEADER.to_owned() + &body).into_bytes()));
    Ok(Package::from_parts(parts, Limits::default())?)
}

const BODY: &str = "<a:bodyPr/><a:lstStyle/>";

fn content_types() -> String {
    let part = |name: &str, kind: &str| {
        format!("<Override PartName=\"/ppt/{name}.xml\" ContentType=\"{KIND}.{kind}+xml\"/>")
    };
    let parts = [
        ("presentation", "presentationml.presentation.main"),
        ("slideMasters/slideMaster1", "presentationml.slideMaster"),
        ("slides/slide1", "presentationml.slide"),
        ("slides/slide2", "presentationml.slide"),
        ("theme/theme1", "theme"),
    ];
    let mut parts: String = parts.iter().map(|(name, kind)| part(name, kind)).collect();
    for number in 1..=layouts::COUNT {
        let name = format!("slideLayouts/slideLayout{number}");
        parts += &part(&name, "presentationml.slideLayout");
    }
    format!(
        "<Types xmlns=\"{}\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>{parts}</Types>",
        ns::CONTENT_TYPES
    )
}

fn relationships(items: &[(&str, &str)]) -> String {
    let items: String = items
        .iter()
        .enumerate()
        .map(|(index, (kind, target))| {
            let (id, rel) = (index + 1, ns::REL);
            format!("<Relationship Id=\"rId{id}\" Type=\"{rel}/{kind}\" Target=\"{target}\"/>")
        })
        .collect();
    format!(
        "<Relationships xmlns=\"{}\">{items}</Relationships>",
        ns::PACKAGE_RELS
    )
}

fn tree(shapes: &str) -> String {
    format!(
        "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
         <p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree>"
    )
}

fn placeholder(
    id: u32,
    name: &str,
    kind: &str,
    frame: Option<[i64; 4]>,
    text: &str,
    body: &str,
) -> String {
    let frame = frame.map_or(String::new(), |[x, y, width, height]| {
        format!(
            "<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{width}\" cy=\"{height}\"/></a:xfrm>"
        )
    });
    let text = if text.is_empty() {
        String::new()
    } else {
        format!("<a:r><a:t>{text}</a:t></a:r>")
    };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr>\
         <p:spPr>{frame}</p:spPr><p:txBody>{body}<a:p>{text}</a:p></p:txBody></p:sp>"
    )
}

fn slide(shapes: &str) -> String {
    slide_with("", "", shapes, "")
}

fn slide_with(attributes: &str, background: &str, shapes: &str, tail: &str) -> String {
    let body = format!(
        "<p:cSld>{background}{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{tail}",
        tree(shapes)
    );
    root("sld", attributes, &body)
}

/// Слайд, которого в файле не было. `tail` — переход и анимация.
pub(crate) fn new_slide(attributes: &str, background: &str, shapes: &str, tail: &str) -> String {
    HEADER.to_owned() + &slide_with(attributes, background, shapes, tail)
}

/// Макет, которого в файле не было.
pub(crate) fn new_layout(attributes: &str, name: &str, background: &str, shapes: &str) -> String {
    let name = ro_codecs::xml::escape_attribute(name);
    let body = format!(
        "<p:cSld name=\"{name}\">{background}{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>",
        tree(shapes)
    );
    let attributes = format!(" preserve=\"1\" userDrawn=\"1\"{attributes}");
    HEADER.to_owned() + &root("sldLayout", &attributes, &body)
}

/// Заметки: миниатюра слайда и поле текста.
pub(crate) fn notes_slide(paragraphs: &str) -> String {
    let shapes = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes Placeholder 2\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody>{BODY}{paragraphs}</p:txBody></p:sp>"
    );
    let body = format!(
        "<p:cSld>{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>",
        tree(&shapes)
    );
    HEADER.to_owned() + &root("notes", "", &body)
}

/// Образец заметок на листе 6858000 × 9144000.
pub(crate) fn notes_master(language: Language) -> String {
    let image = "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr>\
        <p:spPr><a:xfrm><a:off x=\"685800\" y=\"1143000\"/><a:ext cx=\"5486400\" cy=\"3086100\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln w=\"12700\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp>";
    let notes = placeholder(
        3,
        "Notes Placeholder 2",
        "type=\"body\" sz=\"quarter\" idx=\"3\"",
        Some([685_800, 4_400_550, 5_486_400, 3_600_450]),
        language.pick("Текст заметок", "Notes text"),
        BODY,
    );
    let body = format!(
        "<p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{}</p:cSld>{COLOR_MAP}\
         <p:notesStyle><a:lvl1pPr algn=\"l\"><a:defRPr sz=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:notesStyle>",
        tree(&(image.to_owned() + &notes))
    );
    HEADER.to_owned() + &root("notesMaster", "", &body)
}

const COLOR_MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";

fn master_relationships() -> String {
    let layouts: Vec<String> = (1..=layouts::COUNT)
        .map(|number| format!("../slideLayouts/slideLayout{number}.xml"))
        .collect();
    let mut all: Vec<(&str, &str)> = layouts
        .iter()
        .map(|target| ("slideLayout", target.as_str()))
        .collect();
    all.push(("theme", "../theme/theme1.xml"));
    relationships(&all)
}

fn master() -> String {
    let shapes = placeholder(
        2,
        "Title",
        "type=\"title\"",
        Some([838_200, 365_125, 10_515_600, 1_325_563]),
        "",
        "<a:bodyPr anchor=\"ctr\"><a:normAutofit/></a:bodyPr><a:lstStyle/>",
    ) + &placeholder(
        3,
        "Text",
        "type=\"body\" idx=\"1\"",
        Some([838_200, 1_825_625, 10_515_600, 4_351_338]),
        "",
        "<a:bodyPr><a:normAutofit/></a:bodyPr><a:lstStyle/>",
    );
    let level = |at: i64, size: u32| {
        let margin = 228_600 + (at - 1) * 457_200;
        let before = if at == 1 { 1000 } else { 500 };
        format!(
            "<a:lvl{at}pPr marL=\"{margin}\" indent=\"-228600\" algn=\"l\"><a:lnSpc><a:spcPct val=\"90000\"/></a:lnSpc><a:spcBef><a:spcPts val=\"{before}\"/></a:spcBef><a:buFont typeface=\"Arial\"/><a:buChar char=\"•\"/>\
             <a:defRPr sz=\"{size}\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl{at}pPr>"
        )
    };
    let levels: String = [(1, 2800), (2, 2400), (3, 2000), (4, 1800), (5, 1800)]
        .into_iter()
        .map(|(at, size)| level(at, size))
        .collect();
    let layouts: String = (1..=layouts::COUNT)
        .map(|number| {
            let id = 2_147_483_648 + number;
            format!("<p:sldLayoutId id=\"{id}\" r:id=\"rId{number}\"/>")
        })
        .collect();
    let body = format!(
        "<p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{}</p:cSld>\
         {COLOR_MAP}\
         <p:sldLayoutIdLst>{layouts}</p:sldLayoutIdLst>\
         <p:txStyles><p:titleStyle><a:lvl1pPr algn=\"l\"><a:buNone/><a:defRPr sz=\"4400\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mj-lt\"/></a:defRPr></a:lvl1pPr></p:titleStyle>\
         <p:bodyStyle>{levels}</p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz=\"1800\"/></a:lvl1pPr></p:otherStyle></p:txStyles>",
        tree(&shapes)
    );
    root("sldMaster", "", &body)
}

/// Тема целиком: для образца заметок.
pub(crate) fn theme() -> String {
    HEADER.to_owned() + &theme_body()
}

fn theme_body() -> String {
    ro_drawing::theme_xml(&[
        [0x00, 0x00, 0x00],
        [0xFF, 0xFF, 0xFF],
        [0x1F, 0x2A, 0x44],
        [0xE8, 0xEC, 0xF2],
        [0x2F, 0x6F, 0xDE],
        [0xE4, 0x79, 0x3A],
        [0x3B, 0xA2, 0x72],
        [0xD9, 0xA4, 0x20],
        [0x7A, 0x5C, 0xC2],
        [0xD1, 0x4D, 0x72],
        [0x2F, 0x6F, 0xDE],
        [0x7A, 0x5C, 0xC2],
    ])
}
