//! Сворачивание секций мышью и клавиатурой без изменения презентации.

use super::*;

fn visible(desk: &Desk) -> Vec<String> {
    let tree = desk.stage.accessibility().expect("нет дерева AccessKit");
    tree.nodes
        .iter()
        .filter_map(|(_, node)| {
            let label = node.label()?;
            label.starts_with("Слайд ").then(|| label.to_owned())
        })
        .collect()
}

fn setup() -> Desk {
    let mut desk = sorter();
    desk.stage.ctx.enable_accesskit();
    desk.send(Vec::new());
    assert_eq!(visible(&desk).len(), 3);
    desk
}

fn release_space(desk: &mut Desk) {
    let mut events = key(Key::Space, NONE);
    if let Event::Key { pressed, .. } = &mut events[0] {
        *pressed = false;
    }
    desk.send(events);
}

#[test]
fn collapse_is_local_to_the_view_and_available_in_read_only_mode() {
    let mut desk = setup();
    desk.editable = false;
    let before = desk.session.model().clone();
    let revision = desk.session.revision();
    let depth = desk.session.undo_depth();
    desk.send(click(32.0, 14.0));
    assert_eq!(visible(&desk), ["Слайд 3. "]);
    let tree = desk.stage.accessibility().unwrap();
    let mut nodes = tree.nodes.iter();
    let (_, button) = nodes
        .find(|(_, node)| node.label() == Some("Развернуть секцию «Начало»"))
        .unwrap();
    assert_eq!(button.is_expanded(), Some(false));
    assert!(desk.stage.find("Итоги").unwrap().top() < 68.0);
    desk.view.set_sorting(false, &mut desk.session);
    desk.view.set_sorting(true, &mut desk.session);
    desk.send(Vec::new());
    assert_eq!(visible(&desk), ["Слайд 3. "]);
    desk.send(click(32.0, 14.0));
    assert_eq!(visible(&desk).len(), 3);
    assert_eq!(desk.session.model(), &before);
    assert_eq!(desk.session.revision(), revision);
    assert_eq!(desk.session.undo_depth(), depth);
}

#[test]
fn collapsed_sections_are_reachable_even_when_all_slides_are_folded() {
    let mut desk = setup();
    let depth = desk.session.undo_depth();
    desk.send(click(100.0, 80.0));
    desk.send(key(Key::Space, NONE));
    assert_eq!(visible(&desk).len(), 1);
    // Удержание не разворачивает секцию обратно.
    desk.send(key(Key::Space, NONE));
    release_space(&mut desk);
    assert_eq!(visible(&desk).len(), 1);
    desk.send(key(Key::Delete, NONE));
    desk.send(key(Key::Backspace, NONE));
    assert_eq!(desk.session.undo_depth(), depth);
    desk.send(key(Key::ArrowRight, NONE));
    assert_eq!(place(&desk), (258, true));
    desk.send(key(Key::Home, NONE));
    assert_eq!(place(&desk), (258, true));
    desk.send(key(Key::Space, NONE));
    release_space(&mut desk);
    assert!(visible(&desk).is_empty());
    desk.send(key(Key::Tab, Modifiers::SHIFT));
    assert_eq!(place(&desk), (256, true));
    desk.send(key(Key::Enter, NONE));
    assert_eq!(place(&desk), (256, true));
    assert_eq!(visible(&desk).len(), 2);
    desk.send(key(Key::Tab, NONE));
    assert_eq!(place(&desk), (258, true));
    desk.send(key(Key::Space, NONE));
    assert_eq!(visible(&desk).len(), 3);
    assert_eq!(desk.session.undo_depth(), depth);
}

#[test]
fn collapsed_section_follows_its_id_and_rejects_drops() {
    let mut desk = setup();
    desk.send(click(32.0, 14.0));
    let before = desk.session.model().clone();
    pull_in_sorter(&mut desk, (100.0, 90.0), (100.0, 16.0));
    assert_eq!(desk.session.model(), &before);
    let edit = desk.session.model().move_section(0, 1).unwrap();
    desk.session.commit(edit).unwrap();
    desk.send(Vec::new());
    assert_eq!(visible(&desk), ["Слайд 1. "]);
    desk.session.undo();
    desk.send(Vec::new());
    assert_eq!(visible(&desk), ["Слайд 3. "]);
}
