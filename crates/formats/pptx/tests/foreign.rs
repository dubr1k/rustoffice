//! Записи других программ и повреждённые файлы: правка ничего не теряет, а
//! испорченное не ломает чтение.

mod desk;

use desk::{Desk, check_links, open, parts, png, with_part};
use ro_codecs::Limits;
use ro_opc::Package;
use ro_slides::shapes::{Color, Fill, Slot};
use ro_slides::{
    EMU_PER_POINT, EditError, Frame, LayoutId, Link, Part, Preset, Selection, Shape, ShapeId,
    ShapeKind, Slide, SlideId, Start, Table, TextPlace, TextSpan, Transition,
};

const POINT: i64 = EMU_PER_POINT;
const FIRST: &str = "ppt/slides/slide1.xml";
const SECOND: &str = "ppt/slides/slide2.xml";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SPACES: &str = "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\"";

/// Новая презентация, на второй слайд которой добавлены фигуры и хвост.
fn deck(shapes: &str, tail: &str) -> Vec<u8> {
    with_part(&Desk::blank().save(), SECOND, |body| {
        let body = body.replace("</p:spTree>", &format!("{shapes}</p:spTree>"));
        body.replace("</p:clrMapOvr>", &format!("</p:clrMapOvr>{tail}"))
    })
}

/// Добавляет отношения второго слайда: номер, вид, цель и признак внешней.
fn related(bytes: &[u8], links: &[(&str, &str, &str, bool)]) -> Vec<u8> {
    let mut package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    for (id, kind, target, is_external) in links {
        let kind = match kind.starts_with("http") {
            true => (*kind).to_owned(),
            false => format!("{REL}/{kind}"),
        };
        if !is_external && !package.contains(target) {
            let bytes = png().bytes;
            package.add_media(target, "image/png", bytes).unwrap();
        }
        package
            .restore_relationship(SECOND, id, &kind, target, *is_external)
            .unwrap();
    }
    package.to_bytes().unwrap()
}

fn figure(id: u32, name: &str, paragraphs: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
         <p:spPr><a:xfrm><a:off x=\"127000\" y=\"127000\"/><a:ext cx=\"1270000\" cy=\"635000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>\
         <p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"
    )
}

fn grid(id: u32, holder: &str, properties: &str, columns: usize, rows: &str) -> String {
    let width = 1_270_000 * columns;
    let columns = "<a:gridCol w=\"1270000\"/>".repeat(columns);
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Сетка\"/><p:cNvGraphicFramePr/><p:nvPr>{holder}</p:nvPr></p:nvGraphicFramePr>\
         <p:xfrm><a:off x=\"127000\" y=\"127000\"/><a:ext cx=\"{width}\" cy=\"1112520\"/></p:xfrm>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl>{properties}<a:tblGrid>{columns}</a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"
    )
}

fn cell(spans: &str, text: &str, properties: &str) -> String {
    format!(
        "<a:tc{spans}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></a:txBody><a:tcPr>{properties}</a:tcPr></a:tc>"
    )
}

fn row(cells: &[String]) -> String {
    format!("<a:tr h=\"370840\">{}</a:tr>", cells.concat())
}

fn second(desk: &Desk) -> &Slide {
    &desk.deck().slides[1]
}

fn named(desk: &Desk, name: &str) -> Shape {
    let mut shapes = second(desk).shapes.iter();
    shapes.find(|shape| shape.name == name).unwrap().clone()
}

fn table(desk: &Desk, shape: ShapeId) -> Table {
    let shape = second(desk).shape(shape).unwrap();
    shape.table.clone().unwrap()
}

fn spans(table: &Table) -> Vec<Vec<(u32, u32)>> {
    let rows = table.rows.iter();
    rows.map(|row| row.cells.iter().map(|cell| cell.span).collect())
        .collect()
}

/// Таблица 3 × 3 с объединением 2 × 2 в левом верхнем углу, как её пишет
/// PowerPoint.
fn block() -> Vec<u8> {
    let plain = |text: &str| cell("", text, "");
    let rows = [
        row(&[
            cell(" rowSpan=\"2\" gridSpan=\"2\"", "блок", ""),
            cell(" rowSpan=\"2\" hMerge=\"1\"", "", ""),
            plain("в1"),
        ]),
        row(&[
            cell(" gridSpan=\"2\" vMerge=\"1\"", "", ""),
            cell(" hMerge=\"1\" vMerge=\"1\"", "", ""),
            plain("в2"),
        ]),
        row(&[plain("а3"), plain("б3"), plain("в3")]),
    ];
    deck(&grid(9, "", "<a:tblPr/>", 3, &rows.concat()), "")
}

#[test]
fn block_of_cells_survives_rows_and_columns() {
    let id = ShapeId(9);
    let whole = [[(2, 2), (0, 2), (1, 1)], [(2, 0), (0, 0), (1, 1)]];
    let desk = Desk::new(&block());
    assert_eq!(spans(&table(&desk, id))[..2], whole);
    let slide = second(&desk).id;
    let after = |edit: &dyn Fn(&mut Desk)| {
        let mut desk = Desk::new(&block());
        edit(&mut desk);
        // Записанное читается с теми же объединениями.
        let saved = Desk::new(&desk.save());
        assert_eq!(spans(&table(&saved, id)), spans(&table(&desk, id)));
        table(&desk, id)
    };
    let own = after(&|desk| drop(desk.run(|deck| deck.insert_row(slide, id, 1))));
    assert_eq!(spans(&own)[0], [(2, 3), (0, 3), (1, 1)]);
    assert_eq!(spans(&own)[1], [(2, 0), (0, 0), (1, 1)]);
    let own = after(&|desk| drop(desk.run(|deck| deck.insert_column(slide, id, 1))));
    assert_eq!(spans(&own)[0], [(3, 2), (0, 2), (0, 2), (1, 1)]);
    assert_eq!(spans(&own)[2], [(1, 1); 4]);
    // Удалённое начало объединения отдаёт текст соседу.
    let own = after(&|desk| drop(desk.run(|deck| deck.remove_column(slide, id, 0))));
    assert_eq!(
        (spans(&own)[0][0], own.plain()[0][0].as_str()),
        ((1, 2), "блок")
    );
    let own = after(&|desk| drop(desk.run(|deck| deck.remove_column(slide, id, 1))));
    assert_eq!(
        (spans(&own)[0][0], own.plain()[0][0].as_str()),
        ((1, 2), "блок")
    );
    let own = after(&|desk| drop(desk.run(|deck| deck.remove_row(slide, id, 0))));
    assert_eq!(
        (spans(&own)[0][0], own.plain()[0][0].as_str()),
        ((2, 1), "блок")
    );
    // После правки выбрана ячейка на том же месте: следующую строку можно
    // добавить сразу.
    after(&|desk| {
        let place = desk.run(|deck| deck.insert_row(slide, id, 3));
        assert_eq!(place.cell, Some((3, 0)));
        let place = desk.run(|deck| deck.remove_row(slide, id, 3));
        assert_eq!(place.cell, Some((2, 0)));
        let place = desk.run(|deck| deck.insert_column(slide, id, 1));
        assert_eq!(place.cell, Some((0, 0)));
    });
    // Разделяется вся область, за какую бы её часть ни взялись.
    let own = after(&|desk| {
        let place = desk.run(|deck| deck.split_cell(slide, id, (1, 1)));
        assert_eq!(place.cell, Some((0, 0)));
    });
    assert!(spans(&own).concat().iter().all(|span| *span == (1, 1)));
    // Блок растёт до прямоугольника, а через край не режется.
    let own = after(&|desk| drop(desk.run(|deck| deck.merge_cells(slide, id, (0, 0), (0, 2)))));
    assert_eq!(
        (spans(&own)[0][0], own.plain()[0][0].as_str()),
        ((3, 2), "блок\nв1\nв2")
    );
    let refused = desk.deck().merge_cells(slide, id, (1, 2), (2, 1));
    assert_eq!(refused.unwrap_err(), EditError::NotMerged);
}

