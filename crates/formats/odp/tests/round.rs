//! Презентация OpenDocument читается так, как её видит LibreOffice, и
//! возвращается без потерь.

use ro_codecs::Limits;
use ro_odf::{OdfFile, Scope};
use ro_slides::shapes::{ColorChange, Dash, Fill, Geometry, Theme};
use ro_slides::{
    Align, Bullet, Direction, Link, Placeholder, Presentation, Shape, ShapeKind, SlideId, TabKind,
    TabStop, Tabs, TransitionKind,
};

const NAMES: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
    xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
    xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
    xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
    xmlns:d=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
    xmlns:presentation=\"urn:oasis:names:tc:opendocument:xmlns:presentation:1.0\" \
    xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" \
    xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" \
    xmlns:smil=\"urn:oasis:names:tc:opendocument:xmlns:smil-compatible:1.0\" \
    xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"";

/// Презентация из одного файла. Префикс рисунков нарочно не обычный.
fn sample() -> Presentation {
    let text = format!(
        r##"<?xml version="1.0"?><office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.presentation">
<office:styles>
<d:stroke-dash d:name="Dash" d:style="rect" d:dots1="1" d:dots1-length="400%" d:distance="300%"/>
<style:style style:name="standard" style:family="graphic"><style:graphic-properties d:stroke="solid" svg:stroke-width="1pt" svg:stroke-color="#112233" d:fill="solid" d:fill-color="#729fcf"/><style:text-properties fo:font-size="18pt"/></style:style>
<style:style style:name="Plain-background" style:family="presentation"><style:graphic-properties d:stroke="none" d:fill="solid" d:fill-color="#336699"/></style:style>
<style:style style:name="Plain-title" style:family="presentation"><style:graphic-properties d:stroke="none" d:fill="none"/><style:paragraph-properties fo:text-align="center"/><style:text-properties fo:font-size="44pt"/></style:style>
<style:style style:name="Plain-outline1" style:family="presentation"><style:graphic-properties d:stroke="none" d:fill="none"><text:list-style style:name="Plain-outline1"><text:list-level-style-bullet text:level="1" text:bullet-char="●"><style:list-level-properties text:space-before="0.3cm" text:min-label-width="0.9cm"/></text:list-level-style-bullet><text:list-level-style-bullet text:level="2" text:bullet-char="–"><style:list-level-properties text:space-before="1.5cm" text:min-label-width="0.9cm"/></text:list-level-style-bullet></text:list-style></style:graphic-properties><style:text-properties fo:font-size="32pt"/></style:style>
<style:style style:name="Plain-outline2" style:family="presentation" style:parent-style-name="Plain-outline1"><style:text-properties fo:font-size="28pt"/></style:style>
</office:styles>
<office:automatic-styles>
<style:page-layout style:name="PM1"><style:page-layout-properties fo:page-width="25.4cm" fo:page-height="19.05cm"/></style:page-layout>
<style:style style:name="dp1" style:family="drawing-page"><style:drawing-page-properties presentation:display-footer="true" presentation:display-page-number="true" presentation:transition-speed="fast" smil:type="pushWipe" smil:subtype="fromRight"/></style:style>
<style:style style:name="dp2" style:family="drawing-page"><style:drawing-page-properties presentation:visibility="hidden" d:fill="solid" d:fill-color="#ffeecc"/></style:style>
<style:style style:name="pr1" style:family="presentation" style:parent-style-name="Plain-title"/>
<style:style style:name="pr2" style:family="presentation" style:parent-style-name="Plain-outline1"/>
<style:style style:name="gr1" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties d:stroke="dash" d:stroke-dash="Dash" d:opacity="40%"/></style:style>
<style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
</office:automatic-styles>
<office:master-styles><style:master-page style:name="Plain" style:page-layout-name="PM1">
<d:frame presentation:style-name="Plain-title" svg:x="1cm" svg:y="1cm" svg:width="23cm" svg:height="3cm" presentation:class="title"><d:text-box/></d:frame>
<d:frame presentation:style-name="Plain-outline1" svg:x="1cm" svg:y="5cm" svg:width="23cm" svg:height="12cm" presentation:class="outline"><d:text-box/></d:frame>
<d:frame svg:x="1cm" svg:y="17cm" svg:width="8cm" svg:height="1cm" presentation:class="footer"><d:text-box><text:p><presentation:footer/></text:p></d:text-box></d:frame>
<d:frame svg:x="20cm" svg:y="17cm" svg:width="4cm" svg:height="1cm" presentation:class="page-number"><d:text-box><text:p><text:page-number>1</text:page-number></text:p></d:text-box></d:frame>
</style:master-page></office:master-styles>
<office:body><office:presentation>
<presentation:footer-decl presentation:name="ftr1">Подвал</presentation:footer-decl>
<d:page d:name="Первый" d:style-name="dp1" d:master-page-name="Plain" presentation:use-footer-name="ftr1">
<d:frame presentation:style-name="pr1" svg:x="1cm" svg:y="1cm" svg:width="23cm" svg:height="3cm" presentation:class="title"><d:text-box><text:p>Заголовок</text:p></d:text-box></d:frame>
<d:frame presentation:style-name="pr2" svg:x="1cm" svg:y="5cm" svg:width="23cm" svg:height="6cm" presentation:class="outline"><d:text-box><text:list><text:list-item><text:p>один <text:span text:style-name="T1">жирный</text:span></text:p><text:list><text:list-item><text:p>вложенный</text:p></text:list-item></text:list></text:list-item></text:list></d:text-box></d:frame>
<d:custom-shape d:style-name="gr1" d:name="Фигура" svg:width="4cm" svg:height="2cm" d:transform="rotate (-1.5707963267949) translate (12cm 12cm)"><text:p>текст<text:line-break/>ниже</text:p><d:enhanced-geometry d:type="ooxml-roundRect" d:modifiers="25000" d:enhanced-path="M 0 0 N"/></d:custom-shape>
<d:line svg:x1="10cm" svg:y1="12cm" svg:x2="5cm" svg:y2="14cm" d:style-name="gr1"/>
<d:a xlink:href="#Второй"><d:rect d:style-name="gr1" svg:x="1cm" svg:y="12cm" svg:width="2cm" svg:height="2cm"/></d:a>
<presentation:notes><d:frame presentation:class="notes"><d:text-box><text:p>заметка  1</text:p></d:text-box></d:frame></presentation:notes>
<office:annotation svg:x="1cm" svg:y="1cm"><dc:creator>А</dc:creator><dc:date>2026-12-22T10:00:00.5</dc:date><text:p>примечание</text:p></office:annotation>
</d:page>
<d:page d:name="Второй" d:style-name="dp2" d:master-page-name="Plain">
<d:frame svg:x="1cm" svg:y="5cm" svg:width="8cm" svg:height="2cm"><table:table><table:table-column table:number-columns-repeated="2"/><table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>шапка</text:p></table:table-cell><table:covered-table-cell/></table:table-row><table:table-row><table:table-cell><text:p>а</text:p></table:table-cell><table:table-cell><text:p>б</text:p></table:table-cell></table:table-row></table:table></d:frame>
<d:polygon svg:x="1cm" svg:y="8cm" svg:width="2cm" svg:height="2cm" svg:viewBox="0 0 100 100" d:points="0,100 50,0 100,100"/>
</d:page>
</office:presentation></office:body></office:document>"##
    );
    let file = OdfFile::open(text.into_bytes(), Limits::default()).unwrap();
    let (deck, notices) = ro_odp::read(&file).unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    deck
}

