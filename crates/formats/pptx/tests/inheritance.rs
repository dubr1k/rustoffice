//! Заполнители макетов PowerPoint и наследование от образца.

mod desk;

use desk::{Desk, check_links, parts, with_part};
use ro_slides::EMU_PER_POINT;

const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const FIRST: &str = "ppt/slides/slide1.xml";

#[test]
fn verification_rejects_lost_color_maps() {
    let source = Desk::blank().save();
    let desk = Desk::new(&source);
    let mut deck = desk.deck().clone();
    let mut map = deck.masters[0].theme.map;
    map.swap(0, 1);
    deck.slides[0].map = Some(map);
    assert!(matches!(
        desk.file.write(&deck),
        Err(ro_pptx::PptxError::Verification { slide: 1 })
    ));
    let mut deck = desk.deck().clone();
    let layout = &mut std::sync::Arc::make_mut(&mut deck.layouts)[0];
    layout.page.map = Some(map);
    layout.settle();
    assert!(matches!(
        desk.file.write(&deck),
        Err(ro_pptx::PptxError::Pages)
    ));
    assert_eq!(desk.save(), source);
}

#[test]
fn omitted_index_matches_zero_and_keeps_following_the_layout() {
    // У макета номер опущен, слайд указывает его явно, без типа заполнителя.
    let bytes = with_part(&Desk::blank().save(), FIRST, |body| {
        body.replace("type=\"ctrTitle\"", "idx=\"0\"")
    });
    let mut desk = Desk::new(&bytes);
    let page = &desk.deck().layouts[0].page;
    let (layout, title) = (page.id, page.shapes[0].id);
    let frame = page.shapes[0].frame;
    let original = &desk.deck().slides[0].shapes[0];
    assert_eq!(original.frame, frame);
    assert_eq!(original.levels[0].style.centipoints, Some(6000));
    desk.run(|deck| deck.move_shape(layout, title, EMU_PER_POINT, 0));
    let saved = desk.save();
    check_links(&saved);
    let copy = Desk::new(&saved);
    assert_eq!(
        copy.deck().slides[0].shapes[0].frame,
        frame.offset(EMU_PER_POINT, 0)
    );
    let (old, new) = (parts(&bytes), parts(&saved));
    assert_ne!(old[LAYOUT], new[LAYOUT]);
    for name in [FIRST, MASTER, "ppt/theme/theme1.xml"] {
        assert_eq!(old[name], new[name], "{name}");
    }
    assert!(desk.session.undo());
    assert_eq!(desk.save(), bytes);
}

#[test]
fn moving_master_keeps_local_frames_and_the_color_override() {
    let colors = "<a:overrideClrMapping bg1=\"dk1\" tx1=\"lt1\" bg2=\"lt2\" tx2=\"dk2\" \
        accent1=\"accent2\" accent2=\"accent1\" accent3=\"accent3\" accent4=\"accent4\" \
        accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";
    let second = "ppt/slides/slide2.xml";
    let bytes = with_part(&Desk::blank().save(), second, |body| {
        body.replace("<a:masterClrMapping/>", colors)
    });
    let mut desk = Desk::new(&bytes);
    let deck = desk.deck();
    let page = &deck.masters[0].page;
    let (master, shape) = (page.id, page.title_shape().unwrap().id);
    let first = deck.slides[0].title_shape().unwrap().frame;
    let previous = deck.slides[1].title_shape().unwrap().frame;
    let map = deck.theme(&deck.slides[1]).map;
    assert_ne!(map, deck.masters[0].theme.map);
    desk.run(|deck| deck.move_shape(master, shape, 0, EMU_PER_POINT));
    let saved = desk.save();
    let copy = Desk::new(&saved);
    let deck = copy.deck();
    assert_eq!(deck.slides[0].title_shape().unwrap().frame, first);
    assert_eq!(
        deck.slides[1].title_shape().unwrap().frame,
        previous.offset(0, EMU_PER_POINT)
    );
    assert_eq!(deck.theme(&deck.slides[1]).map, map);
    let (old, new) = (parts(&bytes), parts(&saved));
    assert_ne!(old[MASTER], new[MASTER]);
    for (name, body) in old {
        if name != MASTER {
            assert_eq!(body, new[&name], "{name}");
        }
    }
}