#[test]
fn table_keeps_its_direction_fill_and_pictures() {
    let picture =
        "<a:blipFill><a:blip r:embed=\"rId50\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
    let rows = [
        row(&[cell("", "а", picture), cell("", "б", "")]),
        row(&[cell("", "в", ""), cell("", "г", "")]),
    ];
    let properties = "<a:tblPr rtl=\"1\" firstRow=\"1\"><a:solidFill><a:srgbClr val=\"ABCDEF\"/></a:solidFill></a:tblPr>";
    let bytes = deck(&grid(9, "", properties, 2, &rows.concat()), "");
    let bytes = related(
        &bytes,
        &[("rId50", "image", "ppt/media/image50.png", false)],
    );
    let mut desk = Desk::new(&bytes);
    let (slide, id) = (second(&desk).id, ShapeId(9));
    let change = |table: &mut Table| {
        table.parts.last_row = true;
        table.style = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}".into();
    };
    desk.run(|deck| {
        let label = ro_i18n::Phrase::new("", "");
        deck.change_shape(slide, id, label, |shape| {
            change(shape.table.as_mut().unwrap())
        })
    });
    let body = parts(&desk.save())[SECOND].clone();
    assert!(
        body.contains("rtl=\"1\"") && body.contains("lastRow=\"1\"") && body.contains("ABCDEF")
    );
    // Строка под ячейкой с картинкой получает такую же заливку.
    desk.run(|deck| deck.insert_row(slide, id, 1));
    let own = open(&desk.save()).1.slides[1]
        .shape(id)
        .unwrap()
        .table
        .clone();
    assert!(matches!(
        own.unwrap().rows[1].cells[0].fill,
        Some(Fill::Picture { .. })
    ));
    // Другая презентация получает картинку вместе с таблицей.
    let clip = desk.deck().clip(&Selection::shape(slide, id), &|name| {
        desk.file.resource(name).map(<[u8]>::to_vec)
    });
    let mut other = Desk::blank();
    let target = other.deck().slides[0].id;
    let pasted = other.run(|deck| deck.paste_clip(Some(target), &clip.unwrap(), false));
    let own = open(&other.save()).1;
    let own = own
        .shape(target, pasted.shape.unwrap())
        .unwrap()
        .table
        .clone();
    assert!(matches!(
        own.unwrap().rows[0].cells[0].fill,
        Some(Fill::Picture { .. })
    ));
}

#[test]
fn damaged_tables_neither_crash_nor_take_the_memory() {
    // Четыре тысячи столбцов и столько же пустых строк.
    let huge = grid(9, "", "", 4000, &"<a:tr h=\"1\"/>".repeat(4000));
    let desk = Desk::new(&deck(&huge, ""));
    let own = second(&desk).shape(ShapeId(9)).unwrap();
    assert!(own.kind == ShapeKind::Unknown && own.table.is_none());
    // Объединение за краем таблицы.
    let rows = [
        row(&[cell("", "а", ""), cell("", "б", "")]),
        row(&[
            cell(" rowSpan=\"5\"", "в", ""),
            cell(" gridSpan=\"9\"", "г", ""),
        ]),
    ];
    let mut desk = Desk::new(&deck(&grid(9, "", "", 2, &rows.concat()), ""));
    let (slide, id) = (second(&desk).id, ShapeId(9));
    assert!(
        spans(&table(&desk, id))
            .concat()
            .iter()
            .all(|span| *span == (1, 1))
    );
    desk.run(|deck| deck.insert_column(slide, id, 2));
    desk.run(|deck| deck.remove_row(slide, id, 1));
    assert_eq!(table(&desk, id).plain(), [["а", "б", ""]]);
    let empty = Desk::new(&deck(&grid(9, "", "", 0, "<a:tr h=\"1\"/>"), ""));
    assert!(empty.deck().insert_column(slide, id, 0).is_err());
}