fn check(deck: &Presentation) {
    assert_eq!((deck.width, deck.height), (9_144_000, 6_858_000));
    let [first, second] = &deck.slides[..] else {
        panic!("ожидались два слайда");
    };
    assert_eq!(first.title(), "Заголовок");
    assert_eq!(first.notes.split_whitespace().count(), 2);
    let transition = first.transition.as_ref().unwrap();
    assert_eq!(transition.kind, Some(TransitionKind::Push(Direction::Left)));
    let texts: Vec<_> = first.shapes.iter().map(Shape::plain_text).collect();
    assert!(
        texts.contains(&"один жирный\nвложенный".to_owned()),
        "{texts:?}"
    );
    let holder = |kind: Placeholder| {
        let mut all = first.shapes.iter();
        all.find(|shape| shape.placeholder() == Some(kind)).unwrap()
    };
    assert_eq!(holder(Placeholder::Footer).plain_text(), "Подвал");
    let body = holder(Placeholder::Body).text.as_ref().unwrap();
    assert_eq!((body[0].level, body[1].level), (0, 1));
    assert_eq!(body[0].runs.last().unwrap().style.bold, Some(true));
    // Вид уровня остаётся у макета.
    assert_eq!(body[0].bullet, None);
    let layout = &deck.layouts[first.layout.0 as usize];
    // Фон образца LibreOffice держит в общем стиле и другого не видит.
    let Some(Fill::Solid(color)) = layout.page.background.as_ref().map(|own| &own.fill) else {
        panic!("у образца пропал фон");
    };
    assert_eq!(color.resolve(&Theme::default())[..3], [0x33, 0x66, 0x99]);
    let mut holders = layout.page.shapes.iter();
    let outline = holders.find(|shape| shape.placeholder() == Some(Placeholder::Body));
    let level = &outline.unwrap().body.levels[0];
    assert_eq!(level.bullet, Some(Some(Bullet::Text("●".to_owned()))));
    assert_eq!(level.margin, Some(432_000));

    let figure = first.shapes.iter().find(|shape| shape.name == "Фигура");
    let figure = figure.unwrap();
    assert_eq!(figure.frame.rotation, 5_400_000);
    assert_eq!(figure.geometry.name(), Some("roundRect"));
    assert_eq!(figure.look.line.dash, Dash::Dash);
    let Fill::Solid(color) = &figure.look.fill else {
        panic!("ожидалась сплошная заливка");
    };
    assert_eq!(color.changes[0].kind, ColorChange::Alpha);
    let line = first
        .shapes
        .iter()
        .find(|shape| shape.kind == ShapeKind::Line);
    assert_eq!(line.unwrap().frame.flips, (true, false));
    let link = first.shapes.iter().find_map(|shape| shape.link.clone());
    assert_eq!(link, Some(Link::Slide(SlideId(257))));
    assert_eq!(first.comments[0].thread.remark.text, "примечание");

    assert!(second.hidden && second.background.is_some());
    let table = second.shapes.iter().find_map(|shape| shape.table.as_ref());
    let table = table.unwrap();
    assert_eq!(table.rows[0].cells[0].span, (2, 1));
    assert!(table.rows[0].cells[1].is_covered);
    assert_eq!(table.plain()[1], ["а", "б"]);
    let mut shapes = second.shapes.iter();
    assert!(shapes.any(|shape| matches!(shape.geometry, Geometry::Custom(_))));
}

