use super::*;
use ro_calc::{Cell, CellKey};
use ro_documents::DocumentKind;
use ro_session::Lane;
use ro_sheets::{SheetsSession, Workbook};

fn two_disputes() -> (Conflicts, Replacement, Replacement) {
    let mut conflicts = Conflicts {
        own_version: Some(Box::new(
            OpenDocument::blank(DocumentKind::Sheets, &Default::default()).unwrap(),
        )),
        ..Default::default()
    };
    let mut host = SheetsSession::new(Workbook::with_sheet("Data").unwrap());
    host.host();
    let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
    for (session, value) in [(&mut host, "1"), (&mut guest, "2")] {
        let sheet = session.model().first_sheet().unwrap();
        for cell in ["A1", "B1"] {
            let key = CellKey::new(sheet, Cell::parse(cell).unwrap());
            let edit = session
                .model()
                .enter(key, value, Language::English)
                .unwrap();
            session.commit(edit).unwrap();
        }
    }
    let arrival = host
        .accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    assert_eq!(arrival.clashes.len(), 2);
    let first = arrival.clashes[0].replacement.unwrap();
    let second = arrival.clashes[1].replacement.unwrap();
    assert_eq!(first.place(), second.place());
    conflicts.add(&arrival.clashes[0], None, Some("Data!A1".into()));
    conflicts.add(&arrival.clashes[1], None, Some("Data!B1".into()));
    (conflicts, first, second)
}

#[test]
fn only_a_single_dispute_is_resolved_and_the_offline_copy_survives() {
    let (mut conflicts, first, second) = two_disputes();
    conflicts.resolve(first);
    assert!(conflicts.can_restore(second));
    assert!(!conflicts.can_restore(first));
    for (language, keep, restore, open) in [
        (
            Language::Russian,
            "Оставить текущее",
            "Вернуть прежнее",
            "Открыть мою версию",
        ),
        (
            Language::English,
            "Keep current",
            "Restore previous",
            "Open my version",
        ),
    ] {
        let kit = Kit::without_fonts(language);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            show(ui, &kit, &conflicts);
        });
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        assert!(tree.nodes.iter().any(|(_, node)| {
            node.label().is_some_and(|s| s.contains("Data!B1"))
                || node.value().is_some_and(|s| s.contains("Data!B1"))
        }));
        for label in [keep, restore, open] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.role() == egui::accesskit::Role::Button
                        && node.label() == Some(label)),
                "{label}"
            );
        }
    }
    conflicts.clear();
    assert!(!conflicts.can_restore(second));
    assert!(conflicts.own_version.is_some());
}

#[test]
fn each_button_targets_its_own_step_in_the_same_record() {
    let (conflicts, first, second) = two_disputes();
    for (language, keep, restore) in [
        (Language::Russian, "Оставить текущее", "Вернуть прежнее"),
        (Language::English, "Keep current", "Restore previous"),
    ] {
        let kit = Kit::without_fonts(language);
        for colors in [ro_view_kit::Colors::light(), ro_view_kit::Colors::dark()] {
            let mut stage = ro_stage::Stage::new(670., 260.);
            stage.ctx.enable_accesskit();
            ro_view_kit::apply(&stage.ctx, &colors);
            stage.frame(vec![], |ui| {
                show(ui, &kit, &conflicts);
            });
            for title in [keep, restore] {
                let mut buttons: Vec<_> = stage
                    .accessibility()
                    .unwrap()
                    .nodes
                    .iter()
                    .filter(|(_, node)| node.label() == Some(title))
                    .map(|(_, node)| node.bounds().unwrap())
                    .collect();
                buttons.sort_by(|a, b| a.y0.total_cmp(&b.y0));
                assert_eq!(buttons.len(), 2);
                for (rect, expected) in buttons.into_iter().zip([second, first]) {
                    let click =
                        ro_stage::click((rect.x0 + 8.) as f32, ((rect.y0 + rect.y1) / 2.) as f32);
                    let mut picked = None;
                    stage.frame(click, |ui| {
                        picked = show(ui, &kit, &conflicts);
                    });
                    match picked {
                        Some(Choice::Keep(id)) if title == keep => assert_eq!(id, expected),
                        Some(Choice::Restore(id)) if title == restore => {
                            assert_eq!(id, expected)
                        }
                        _ => panic!("{title}"),
                    }
                }
            }
        }
    }
}

#[test]
fn the_limit_on_the_list_is_visible_until_cleared() {
    let mut conflicts = Conflicts::default();
    let clash = Clash {
        author: Lane::HOST,
        label: Phrase::new("Ячейка", "Cell"),
        loss: Loss::Removed,
        replacement: None,
    };
    for _ in 0..=MAX_CONFLICTS {
        conflicts.add(&clash, None, None);
    }
    assert_eq!(conflicts.all.len(), MAX_CONFLICTS);
    assert!(conflicts.truncated);
    conflicts.clear();
    assert!(!conflicts.truncated);
}