#[test]
fn links_follow_the_text_to_another_slide() {
    let link = "<a:p><a:r><a:rPr lang=\"ru-RU\"><a:hlinkClick r:id=\"rId60\" action=\"ppaction://hlinksldjump\"/></a:rPr><a:t>дальше</a:t></a:r></a:p>\
                <a:p><a:r><a:rPr><a:hlinkClick r:id=\"rId61\"/></a:rPr><a:t>сайт</a:t></a:r></a:p>";
    let bytes = deck(&figure(9, "Ссылки", link), "");
    let links = [
        ("rId60", "slide", FIRST, false),
        ("rId61", "hyperlink", "https://example.org/", true),
    ];
    let mut desk = Desk::new(&related(&bytes, &links));
    let (first, slide) = (desk.deck().slides[0].id, second(&desk).id);
    let known = |desk: &Desk, slide: SlideId, shape: ShapeId| -> Vec<Option<Link>> {
        let own = open(&desk.save()).1.shape(slide, shape).unwrap().clone();
        let lines = own.text.unwrap().into_iter();
        lines
            .flat_map(|line| line.runs)
            .map(|run| run.link)
            .collect()
    };
    let (jump, site) = (
        Some(Link::Slide(first)),
        Some(Link::Address("https://example.org/".into())),
    );
    let shape = named(&desk, "Ссылки");
    let copy = desk.run(|deck| deck.paste_shapes(first, std::slice::from_ref(&shape)));
    let copy = copy.shape.unwrap();
    // Разрыв посреди ссылки и новое оформление копии.
    desk.run(|deck| deck.replace_text((first, copy), 0, 4..4, "\n"));
    desk.run(|deck| {
        let whole = deck.whole((first, copy)).unwrap();
        deck.restyle((first, copy), &whole, |style| style.bold = Some(true))
    });
    check_links(&desk.save());
    let expected = [jump.clone(), jump.clone(), site.clone()];
    assert_eq!(known(&desk, first, copy)[..], expected);
    desk.run(|deck| deck.set_text((first, copy), ""));
    check_links(&desk.save());
    // Чужая презентация: адрес остаётся, слайда там нет.
    let clip = desk
        .deck()
        .clip(&Selection::shape(slide, shape.id), &|_| None);
    let mut other = Desk::blank();
    let target = other.deck().slides[0].id;
    let pasted = other.run(|deck| deck.paste_clip(Some(target), &clip.unwrap(), false));
    assert_eq!(
        known(&other, target, pasted.shape.unwrap()),
        [None, site.clone()]
    );
    // Со слайдом исчезает и ссылка на него.
    desk.run(|deck| deck.remove_slide(first));
    assert_eq!(known(&desk, slide, shape.id), [None, site]);
}

#[test]
fn links_without_a_target_are_copied_as_they_are() {
    // Такие ссылки остаются от сносок после вставки из Word.
    let line =
        "<a:p><a:r><a:rPr><a:hlinkClick r:id=\"rId60\"/></a:rPr><a:t>сноска</a:t></a:r></a:p>";
    let bytes = related(
        &deck(&figure(9, "Сноска", line), ""),
        &[("rId50", "image", "ppt/media/image50.png", false)],
    );
    let bytes = with_part(&bytes, "ppt/slides/_rels/slide2.xml.rels", |body| {
        let link =
            format!("<Relationship Id=\"rId60\" Type=\"{REL}/hyperlink\" Target=\"#_ftn1\"/>");
        body.replace("</Relationships>", &format!("{link}</Relationships>"))
    });
    let mut desk = Desk::new(&bytes);
    let (first, slide) = (desk.deck().slides[0].id, second(&desk).id);
    let shape = named(&desk, "Сноска");
    desk.run(|deck| deck.duplicate_slide(slide));
    desk.run(|deck| deck.paste_shapes(first, &[shape]));
    let saved = parts(&desk.save());
    let links = saved
        .iter()
        .filter(|(name, _)| name.contains("slides/_rels/"));
    assert_eq!(
        links
            .filter(|(_, body)| body.contains("\"#_ftn1\""))
            .count(),
        3
    );
    desk.run(|deck| deck.remove_slide(slide));
}

#[test]
fn copied_picture_fill_can_be_replaced() {
    let fill =
        "<a:blipFill><a:blip r:embed=\"rId50\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
    let shape =
        figure(9, "Фото", "<a:p/>").replace("</a:prstGeom>", &format!("</a:prstGeom>{fill}"));
    let bytes = related(
        &deck(&shape, ""),
        &[("rId50", "image", "ppt/media/image50.png", false)],
    );
    let mut desk = Desk::new(&bytes);
    let first = desk.deck().slides[0].id;
    let shape = named(&desk, "Фото");
    let copy = desk
        .run(|deck| deck.paste_shapes(first, &[shape]))
        .shape
        .unwrap();
    desk.run(|deck| {
        deck.set_look(first, copy, |look| {
            look.fill = Fill::Solid(Color::theme(Slot::Accent2))
        })
    });
    check_links(&desk.save());
}

#[test]
fn animation_follows_paragraphs_and_their_shape() {
    let mut desk = Desk::blank();
    let slide = desk.deck().slides[1].id;
    let body = second(&desk).shapes[1].id;
    desk.run(|deck| deck.set_text((slide, body), "раз\nдва\nтри"));
    let fade = Preset::by_code("fade").unwrap();
    desk.run(|deck| deck.add_effect(slide, &[body], fade, None, true));
    let places = |desk: &Desk| -> Vec<Part> {
        second(desk)
            .effects
            .iter()
            .map(|effect| effect.part)
            .collect()
    };
    let lines =
        |all: &[u32]| -> Vec<Part> { all.iter().map(|at| Part::Paragraphs(*at, *at)).collect() };
    assert_eq!(places(&desk), lines(&[0, 1, 2]));
    // Новый пункт в начале сдвигает остальные, удалённый забирает свой эффект.
    desk.run(|deck| deck.replace_text((slide, body), 0, 0..0, "ноль\n"));
    assert_eq!(places(&desk), lines(&[1, 2, 3]));
    desk.run(|deck| deck.set_text((slide, body), "ноль\nраз\nтри"));
    assert_eq!(places(&desk), lines(&[1, 2]));
    desk.run(|deck| deck.set_text((slide, body), "ноль"));
    assert_eq!(places(&desk), []);
    for _ in 0..3 {
        assert!(desk.session.undo());
    }
    assert_eq!(places(&desk), lines(&[0, 1, 2]));
    // Номер удалённой фигуры не достаётся новой вместе с анимацией.
    let shape = Shape::text_box("Первая", Frame::new(0, 0, 50 * POINT, 20 * POINT), "а");
    let old = desk
        .run(|deck| deck.add_shape(slide, shape.clone()))
        .shape
        .unwrap();
    desk.run(|deck| deck.add_effect(slide, &[old], fade, None, false));
    desk.run(|deck| deck.remove_shape(slide, old));
    let new = desk.run(|deck| deck.add_shape(slide, shape)).shape.unwrap();
    assert_ne!(old, new);
    let mut effects = open(&desk.save()).1.slides[1].effects.clone().into_iter();
    assert!(effects.all(|effect| effect.shape == body));
}