#[test]
fn a_presentation_is_read() {
    let deck = sample();
    check(&deck);
    let title = deck.slides[0].title_shape().unwrap();
    let line = &title.text.as_ref().unwrap()[0];
    assert_eq!(line.align, None);
    let layout = &deck.layouts[0].page.shapes[0];
    assert_eq!(layout.body.levels[0].align, Some(Align::Center));
    assert_eq!(layout.body.levels[0].style.centipoints, Some(4400));
}

#[test]
fn a_presentation_survives_writing() {
    let mut deck = sample();
    // Уровни фигур заполняет файл PPTX, здесь их ставит сам тест.
    let layouts = std::sync::Arc::make_mut(&mut deck.layouts);
    for layout in layouts.iter_mut() {
        for shape in &mut layout.page.shapes {
            shape.inherit(&ro_slides::Inherited::default());
        }
        layout.settle();
    }
    let known = deck.clone();
    for slide in &mut deck.slides {
        for shape in &mut slide.shapes {
            let key = shape.holder.clone();
            shape.inherit(&known.inherited(slide.layout, key.as_ref()));
        }
    }
    // Позиции считаются от края текста, а в файле — от отступа абзаца.
    let stop = |at, kind| TabStop { at, kind };
    let tabs = Tabs {
        step: None,
        stops: Some(vec![
            stop(1_440_000, TabKind::Start),
            stop(2_880_000, TabKind::Decimal),
        ]),
    };
    let title = deck.slides[0].shapes.iter_mut().find_map(|shape| {
        let is_title = shape.holder.as_ref()?.family() == "title";
        shape.text.as_mut().filter(|_| is_title)
    });
    let title = title.unwrap();
    // Маркер из символьного шрифта и пустая строка, у которой маркера нет.
    let mut marked = title[0].clone();
    marked.bullet = Some(Some(Bullet::Text("l".to_owned())));
    marked.marker.font = Some(Some("Wingdings".to_owned()));
    let mut empty = marked.clone();
    empty.runs.clear();
    let mut counted = marked.clone();
    counted.bullet = Some(Some(Bullet::Number("%.".into())));
    title.extend([marked, empty.clone(), counted.clone(), empty, counted]);
    let line = &mut title[0];
    (line.margin, line.tabs) = (Some(360_000), tabs.clone());
    let limits = Limits::default();
    let (bytes, _) = ro_odp::write(&deck, &|_| None, &limits).unwrap();
    let file = OdfFile::open(bytes, limits).unwrap();
    let mut common = file
        .styles
        .lineage(Scope::Common, "presentation", "Plain-background");
    let common = &common.next().unwrap().groups["graphic"];
    assert_eq!(common["draw:fill-color"], "#336699");
    let (again, _) = ro_odp::read(&file).unwrap();
    let title = again.slides[0].title_shape().unwrap();
    let text = title.text.as_ref().unwrap();
    assert_eq!(text[1].bullet, Some(Some(Bullet::Text("l".to_owned()))));
    assert_eq!(text[2].bullet.clone().flatten(), None);
    assert_eq!(text[0].tabs.stops, tabs.stops);
    // Пустая строка нумерацию не прерывает.
    let start = |at: usize| match &text[at].bullet {
        Some(Some(Bullet::Number(own))) => own.start,
        own => panic!("ожидался номер, а не {own:?}"),
    };
    assert_eq!((start(3), start(5)), (1, 2));
    let mut again = again.clone();
    let title = again.slides[0].shapes.iter_mut().find_map(|shape| {
        let is_title = shape.holder.as_ref()?.family() == "title";
        shape.text.as_mut().filter(|_| is_title)
    });
    title.unwrap().truncate(1);
    check(&again);
}

