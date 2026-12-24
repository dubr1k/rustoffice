//! Диаграмма и данные для её редактирования при вставке из другой презентации.
mod desk;

use desk::{Desk, check_links, open, sample, with_part};
use ro_codecs::Limits;
use ro_opc::Package;
use ro_slides::EditError;

const CHART: &str = "ppt/charts/chart1.xml";
const LINKS: &str = "ppt/charts/_rels/chart1.xml.rels";
const BOOK: &str = "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx";

#[test]
fn copied_chart_keeps_its_own_workbook_even_when_names_collide() {
    let source = sample("P01.pptx");
    let source = with_part(&source, CHART, |xml| xml.replace("rId1", "data27"));
    let source = with_part(&source, LINKS, |xml| xml.replace("rId1", "data27"));
    let from = Desk::new(&source);
    let clip = from.deck().clip_slides([1], &|_| None).unwrap();
    let original = sample("P01.pptx");
    let mut target = Desk::new(&original);
    let after = target.deck().slides[0].id;
    let copy = target
        .run(|deck| deck.paste_clip(Some(after), &clip, false))
        .slide;
    let bytes = target.save();
    check_links(&bytes);
    let (_, deck) = open(&bytes);
    let added = deck.slide(copy).unwrap();
    let previous = &from.deck().slides[1];
    assert_eq!(added.notes, previous.notes);
    assert_eq!(added.effects.len(), previous.effects.len());
    let chart = added
        .shapes
        .iter()
        .find(|shape| shape.chart.is_some())
        .unwrap();
    let name = chart.resource.as_deref().unwrap();
    assert_ne!(name, CHART);
    let package = |bytes: Vec<u8>| Package::open(bytes, Limits::default()).unwrap();
    let saved = package(bytes);
    let book = saved.relationships(name).unwrap().remove(0);
    assert_eq!(book.id, "data27");
    assert_ne!(book.target, BOOK);
    let input = package(source);
    assert_eq!(saved.part(name).unwrap(), input.part(CHART).unwrap());
    assert_eq!(saved.part(&book.target).unwrap(), input.part(BOOK).unwrap());
    let first = package(original.clone());
    for name in [CHART, LINKS, BOOK] {
        assert_eq!(saved.part(name).unwrap(), first.part(name).unwrap());
    }
    assert!(target.session.undo());
    assert_eq!(target.save(), original);
    assert!(target.session.redo());
    check_links(&target.save());
}

#[test]
fn unsafe_or_invalid_chart_prevents_the_entire_import() {
    let source = sample("P01.pptx");
    let target = Desk::blank();
    let mut linked = Package::open(source.clone(), Limits::default()).unwrap();
    let mut book = Package::open(linked.part(BOOK).unwrap(), Limits::default()).unwrap();
    book.add_external(
        "xl/workbook.xml",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath",
        "https://example.invalid/data.xlsx",
    )
    .unwrap();
    linked.replace(BOOK, book.to_bytes().unwrap()).unwrap();
    for input in [
        linked.to_bytes().unwrap().to_vec(),
        with_part(&source, LINKS, |xml| {
            xml.replace("Target=", "TargetMode=\"External\" Target=")
        }),
        with_part(&source, LINKS, |xml| xml.replace("/package\"", "/image\"")),
        with_part(&source, LINKS, |xml| xml.replace("rId1", "unknown")),
        with_part(&source, BOOK, |_| "broken".into()),
    ] {
        let from = Desk::new(&input);
        let clip = from
            .deck()
            .clip_slides([0, 1], &|name| from.file.resource(name).map(<[u8]>::to_vec))
            .unwrap();
        assert!(matches!(
            target.deck().paste_clip(None, &clip, false),
            Err(EditError::Foreign(_))
        ));
        assert_eq!(from.save(), input);
    }
}

fn without_external_data(input: &[u8]) -> Vec<u8> {
    with_part(input, CHART, |mut xml| {
        let start = xml.find("<c:externalData").unwrap();
        let end = xml.find("</c:chartSpace>").unwrap();
        xml.replace_range(start..end, "");
        xml
    })
}