/// Вылет по буквам со звуком и переход со звуком.
fn sounding() -> Vec<u8> {
    let animation = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst>\
        <p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"2\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst><p:par><p:cTn id=\"3\" fill=\"hold\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:childTnLst>\
        <p:par><p:cTn id=\"4\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>\
        <p:par><p:cTn id=\"5\" presetID=\"10\" presetClass=\"entr\" presetSubtype=\"0\" fill=\"hold\" grpId=\"0\" nodeType=\"clickEffect\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst>\
        <p:iterate type=\"lt\"><p:tmPct val=\"10000\"/></p:iterate><p:childTnLst>\
        <p:set><p:cBhvr><p:cTn id=\"6\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"9\"/></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"visible\"/></p:to></p:set>\
        <p:animEffect transition=\"in\" filter=\"fade\"><p:cBhvr><p:cTn id=\"7\" dur=\"500\"/><p:tgtEl><p:spTgt spid=\"9\"/></p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst>\
        <p:subTnLst><p:audio><p:cMediaNode><p:cTn id=\"8\" display=\"0\" masterRel=\"sameClick\"><p:stCondLst><p:cond evt=\"begin\" delay=\"0\"><p:tn val=\"5\"/></p:cond></p:stCondLst></p:cTn><p:tgtEl><p:sndTgt r:embed=\"rId50\" name=\"gong.wav\"/></p:tgtEl></p:cMediaNode></p:audio></p:subTnLst></p:cTn></p:par>\
        </p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn><p:prevCondLst><p:cond evt=\"onPrev\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt=\"onNext\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq>\
        </p:childTnLst></p:cTn></p:par></p:tnLst><p:bldLst><p:bldP spid=\"9\" grpId=\"0\"/></p:bldLst></p:timing>";
    let change = "<p:transition><p:wipe/><p:sndAc><p:stSnd><p:snd r:embed=\"rId50\" name=\"gong.wav\"/></p:stSnd></p:sndAc></p:transition>";
    let shape = figure(9, "Звук", "<a:p><a:r><a:t>слово</a:t></a:r></a:p>");
    let bytes = deck(&shape, &format!("{change}{animation}"));
    related(&bytes, &[("rId50", "audio", "ppt/media/audio1.wav", false)])
}

#[test]
fn sound_and_letters_outlive_new_settings() {
    let mut desk = Desk::new(&sounding());
    let slide = second(&desk).id;
    let known = |desk: &Desk| {
        let body = parts(&desk.save())[SECOND].clone();
        assert!(body.contains("<p:sndTgt r:embed=\"rId50\"") && body.contains("<p:sndAc>"));
        assert!(body.contains("<p:iterate type=\"lt\">"));
        body
    };
    desk.run(|deck| deck.change_effect(slide, 0, |effect| effect.set_duration(2000)));
    assert!(known(&desk).contains("dur=\"2000\""));
    // Другой вариант собирается заново, но звук и буквы остаются.
    desk.run(|deck| deck.change_effect(slide, 0, |effect| effect.actions[1].accelerate = 50_000));
    known(&desk);
    let mut own = second(&desk).transition.clone().unwrap();
    own.after = Some(3000);
    desk.run(|deck| deck.set_transition(slide, Some(own.clone()), false));
    known(&desk);
    own.duration = 1300;
    desk.run(|deck| deck.set_transition(slide, Some(own.clone()), false));
    known(&desk);
    own.kind = Some(ro_slides::TransitionKind::Circle);
    desk.run(|deck| deck.set_transition(slide, Some(own), false));
    known(&desk);
    assert_eq!(second(&desk).effects[0].start, Start::Click);
}

#[test]
fn transition_without_an_effect_is_saved() {
    let mut desk = Desk::blank();
    let slide = second(&desk).id;
    for (on_click, after) in [(true, Some(2000)), (false, None)] {
        let own = Transition {
            kind: None,
            on_click,
            after,
            ..Transition::default()
        };
        desk.run(|deck| deck.set_transition(slide, Some(own), false));
    }
    // Незнакомый эффект получает новую длительность и остаётся собой.
    let vortex =
        format!("<p:transition {SPACES} p14:dur=\"2000\"><p14:vortex dir=\"r\"/></p:transition>");
    let mut desk = Desk::new(&deck("", &vortex));
    let mut own = second(&desk).transition.clone().unwrap();
    own.duration = 3100;
    desk.run(|deck| deck.set_transition(slide, Some(own), false));
    let body = parts(&desk.save())[SECOND].clone();
    assert!(body.contains("p14:dur=\"3100\"") && body.contains("p14:vortex"));
}

#[test]
fn repeated_numbers_are_written_apart() {
    let line = "<a:p><a:r><a:t>а</a:t></a:r></a:p>";
    let twins = [figure(9, "Первая", line), figure(9, "Вторая", line)].concat();
    let mut desk = Desk::new(&deck(&twins, ""));
    let slide = second(&desk).id;
    let own = named(&desk, "Вторая").id;
    assert_ne!(own, ShapeId(9));
    let fade = Preset::by_code("fade").unwrap();
    desk.run(|deck| deck.add_effect(slide, &[own], fade, None, false));
    let saved = open(&desk.save()).1.slides[1].clone();
    let target = saved.shape(saved.effects[0].shape).unwrap();
    assert_eq!(target.name, "Вторая");
}

#[test]
fn soft_break_in_notes_stays_a_break() {
    let mut desk = Desk::blank();
    let slide = second(&desk).id;
    desk.run(|deck| deck.set_notes(slide, "первая вторая"));
    let bytes = desk.save();
    let names = parts(&bytes);
    let name = names
        .keys()
        .find(|name| name.contains("notesSlide1.xml") && !name.contains("_rels"));
    let bytes = with_part(&bytes, name.unwrap(), |body| {
        let text = "<a:t>первая</a:t></a:r><a:br/><a:r><a:t>вторая</a:t>";
        body.replace("<a:t>первая вторая</a:t>", text)
    });
    let mut desk = Desk::new(&bytes);
    assert_eq!(second(&desk).notes, "первая\nвторая");
    desk.run(|deck| deck.set_notes(slide, "первая\nвторая!"));
    assert_eq!(open(&desk.save()).1.slides[1].notes, "первая\nвторая!");
    // Копия слайда получает заметки с их оформлением.
    desk.run(|deck| deck.set_notes(slide, "план"));
    let bold = with_part(&desk.save(), name.unwrap(), |body| {
        body.replace("<a:r><a:t>план", "<a:r><a:rPr b=\"1\"/><a:t>план")
    });
    let mut desk = Desk::new(&bold);
    desk.run(|deck| deck.duplicate_slide(slide));
    let saved = parts(&desk.save());
    let notes = saved
        .iter()
        .filter(|(name, _)| name.contains("notesSlides/notesSlide"));
    assert_eq!(
        notes.filter(|(_, body)| body.contains("b=\"1\"")).count(),
        2
    );
}

