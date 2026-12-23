//! Секции в `presentation.xml`: чтение, запись и сохранность незнакомого.

mod desk;

use desk::{Desk, check_links, open, parts, sample, with_part};
use ro_slides::{Presentation, SlideId};

const MAIN: &str = "ppt/presentation.xml";
const REST: &str = "Секция по умолчанию";
const A: &str = "{11111111-1111-4111-8111-111111111111}";
const B: &str = "{22222222-2222-4222-8222-222222222222}";
const OPEN: &str = "<p:ext uri=\"{521415D9-36F7-43E2-AB2F-B90AF26B5E84}\"><x:sectionLst xmlns:x=\"http://schemas.microsoft.com/office/powerpoint/2010/main\">";
const FOREIGN: &str = "<p:ext uri=\"{ABCDEF01-0000-4000-8000-000000000000}\"><z:own xmlns:z=\"urn:z\" z:a=\"1\"/></p:ext>";

/// Презентация из `count` слайдов, секции которой описаны как в чужом файле.
fn sectioned(count: usize, sections: &str) -> Vec<u8> {
    let mut desk = Desk::blank();
    while desk.deck().slides.len() < count {
        let last = desk.deck().slides.last().unwrap().id;
        desk.run(|deck| deck.duplicate_slide(last));
    }
    with_part(&desk.save(), MAIN, |body| {
        let list = format!("<p:extLst>{FOREIGN}{OPEN}{sections}</x:sectionLst></p:ext></p:extLst>");
        body.replace("</p:presentation>", &format!("{list}</p:presentation>"))
    })
}

fn section(name: &str, id: &str, more: &str, slides: &[u32], tail: &str) -> String {
    let slides: String = slides
        .iter()
        .map(|id| format!("<x:sldId id=\"{id}\"/>"))
        .collect();
    format!(
        "<x:section name=\"{name}\" id=\"{id}\"{more}><x:sldIdLst>{slides}</x:sldIdLst>{tail}</x:section>"
    )
}

fn show(deck: &Presentation) -> Vec<String> {
    let all = deck.sections.iter().enumerate();
    all.map(|(index, section)| {
        let slides = &deck.slides[deck.section_range(index).unwrap()];
        let ids: Vec<String> = slides.iter().map(|slide| slide.id.0.to_string()).collect();
        format!("{}: {}", section.name, ids.join(" "))
    })
    .collect()
}

#[test]
fn sections_are_added_to_a_file_and_leave_no_trace() {
    let source = Desk::blank().save();
    let mut desk = Desk::new(&source);
    let ids: Vec<SlideId> = desk.deck().slides.iter().map(|slide| slide.id).collect();
    desk.run(|deck| deck.add_section(ids[1], "Итоги & \"планы\"", REST));
    let saved = desk.save();
    check_links(&saved);
    let changed: Vec<String> = parts(&saved)
        .into_iter()
        .filter(|(name, body)| parts(&source).get(name) != Some(body))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(changed, [MAIN]);
    let mut again = Desk::new(&saved);
    let expected = ["Секция по умолчанию: 256", "Итоги & \"планы\": 257"];
    assert_eq!(show(again.deck()), expected);
    assert_eq!(again.save(), saved);
    // Последняя удалённая секция забирает с собой расширение.
    again.run(|deck| deck.remove_section(0));
    again.run(|deck| deck.remove_section(0));
    assert_eq!(parts(&again.save())[MAIN], parts(&source)[MAIN]);
    while desk.session.undo() {}
    assert_eq!(desk.save(), source);
}

#[test]
fn unknown_content_moves_with_its_section() {
    let tail = "<x:extLst><x:ext uri=\"{Z}\"><z:keep xmlns:z=\"urn:z\"/></x:ext></x:extLst>";
    let list = [
        section("А", A, " mark=\"7\"", &[256, 257], tail),
        section("Б", B, "", &[258], ""),
    ];
    let source = sectioned(3, &list.concat());
    let mut desk = Desk::new(&source);
    assert_eq!(desk.save(), source);
    assert_eq!(show(desk.deck()), ["А: 256 257", "Б: 258"]);
    desk.run(|deck| deck.move_section(0, 1));
    desk.run(|deck| deck.rename_section(1, "Я"));
    let copy = desk.run(|deck| deck.duplicate_slide(SlideId(258))).slide;
    let body = parts(&desk.save())[MAIN].clone();
    let expected = [
        section("Б", B, "", &[258, copy.0], ""),
        section("Я", A, " mark=\"7\"", &[256, 257], tail),
    ];
    assert!(body.contains(&expected.concat()), "{body}");
    assert!(body.contains(FOREIGN));
    // Правка текста список секций не трогает.
    let mut desk = Desk::new(&source);
    desk.run(|deck| deck.set_title(SlideId(256), "Новый"));
    assert_eq!(parts(&desk.save())[MAIN], parts(&source)[MAIN]);
    desk.run(|deck| deck.remove_section(1));
    desk.run(|deck| deck.remove_section(0));
    let body = &parts(&desk.save())[MAIN];
    assert!(
        body.contains(&format!("<p:extLst>{FOREIGN}</p:extLst>")),
        "{body}"
    );
}