#[test]
fn chart_without_a_workbook_keeps_its_cache() {
    let source = without_external_data(&sample("P01.pptx"));
    let mut source = Package::open(source, Limits::default()).unwrap();
    source.remove_relationship(CHART, "rId1").unwrap();
    let from = Desk::new(&source.to_bytes().unwrap());
    let clip = from.deck().clip_slides([1], &|_| None).unwrap();
    let mut target = Desk::blank();
    target.run(|deck| deck.paste_clip(None, &clip, false));
    let saved = Package::open(target.save(), Limits::default()).unwrap();
    assert_eq!(saved.part(CHART).unwrap(), source.part(CHART).unwrap());
    assert!(!saved.contains(BOOK));
}

const STYLE: &str = "ppt/charts/style1.xml";
const COLORS: &str = "ppt/charts/colors1.xml";

/// Для проверки переноса достаточно различимых корней частей.
/// Обе связи неявные, номера не следуют порядку записи.
fn styled(id: u32) -> Vec<u8> {
    let mut pkg = Package::open(sample("P01.pptx"), Limits::default()).unwrap();
    let namespace = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
    for (part, root, kind, mime, rel) in [
        (
            COLORS,
            "colorStyle",
            "chartColorStyle",
            "chartcolorstyle",
            "rId9",
        ),
        (STYLE, "chartStyle", "chartStyle", "chartstyle", "rId4"),
    ] {
        let xml = format!(r#"<cs:{root} xmlns:cs="{namespace}" id="{id}"/>"#);
        let content = format!("application/vnd.ms-office.{mime}+xml");
        let relation = format!("http://schemas.microsoft.com/office/2011/relationships/{kind}");
        pkg.add_part(part, &content, xml.into_bytes()).unwrap();
        pkg.restore_relationship(CHART, rel, &relation, part, false)
            .unwrap();
    }
    pkg.to_bytes().unwrap().to_vec()
}

#[test]
fn separate_chart_style_and_colors_follow_the_slide() {
    let input = with_part(&styled(201), LINKS, |xml| {
        xml.replace("office/2011/", "office/2012/")
    });
    let from = Desk::new(&input);
    let original = styled(202);
    let mut target = Desk::new(&original);
    let clip = from.deck().clip_slides([1], &|_| None).unwrap();
    target.run(|deck| deck.paste_clip(None, &clip, false));
    let bytes = target.save();
    check_links(&bytes);
    let saved = Package::open(bytes, Limits::default()).unwrap();
    let source = Package::open(input, Limits::default()).unwrap();
    let previous = Package::open(original.clone(), Limits::default()).unwrap();
    let links = saved.relationships("ppt/charts/chart2.xml").unwrap();
    assert_eq!(links.len(), 3);
    for link in source.relationships(CHART).unwrap() {
        let new = links.iter().find(|other| other.id == link.id).unwrap();
        assert_ne!(new.target, link.target);
        assert_eq!(new.kind, link.kind);
        assert_eq!(
            saved.content_type(&new.target).unwrap(),
            source.content_type(&link.target).unwrap()
        );
        assert_eq!(
            saved.part(&new.target).unwrap(),
            source.part(&link.target).unwrap()
        );
        assert_eq!(
            saved.part(&link.target).unwrap(),
            previous.part(&link.target).unwrap()
        );
    }
    assert!(target.session.undo());
    assert_eq!(target.save(), original);
    assert!(target.session.redo());
    check_links(&target.save());
}

#[test]
fn ambiguous_external_and_dependent_styles_block_paste() {
    let source = styled(201);
    let mut linked = Package::open(source.clone(), Limits::default()).unwrap();
    linked
        .add_external(STYLE, "image", "https://example.invalid/a.png")
        .unwrap();
    let target = Desk::blank();
    for input in [
        linked.to_bytes().unwrap().to_vec(),
        with_part(&source, STYLE, |xml| xml.replace("chartStyle", "other")),
        with_part(&source, COLORS, |xml| {
            xml.replace("colorStyle", "chartStyle")
        }),
        with_part(&source, LINKS, |xml| xml.replace("rId9", "rId4")),
        with_part(&source, LINKS, |xml| {
            xml.replace("style1.xml", "missing.xml")
        }),
        with_part(&source, LINKS, |xml| {
            xml.replace("Id=\"rId4\"", "Id=\"rId4\" TargetMode=\"External\"")
        }),
        with_part(&source, "[Content_Types].xml", |xml| {
            xml.replace(".chartstyle+xml", ".other+xml")
        }),
    ] {
        let from = Desk::new(&input);
        let clip = from.deck().clip_slides([1], &|_| None).unwrap();
        assert!(matches!(
            target.deck().paste_clip(None, &clip, false),
            Err(EditError::Foreign(_))
        ));
        assert_eq!(from.save(), input);
    }
}

#[test]
fn single_appearance_part_without_embedded_data() {
    let source = without_external_data(&styled(201));
    for (removed, kept) in [("rId4", COLORS), ("rId9", STYLE)] {
        let mut package = Package::open(source.clone(), Limits::default()).unwrap();
        package.remove_relationship(CHART, "rId1").unwrap();
        package.remove_relationship(CHART, removed).unwrap();
        let from = Desk::new(&package.to_bytes().unwrap());
        let clip = from.deck().clip_slides([1], &|_| None).unwrap();
        let mut target = Desk::blank();
        target.run(|deck| deck.paste_clip(None, &clip, false));
        let saved = Package::open(target.save(), Limits::default()).unwrap();
        assert_eq!(
            saved.relationships(CHART).unwrap(),
            package.relationships(CHART).unwrap()
        );
        assert_eq!(saved.part(kept).unwrap(), package.part(kept).unwrap());
        assert!(!saved.contains(BOOK));
    }
}

#[test]
fn copied_chart_uses_palette_background_and_text() {
    let input = with_part(&styled(201), COLORS, |xml| {
        xml.replace("/>",r#" meth="cycle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:srgbClr val="204060"/><cs:variation/><cs:variation><a:shade val="50%"/></cs:variation></cs:colorStyle>"#)
    });
    let input = with_part(&input, STYLE, |xml| {
        xml.replace("/>",r#" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><cs:chartArea><cs:spPr><a:solidFill><a:srgbClr val="102030"/></a:solidFill></cs:spPr></cs:chartArea><cs:plotArea><cs:spPr><a:solidFill><a:srgbClr val="345678"/></a:solidFill></cs:spPr></cs:plotArea><cs:categoryAxis><cs:defRPr><a:solidFill><a:srgbClr val="FEFEFE"/></a:solidFill></cs:defRPr></cs:categoryAxis></cs:chartStyle>"#)
    });
    let check = |slide: &ro_slides::Slide| {
        let chart = slide.shapes.iter().find_map(|s| s.chart.as_ref()).unwrap();
        assert_eq!(chart.series_color(0), [32, 64, 96]);
        assert_eq!(chart.accents[1], [16, 32, 48]);
        assert_eq!(chart.background, Some([16, 32, 48]));
        assert_eq!(chart.field, Some([52, 86, 120]));
        assert_eq!(chart.ink, Some([254; 3]));
        assert_eq!(chart.series[0].categories.points, ["Май", "Июнь"]);
    };
    let from = Desk::new(&input);
    check(&from.deck().slides[1]);
    let clip = from.deck().clip_slides([1], &|_| None).unwrap();
    let mut target = Desk::new(&sample("P01.pptx"));
    let copy = target.run(|d| d.paste_clip(None, &clip, false)).slide;
    let bytes = target.save();
    check_links(&bytes);
    let (_, deck) = open(&bytes);
    check(deck.slide(copy).unwrap());
}