#[test]
fn impossible_places_and_looks_are_refused() {
    let mut desk = Desk::blank();
    let slide = second(&desk).id;
    let title = second(&desk).shapes[0].id;
    let far = Frame::new(i64::MIN, 0, 10, 10);
    let edit = desk.deck().set_frame(slide, title, far).unwrap();
    assert_eq!(
        desk.session.commit(edit).unwrap_err(),
        EditError::InvalidFrame
    );
    let own = Shape::new_table("Т", 2, 2, Frame::new(0, 0, 100 * POINT, 50 * POINT), "");
    let table = desk.run(|deck| deck.add_shape(slide, own)).shape.unwrap();
    let paint = |look: &mut ro_slides::shapes::Look| look.fill = Fill::Solid(Color::rgb([1, 2, 3]));
    let refused = desk.deck().set_look(slide, table, paint);
    assert!(matches!(refused, Err(EditError::NoLook(_))));
    let group = desk.run(|deck| deck.group_shapes(slide, &[title, table], "Группа"));
    let refused = desk.deck().set_look(slide, group.shape.unwrap(), |look| {
        look.line.fill = Fill::None
    });
    assert!(refused.is_ok());
    let refused = desk.deck().set_look(slide, group.shape.unwrap(), |look| {
        look.line.fill = Fill::Solid(Color::rgb([1, 2, 3]));
    });
    assert!(matches!(refused, Err(EditError::NoLook(_))));
}

#[test]
fn table_moves_with_its_placeholder() {
    let holder = "<p:ph idx=\"1\"/>";
    let rows = row(&[cell("", "а", ""), cell("", "б", "")]);
    let bytes = with_part(&Desk::blank().save(), SECOND, |body| {
        // Таблица занимает место текста, как после вставки в PowerPoint.
        let start = body.rfind("<p:sp>").unwrap();
        let end = body.rfind("</p:sp>").unwrap() + "</p:sp>".len();
        format!(
            "{}{}{}",
            &body[..start],
            grid(9, holder, "", 2, &rows),
            &body[end..]
        )
    });
    let desk = Desk::new(&bytes);
    let slide = second(&desk).id;
    for layout in 0..desk.deck().layouts.len() {
        let mut desk = Desk::new(&bytes);
        desk.run(|deck| deck.set_layout(slide, LayoutId(layout as u32)));
        let own = table(&desk, ShapeId(9));
        let frame = second(&desk).shape(ShapeId(9)).unwrap().frame;
        assert_eq!(own.widths.iter().sum::<i64>(), frame.width);
    }
}

#[test]
fn recordings_and_pictures_outside_the_file() {
    let picture = |id: u32, name: &str, blip: &str, media: &str| {
        format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvPicPr/><p:nvPr>{media}</p:nvPr></p:nvPicPr><p:blipFill><a:blip {blip}/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
             <p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"127000\" cy=\"127000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>"
        )
    };
    let shapes = [
        picture(
            9,
            "Ролик",
            "r:embed=\"rId50\"",
            "<a:videoFile r:link=\"rId51\"/>",
        ),
        picture(10, "Связь", "r:link=\"rId52\"", ""),
    ];
    let links = [
        ("rId50", "image", "ppt/media/image50.png", false),
        ("rId51", "video", "https://example.org/clip.mp4", true),
        ("rId52", "image", "https://example.org/photo.png", true),
    ];
    let desk = Desk::new(&related(&deck(&shapes.concat(), ""), &links));
    let slide = second(&desk).id;
    let clip = |id: u32| {
        let own = Selection::shape(slide, ShapeId(id));
        let file = |name: &str| desk.file.resource(name).map(<[u8]>::to_vec);
        desk.deck().clip(&own, &file).unwrap()
    };
    let mut other = Desk::blank();
    let target = other.deck().slides[0].id;
    let pasted = other.run(|deck| deck.paste_clip(Some(target), &clip(9), false));
    let saved = open(&other.save()).1;
    let track = saved
        .shape(target, pasted.shape.unwrap())
        .unwrap()
        .track
        .clone();
    let track = track.unwrap();
    assert!(track.is_external && track.resource == "https://example.org/clip.mp4");
    let refused = other.deck().paste_clip(Some(target), &clip(10), false);
    assert!(matches!(refused, Err(EditError::Foreign(_))));
}

/// Формула: новый вид для PowerPoint 2010 и запасная картинка.
fn formula() -> String {
    let own = |inner: &str| figure(9, "Формула", inner);
    format!(
        "<mc:AlternateContent {SPACES}><mc:Choice Requires=\"p14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        own("<a:p><a:r><a:t>x²</a:t></a:r></a:p>"),
        own("<a:p><a:r><a:t>x2</a:t></a:r></a:p>")
    )
}

#[test]
fn both_variants_of_a_formula_move_together() {
    let mut desk = Desk::new(&deck(&formula(), ""));
    let slide = second(&desk).id;
    let own = named(&desk, "Формула");
    assert_eq!(own.kind, ShapeKind::Unknown);
    let frame = Frame::new(50 * POINT, 60 * POINT, 200 * POINT, 50 * POINT);
    desk.run(|deck| deck.set_frame(slide, own.id, frame));
    let body = parts(&desk.save())[SECOND].clone();
    assert_eq!(
        body.matches("<a:off x=\"635000\" y=\"762000\"/>").count(),
        2
    );
    let copy = desk
        .run(|deck| deck.duplicate_shape(slide, own.id))
        .shape
        .unwrap();
    let body = parts(&desk.save())[SECOND].clone();
    let number = format!("<p:cNvPr id=\"{}\" name=\"Формула\"/>", copy.0);
    assert_eq!(body.matches(&number).count(), 2);
}

const DATA: &str = "ppt/diagrams/data1.xml";
const DRAWING: &str = "ppt/diagrams/drawing1.xml";