fn with_shows(settings: &str) -> (Presentation, Vec<ro_i18n::Phrase>) {
    let xml = format!(
        r#"<office:document {NAMES} office:mimetype="application/vnd.oasis.opendocument.presentation">
    <office:body><office:presentation>
        <d:page d:name="Начало"/><d:page d:name="Конец &amp; вопросы"/>
        {settings}
    </office:presentation></office:body></office:document>"#
    );
    let file = OdfFile::open(xml.into_bytes(), Limits::default()).unwrap();
    ro_odp::read(&file).unwrap()
}

#[test]
fn edit_show_with_named_pages_and_repeated_stops() {
    let (deck, notices) = with_shows(
        r#"
        <presentation:settings presentation:show="Обзор &amp; итоги" presentation:endless="true" presentation:force-manual="true">
        <presentation:show presentation:name="Только начало" presentation:pages="Начало"/>
        <presentation:show presentation:name="Обзор &amp; итоги" presentation:pages="Конец &amp; вопросы,Начало,Конец &amp; вопросы"/>
        </presentation:settings>"#,
    );
    assert!(notices.is_empty(), "{notices:?}");
    assert!(deck.show_options.loops);
    assert!(!deck.show_options.uses_timings);
    let id = deck.show_options.custom.unwrap();
    let show = deck.custom_show(id).unwrap();
    assert_eq!(show.name, "Обзор & итоги");
    assert_eq!(show.slides, [SlideId(257), SlideId(256), SlideId(257)]);
    let limits = Limits::default();
    let mut session = ro_slides::SlidesSession::new(deck.clone());
    let edit = deck
        .change_custom_show(
            id,
            Some("Итоги <2>"),
            Some(&[SlideId(256), SlideId(257), SlideId(256)]),
        )
        .unwrap();
    session.commit(edit).unwrap();
    let (bytes, _) = ro_odp::write(session.model(), &|_| None, &limits).unwrap();
    let file = OdfFile::open(bytes, limits).unwrap();
    let (again, _) = ro_odp::read(&file).unwrap();
    assert_eq!(again.show_options, deck.show_options);
    assert_eq!(again.custom_shows, session.model().custom_shows);
    assert!(session.undo());
    assert_eq!(session.model().custom_shows, deck.custom_shows);
}