#[test]
fn damaged_lists_are_put_in_order() {
    // Слайд 256 назван дважды, 257 пропущен, 999 не существует, порядок нарушен.
    let list = [
        section("А", A, "", &[256, 999, 259], ""),
        section("Б", A, "", &[256, 258], ""),
        "<x:section name=\"В\" id=\"не GUID\"/>".to_owned(),
    ];
    let source = sectioned(4, &list.concat());
    let mut desk = Desk::new(&source);
    let deck = desk.deck();
    let total: usize = deck.sections.iter().map(|section| section.count).sum();
    assert_eq!((deck.sections.len(), total), (3, 4));
    assert_eq!(deck.sections[0].id, A);
    assert_ne!(deck.sections[1].id, A);
    assert_eq!(desk.save(), source);
    desk.run(|deck| deck.move_slide_into(SlideId(256), 0, 2));
    let (_, reopened) = open(&desk.save());
    assert_eq!(show(&reopened), show(desk.deck()));
    // Список без единой секции остаётся, пока секций не добавят.
    let mut desk = Desk::new(&sectioned(2, ""));
    assert!(desk.deck().sections.is_empty());
    desk.run(|deck| deck.move_slide(SlideId(256), 1));
    assert!(parts(&desk.save())[MAIN].contains("sectionLst"));
    desk.run(|deck| deck.add_section(SlideId(257), "А", REST));
    assert_eq!(show(&open(&desk.save()).1), ["А: 257 256"]);
}

#[test]
fn random_edits_of_sections_survive_saving() {
    let mut state = 0x2026_1221_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    let list = [
        section("А", A, "", &[256, 257], ""),
        section("Б", B, "", &[258], ""),
    ];
    for source in [sample("P01.pptx"), sectioned(3, &list.concat())] {
        for _ in 0..12 {
            let mut desk = Desk::new(&source);
            for step in 0..14 {
                let deck = desk.deck();
                if deck.slides.is_empty() {
                    break;
                }
                let id = deck.slides[random(deck.slides.len())].id;
                let (to, section) = (random(deck.slides.len()), random(deck.sections.len()));
                let has_sections = !deck.sections.is_empty();
                let place = random(deck.sections.len());
                // Каждая правка записывается, читается снова и сверяется.
                match random(8) {
                    0 => desk.run(|deck| deck.duplicate_slide(id)),
                    1 => desk.run(|deck| deck.remove_slide(id)),
                    2 => desk.run(|deck| deck.move_slide(id, to)),
                    3 if has_sections => desk.run(|deck| deck.move_slide_into(id, to, section)),
                    4 if has_sections => desk.run(|deck| deck.move_section(section, place)),
                    5 if has_sections => desk.run(|deck| deck.remove_section(section)),
                    6 if has_sections => {
                        desk.run(|deck| deck.rename_section(section, &format!("<{step}>")))
                    }
                    _ => desk.run(|deck| deck.add_section(id, &format!("№ {step}"), REST)),
                };
            }
            while desk.session.undo() {}
            assert_eq!(desk.save(), source);
        }
    }
}

#[test]
fn transfer_and_copy_group_round_trip_sections_notes_and_effects() {
    let source = sample("P01.pptx");
    let mut desk = Desk::new(&source);
    let last = desk.deck().slides[2].id;
    desk.run(|deck| deck.add_section(last, "Итоги", REST));
    let before = desk.save();
    let group = std::collections::BTreeSet::from([0, 1]);
    desk.run(|deck| deck.transfer_slides(&group, 3, Some(1), false));
    let moved = desk.save();
    check_links(&moved);
    assert_eq!(open(&moved).1.slides[0].id, last);
    assert_eq!(show(&open(&moved).1), show(desk.deck()));
    desk.run(|deck| {
        deck.transfer_slides(&std::collections::BTreeSet::from([1, 2]), 0, Some(0), true)
    });
    let copied = desk.save();
    check_links(&copied);
    let result = open(&copied).1;
    assert_eq!(show(&result), show(desk.deck()));
    assert_eq!(result.slides.len(), 5);
    for index in 0..2 {
        let copy = &result.slides[index];
        let original = &result.slides[index + 3];
        assert_ne!(copy.id, original.id);
        assert_eq!(copy.title(), original.title());
        assert_eq!(copy.notes, original.notes);
        assert_eq!(copy.effects.len(), original.effects.len());
    }
    desk.session.undo();
    assert_eq!(desk.save(), moved);
    desk.session.undo();
    assert_eq!(desk.save(), before);
}

#[test]
fn foreign_sections_copy_without_source_xml_and_round_trip() {
    let list = [
        section("А", A, " mark=\"7\"", &[256, 257], ""),
        section("Б", B, "", &[258], ""),
    ];
    let bytes = sectioned(3, &list.concat());
    let source = Desk::new(&bytes);
    let clip = source.deck().clip_slides([0, 1, 2], &|_| None).unwrap();
    let mut target = Desk::new(&bytes);
    target.run(|d| d.paste_clip(Some(SlideId(256)), &clip, false));
    let saved = target.save();
    check_links(&saved);
    let xml = &parts(&saved)[MAIN];
    assert_eq!(xml.matches("mark=\"7\"").count(), 1);
    assert!(xml.contains(FOREIGN));
    let reopened = Desk::new(&saved);
    assert_eq!(
        show(reopened.deck()),
        ["А: 256", "А: 259 260", "Б: 261", "А: 257", "Б: 258"]
    );
    assert_eq!(reopened.deck().sections[0].id, A);
    assert_eq!(reopened.deck().sections[4].id, B);
    assert_eq!(reopened.save(), saved);
    assert!(target.session.undo());
    assert_eq!(target.save(), bytes);
    assert!(target.session.redo());
    assert_eq!(target.save(), saved);
}