/// SmartArt: данные, готовый рисунок и ссылка на него в данных.
fn diagram(drawing: &str) -> Vec<u8> {
    let frame = format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"9\" name=\"Схема\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
         <p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1270000\" cy=\"1270000\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\">\
         <dgm:relIds xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" xmlns:r=\"{REL}\" r:dm=\"rId70\"/></a:graphicData></a:graphic></p:graphicFrame>"
    );
    let mut package = Package::open(deck(&frame, ""), Limits::default()).unwrap();
    let data = format!(
        "<dgm:dataModel xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><dgm:extLst><a:ext uri=\"x\">\
         <dsp:dataModelExt xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\" relId=\"{drawing}\"/></a:ext></dgm:extLst></dgm:dataModel>"
    );
    let shape = figure(1, "Блок", "<a:p><a:r><a:t>секрет</a:t></a:r></a:p>").replace("p:", "dsp:");
    let picture = format!(
        "<dsp:drawing xmlns:dsp=\"http://schemas.microsoft.com/office/drawing/2008/diagram\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><dsp:spTree><dsp:nvGrpSpPr/><dsp:grpSpPr/>{shape}</dsp:spTree></dsp:drawing>"
    );
    let kind = "application/vnd.openxmlformats-officedocument.drawingml.diagramData+xml";
    package.add_part(DATA, kind, data.into_bytes()).unwrap();
    let kind = "application/vnd.ms-office.drawingml.diagramDrawing+xml";
    package
        .add_part(DRAWING, kind, picture.into_bytes())
        .unwrap();
    let bytes = package.to_bytes().unwrap();
    let later = "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";
    let links = [
        ("rId50", "image", "ppt/media/image50.png", false),
        ("rId70", "diagramData", DATA, false),
        ("rId71", later, DRAWING, false),
    ];
    related(&bytes, &links)
}

#[test]
fn diagram_is_copied_and_removed_with_its_drawing() {
    let mut desk = Desk::new(&diagram("rId71"));
    let (first, slide) = (desk.deck().slides[0].id, second(&desk).id);
    let own = named(&desk, "Схема");
    assert!(own.preview.is_some());
    // На первом слайде те же номера отношений заняты другим.
    desk.run(|deck| {
        let frame = Frame::new(0, 0, 10 * POINT, 10 * POINT);
        deck.add_picture(first, "Рисунок", frame, png(), "")
    });
    let copy = desk.run(|deck| deck.paste_shapes(first, std::slice::from_ref(&own)));
    let saved = open(&desk.save()).1;
    let copy = saved.shape(first, copy.shape.unwrap()).unwrap().clone();
    assert!(copy.preview.is_some());
    // Удалённая схема не оставляет в файле свой текст.
    desk.run(|deck| deck.remove_shape(slide, own.id));
    desk.run(|deck| deck.remove_shape(first, copy.id));
    let left = parts(&desk.save());
    assert!(!left.values().any(|body| body.contains("секрет")));
    // Ссылка на картинку вместо рисунка не мешает открыть файл.
    let desk = Desk::new(&diagram("rId50"));
    assert!(named(&desk, "Схема").preview.is_none());
}

#[test]
fn unusual_numbers_and_namespaces_do_not_block_saving() {
    // Число анимации, которого не бывает.
    let broken = with_part(&sounding(), SECOND, |body| {
        body.replace("<p:strVal val=\"visible\"/>", "<p:fltVal val=\"NaN\"/>")
    });
    let mut desk = Desk::new(&broken);
    let first = desk.deck().slides[0].id;
    let title = desk.deck().slides[0].shapes[0].id;
    desk.run(|deck| deck.set_text((first, title), "Новый заголовок"));
    // Префикс DrawingML объявлен не в корне, а у каждого элемента.
    let space = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"";
    let bytes = with_part(&Desk::blank().save(), SECOND, |body| {
        let body = body.replace(&format!(" {space}"), "");
        let mut output = String::new();
        let mut rest = body.as_str();
        while let Some(at) = rest.find("<a:") {
            let end = at + rest[at..].find([' ', '>', '/']).unwrap();
            output += &format!("{} {space}", &rest[..end]);
            rest = &rest[end..];
        }
        output + rest
    });
    let mut desk = Desk::new(&bytes);
    let slide = second(&desk).id;
    let shape = Shape::text_box("Надпись", Frame::new(0, 0, 50 * POINT, 20 * POINT), "а");
    desk.run(|deck| deck.add_shape(slide, shape));
    // Символ, которого не бывает в XML, в текст не попадает.
    let title = second(&desk).shapes[0].id;
    desk.run(|deck| deck.set_text((slide, title), "За\u{1}головок"));
    assert_eq!(second(&desk).title(), "Заголовок");
}

#[test]
fn copy_of_a_web_of_parts_is_finite() {
    let mut package = Package::open(Desk::blank().save(), Limits::default()).unwrap();
    let name = |at: usize| format!("ppt/embeddings/part{at}.bin");
    const COUNT: usize = 30;
    for at in 0..COUNT {
        let kind = "application/octet-stream";
        package.add_part(&name(at), kind, vec![1]).unwrap();
    }
    let kind = format!("{REL}/package");
    for at in 0..COUNT - 1 {
        // Каждая часть восемь раз ссылается на следующую.
        for link in 0..8 {
            let id = format!("rId{link}");
            package
                .restore_relationship(&name(at), &id, &kind, &name(at + 1), false)
                .unwrap();
        }
    }
    package
        .restore_relationship(SECOND, "rId80", &kind, &name(0), false)
        .unwrap();
    let mut desk = Desk::new(&package.to_bytes().unwrap());
    let slide = second(&desk).id;
    desk.run(|deck| deck.duplicate_slide(slide));
    let count = parts(&desk.save()).len();
    // У каждой части есть файл отношений, копия удваивает и то и другое.
    assert!(count < 6 * COUNT, "{count}");
}