#[test]
fn bad_show_references_never_pick_another_page() {
    let (deck, notices) = with_shows(
        r#"
        <presentation:settings presentation:show="Неизвестный">
        <presentation:show presentation:name="Исправный" presentation:pages="Начало"/>
        <presentation:show presentation:name="Неизвестный" presentation:pages="Начало,Нет"/>
        <presentation:show presentation:name="Повтор" presentation:pages="Начало"/>
        <presentation:show presentation:name="повтор" presentation:pages="Конец &amp; вопросы"/>
        </presentation:settings>"#,
    );
    assert!(!notices.is_empty());
    assert_eq!(deck.show_options.custom, None);
    assert_eq!(deck.custom_shows.len(), 1);
    assert_eq!(deck.custom_shows[0].name, "Исправный");
}

#[test]
fn transition_uses_the_timing_of_this_page_not_another_shape_or_slide() {
    let source = format!(
        r#"<office:document {NAMES} xmlns:anim="urn:oasis:names:tc:opendocument:xmlns:animation:1.0" office:mimetype="application/vnd.oasis.opendocument.presentation">
<office:automatic-styles>
 <style:style style:name="dp" style:family="drawing-page"><style:drawing-page-properties presentation:transition-speed="fast" smil:type="pushWipe" smil:subtype="fromRight"/></style:style>
</office:automatic-styles>
<office:body><office:presentation>
 <d:page d:name="А" xml:id="id1" d:style-name="dp">
  <anim:par presentation:node-type="timing-root">
   <anim:par smil:begin="id2.begin"><anim:transitionFilter smil:dur="5s" smil:type="pushWipe"/></anim:par>
   <anim:par smil:begin="id1.begin"><anim:transitionFilter smil:dur="0.75s" smil:type="pushWipe" smil:subtype="fromRight"/></anim:par>
  </anim:par>
 </d:page>
 <d:page d:name="Б" d:id="id2" d:style-name="dp">
  <anim:par presentation:node-type="timing-root">
   <anim:par smil:begin="id2.begin"><anim:transitionFilter smil:dur="9s" smil:targetElement="figure" smil:type="pushWipe"/></anim:par>
  </anim:par>
 </d:page>
</office:presentation></office:body></office:document>"#
    );
    let limits = Limits::default();
    let file = OdfFile::open(source.into_bytes(), limits).unwrap();
    let (deck, _) = ro_odp::read(&file).unwrap();
    let time = |deck: &Presentation, index: usize| {
        deck.slides[index].transition.as_ref().unwrap().duration
    };
    assert_eq!(time(&deck, 0), 750);
    assert_eq!(time(&deck, 1), 500);
    let mut session = ro_slides::SlidesSession::new(deck.clone());
    let mut own = deck.slides[0].transition.clone().unwrap();
    own.duration = 950;
    session
        .commit(
            deck.set_transition(deck.slides[0].id, Some(own), false)
                .unwrap(),
        )
        .unwrap();
    let (bytes, _) = ro_odp::write(session.model(), &|_| None, &limits).unwrap();
    let file = OdfFile::open(bytes, limits).unwrap();
    let part = &file.content;
    let times: Vec<String> = part
        .descendants(part.root())
        .filter(|node| part.is(*node, "anim:transitionFilter"))
        .filter_map(|node| part.attribute(node, "smil:dur"))
        .collect();
    assert_eq!(times, ["0.95s", "0.5s"]);
    let copy = ro_odp::read(&file).unwrap().0;
    assert_eq!(time(&copy, 0), 950);
    assert_eq!(time(&copy, 1), 500);
    assert!(session.undo());
    assert_eq!(session.model(), &deck);
}

#[test]
fn automatic_date_is_marked_as_fixed_in_the_copy() {
    let mut deck = sample();
    let mut date = ro_slides::TextParagraph::plain("25.12.1999");
    date.runs[0].date_format = Some(0);
    deck.slides[0].shapes[0].text = Some(vec![date]);
    let limits = Limits::default();
    let (bytes, notes) = ro_odp::write(&deck, &|_| None, &limits).unwrap();
    assert!(notes.iter().any(|note| note.russian.contains("дата")));
    let file = OdfFile::open(bytes, limits).unwrap();
    let again = ro_odp::read(&file).unwrap().0;
    assert_eq!(again.slides[0].shapes[0].plain_text(), "25.12.1999");
}