#[test]
fn merged_cells_keep_their_links() {
    let linked = |id: &str, text: &str| {
        let link = format!("<a:r><a:rPr><a:hlinkClick r:id=\"{id}\"/></a:rPr><a:t>{text}");
        cell("", text, "").replace(&format!("<a:r><a:t>{text}"), &link)
    };
    let rows = row(&[linked("rId60", "первый"), linked("rId61", "второй")]);
    let bytes = deck(&grid(9, "", "", 2, &rows), "");
    let links = [
        ("rId60", "hyperlink", "https://example.org/1", true),
        ("rId61", "hyperlink", "https://example.org/2", true),
    ];
    let mut desk = Desk::new(&related(&bytes, &links));
    let (slide, id) = (second(&desk).id, ShapeId(9));
    desk.run(|deck| deck.merge_cells(slide, id, (0, 0), (0, 1)));
    let own = open(&desk.save()).1.slides[1]
        .shape(id)
        .unwrap()
        .table
        .clone();
    let text = own.unwrap().rows[0].cells[0].text.clone();
    let links: Vec<Option<Link>> = text.iter().map(|line| line.runs[0].link.clone()).collect();
    let site = |at: u8| Some(Link::Address(format!("https://example.org/{at}")));
    assert_eq!(links, [site(1), site(2)]);
    let place = TextPlace {
        slide,
        shape: id,
        cell: Some((0, 0)),
    };
    let whole: TextSpan = desk.deck().whole(place).unwrap();
    assert_eq!(desk.deck().selected_text(place, &whole), "первый\nвторой");
}

/// Снимок со ссылкой и абзац, ссылка в котором стоит посреди строки.
fn referring() -> Vec<u8> {
    let line = "<a:p><a:r><a:t>см. </a:t></a:r><a:r><a:rPr><a:hlinkClick r:id=\"rId60\" action=\"ppaction://hlinksldjump\"/></a:rPr><a:t>слайд</a:t></a:r><a:r><a:t> далее</a:t></a:r></a:p>";
    let fill =
        "<a:blipFill><a:blip r:embed=\"rId50\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
    let photo = figure(10, "Фото", "<a:p/>");
    let photo = photo.replace("</a:prstGeom>", &format!("</a:prstGeom>{fill}"));
    let links = [
        ("rId50", "image", "ppt/media/image50.png", false),
        ("rId60", "slide", FIRST, false),
    ];
    let shapes = [figure(9, "Ссылка", line), photo].concat();
    related(&deck(&shapes, ""), &links)
}

#[test]
fn copy_does_not_depend_on_later_edits_of_its_source() {
    let slide = second(&Desk::new(&referring())).id;
    // Заметки пишут у оригинала уже после копирования слайда.
    let mut desk = Desk::blank();
    desk.run(|deck| deck.duplicate_slide(slide));
    desk.run(|deck| deck.set_notes(slide, "только оригинал"));
    let copy = desk.deck().slides[2].id;
    let notes = |desk: &Desk| -> Vec<String> {
        let saved = open(&desk.save()).1;
        saved
            .slides
            .iter()
            .map(|slide| slide.notes.clone())
            .collect()
    };
    assert_eq!(notes(&desk), ["", "только оригинал", ""]);
    desk.run(|deck| deck.set_notes(copy, "только копия"));
    assert_eq!(notes(&desk), ["", "только оригинал", "только копия"]);
    let mut desk = Desk::new(&desk.save());
    desk.run(|deck| deck.duplicate_slide(slide));
    desk.run(|deck| deck.set_notes(slide, "новое"));
    assert_eq!(
        notes(&desk),
        ["", "новое", "только оригинал", "только копия"]
    );
    // У оригинала удаляют то, что осталось у копии.
    for name in ["Ссылка", "Фото"] {
        let mut desk = Desk::new(&referring());
        let own = named(&desk, name);
        desk.run(|deck| deck.duplicate_slide(slide));
        desk.run(|deck| deck.remove_shape(slide, own.id));
        check_links(&desk.save());
        // Вырезанное вставляют на слайд ниже.
        let mut desk = Desk::new(&referring());
        let last = desk
            .run(|deck| deck.add_slide(Some(slide), LayoutId(1)))
            .slide;
        desk.run(|deck| deck.remove_shape(slide, own.id));
        desk.run(|deck| deck.paste_shapes(last, &[own]));
        check_links(&desk.save());
    }
}

#[test]
fn removed_slide_takes_a_link_from_the_middle_of_a_line() {
    let mut desk = Desk::new(&referring());
    let first = desk.deck().slides[0].id;
    desk.run(|deck| deck.remove_slide(first));
    let saved = open(&desk.save()).1;
    let own = saved.slides[0].shape(ShapeId(9)).unwrap().clone();
    assert_eq!(own.plain_text(), "см. слайд далее");
    let runs = own.text.unwrap().remove(0).runs;
    assert!(runs.iter().all(|run| run.link.is_none()));
}

#[test]
fn comments_stay_with_their_slide() {
    let kind = "http://schemas.microsoft.com/office/2018/10/relationships/comments";
    let tail = "<p:extLst><p:ext uri=\"{6950BFC3-D8DA-4A85-94F7-54DA5524770B}\"><p188:commentRel xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\" r:id=\"rId90\"/></p:ext></p:extLst>";
    let mut package = Package::open(deck("", tail), Limits::default()).unwrap();
    let name = "ppt/comments/modernComment_100_0.xml";
    let body =
        "<p188:cmLst xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\"/>";
    package
        .add_part(
            name,
            "application/vnd.ms-powerpoint.comments+xml",
            body.as_bytes().to_vec(),
        )
        .unwrap();
    package
        .restore_relationship(SECOND, "rId90", kind, name, false)
        .unwrap();
    let mut desk = Desk::new(&package.to_bytes().unwrap());
    let slide = second(&desk).id;
    desk.run(|deck| deck.duplicate_slide(slide));
    check_links(&desk.save());
    let saved = parts(&desk.save());
    let known = saved
        .iter()
        .filter(|(name, _)| name.starts_with("ppt/slides/slide"));
    assert_eq!(
        known
            .filter(|(_, body)| body.contains("commentRel"))
            .count(),
        1
    );
}

#[test]
fn new_group_keeps_its_fill_and_shadow() {
    let mut desk = Desk::blank();
    let slide = second(&desk).id;
    let ids: Vec<ShapeId> = second(&desk).shapes.iter().map(|shape| shape.id).collect();
    let group = desk.run(|deck| deck.group_shapes(slide, &ids, "Группа"));
    let group = group.shape.unwrap();
    let paint = |look: &mut ro_slides::shapes::Look| {
        look.fill = Fill::Solid(Color::theme(Slot::Accent2));
        look.effects.shadow = Some(ro_slides::shapes::Shadow::soft());
    };
    desk.run(|deck| deck.set_look(slide, group, paint));
    let clip = desk.deck().clip(&Selection::shape(slide, group), &|_| None);
    let mut other = Desk::blank();
    let target = second(&other).id;
    let pasted = other.run(|deck| deck.paste_clip(Some(target), &clip.unwrap(), false));
    let saved = open(&other.save()).1;
    let own = saved.shape(target, pasted.shape.unwrap()).unwrap();
    assert!(own.look.effects.shadow.is_some() && !own.look.fill.is_none());
}

#[test]
fn sound_refers_to_the_new_number_of_its_effect() {
    let mut desk = Desk::new(&sounding());
    let slide = second(&desk).id;
    let title = second(&desk).shapes[0].id;
    // Новый эффект впереди сдвигает номера узлов времени.
    let fade = Preset::by_code("fade").unwrap();
    desk.run(|deck| deck.add_effect(slide, &[title], fade, None, false));
    desk.run(|deck| deck.move_effect(slide, 1, 0));
    let shift = |effect: &mut ro_slides::Effect| effect.actions[1].accelerate = 50_000;
    desk.run(|deck| deck.change_effect(slide, 1, shift));
    let body = parts(&desk.save())[SECOND].clone();
    let after = |text: &str, from: usize| -> String {
        let at = body[from..].find(text).unwrap() + from + text.len();
        body[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect()
    };
    let effect = body.rfind("presetClass=").unwrap();
    let start = body[..effect].rfind("<p:cTn").unwrap();
    assert_eq!(after("id=\"", start), after("<p:tn val=\"", effect));
}

#[test]
fn field_is_not_torn_from_its_cell() {
    let date = "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id=\"{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}\" type=\"datetime1\"><a:t>21.12.2026</a:t></a:fld></a:p></a:txBody><a:tcPr/></a:tc>";
    let rows = row(&[cell("", "а", ""), date.to_owned(), cell("", "в", "")]);
    let mut desk = Desk::new(&deck(&grid(9, "", "", 3, &rows), ""));
    let (slide, id) = (second(&desk).id, ShapeId(9));
    let refused = desk.deck().merge_cells(slide, id, (0, 0), (0, 1));
    assert!(matches!(refused, Err(EditError::Locked(text)) if text == "21.12.2026"));
    // В первой ячейке поле остаётся на своём месте.
    desk.run(|deck| deck.merge_cells(slide, id, (0, 1), (0, 2)));
    assert_eq!(table(&desk, id).plain()[0][1], "21.12.2026\nв");
}

#[test]
fn layout_keeps_row_heights_and_places_without_a_pair() {
    let rows = row(&[cell("", "а", "")]).repeat(2);
    let footer = figure(11, "Номер", "<a:p><a:r><a:t>7</a:t></a:r></a:p>");
    let footer = footer.replace(
        "<p:nvPr/>",
        "<p:nvPr><p:ph type=\"sldNum\" idx=\"99\"/></p:nvPr>",
    );
    let bytes = with_part(&Desk::blank().save(), SECOND, |body| {
        let start = body.rfind("<p:sp>").unwrap();
        let end = body.rfind("</p:sp>").unwrap() + "</p:sp>".len();
        let own = grid(9, "<p:ph idx=\"1\"/>", "", 1, &rows);
        let own = own.replace("cy=\"1112520\"", "cy=\"3000000\"");
        format!("{}{own}{footer}{}", &body[..start], &body[end..])
    });
    let slide = second(&Desk::new(&bytes)).id;
    for layout in 0..Desk::new(&bytes).deck().layouts.len() {
        let mut desk = Desk::new(&bytes);
        desk.run(|deck| deck.set_layout(slide, LayoutId(layout as u32)));
        let heights: Vec<i64> = table(&desk, ShapeId(9))
            .rows
            .iter()
            .map(|row| row.height)
            .collect();
        assert_eq!(heights, [370_840; 2]);
        assert!(second(&desk).shape(ShapeId(11)).unwrap().frame.width > 0);
    }
}

#[test]
fn text_body_without_paragraphs_accepts_text() {
    let mut desk = Desk::new(&deck(&figure(9, "Пусто", ""), ""));
    let (slide, id) = (second(&desk).id, ShapeId(9));
    desk.run(|deck| deck.set_text((slide, id), "раз\nдва"));
    let saved = open(&desk.save()).1;
    assert_eq!(saved.slides[1].shape(id).unwrap().plain_text(), "раз\nдва");
}

/// PowerPoint 2007 держит картинку внедрённого объекта не в слайде, а в
/// соседней части VML.
#[test]
fn picture_of_an_old_object_is_found_in_the_drawing_nearby() {
    const NEARBY: &str = "ppt/drawings/vmlDrawing1.vml";
    let object = |spid: &str| {
        let frame = format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"9\" name=\"Объект\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
             <p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1270000\" cy=\"635000\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/presentationml/2006/ole\">\
             <p:oleObj spid=\"{spid}\" name=\"Рисунок\" imgW=\"1\" imgH=\"1\" progId=\"\"><p:embed/></p:oleObj></a:graphicData></a:graphic></p:graphicFrame>"
        );
        let mut package = Package::open(deck(&frame, ""), Limits::default()).unwrap();
        let drawing = "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\">\
             <v:shape id=\"_x0000_s1\"><v:imagedata o:relid=\"rId2\"/></v:shape><v:shape id=\"_x0000_s2\"><v:imagedata o:relid=\"rId1\"/></v:shape></xml>";
        let kind = "application/vnd.openxmlformats-officedocument.vmlDrawing";
        let body = drawing.as_bytes().to_vec();
        package.add_part(NEARBY, kind, body).unwrap();
        for (id, name) in [("rId1", "own"), ("rId2", "other")] {
            let name = format!("ppt/media/{name}.png");
            package.add_media(&name, "image/png", png().bytes).unwrap();
            let kind = format!("{REL}/image");
            package
                .restore_relationship(NEARBY, id, &kind, &name, false)
                .unwrap();
        }
        let bytes = package.to_bytes().unwrap();
        related(&bytes, &[("rId70", "vmlDrawing", NEARBY, false)])
    };
    let source = object("_x0000_s2");
    let desk = Desk::new(&source);
    let own = named(&desk, "Объект");
    let shapes = &own.preview.as_ref().unwrap().shapes;
    assert_eq!(shapes[0].resource.as_deref(), Some("ppt/media/own.png"));
    assert_eq!(shapes[0].frame, own.frame);
    assert_eq!(desk.save(), source);
    // Без своей фигуры объект остаётся рамкой.
    let desk = Desk::new(&object("_x0000_s3"));
    assert!(named(&desk, "Объект").preview.is_none());
}
