//! Журнал правок: кто и что менял с открытия документа.

use std::collections::BTreeMap;
use std::time::UNIX_EPOCH;

use egui::{Label, RichText, ScrollArea, Ui};
use ro_documents::local_seconds;
use ro_i18n::{Language, tr};
use ro_session::{Author, Deed, Event, Lane};
use ro_view_kit::Kit;

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    (events, names): (&[Event], &BTreeMap<Lane, String>),
    height: f32,
) {
    let language = kit.language;
    if events.is_empty() {
        ui.label(language.pick(
            "С открытия документа правок не было.",
            "There have been no edits since the document was opened.",
        ));
        return;
    }
    ui.weak(language.pick(
        "Журнал живёт, пока документ открыт. В файл он не попадает.",
        "The log lasts while the document is open. It is not written to the file.",
    ));
    ui.add_space(4.0);
    // Шаг виртуального списка совпадает с высотой строки в горизонтальной разметке.
    let line = ui
        .text_style_height(&egui::TextStyle::Body)
        .max(ui.spacing().interact_size.y);
    let area = ScrollArea::vertical().id_salt("edit-journal");
    let area = area.max_height(height - 32.0).auto_shrink([false, false]);
    area.show_rows(ui, line, events.len(), |ui, rows| {
        let zone = ro_host::utc_offset_minutes();
        for event in events.get(rows).unwrap_or_default() {
            let seconds = event.at.duration_since(UNIX_EPOCH);
            let seconds = seconds.map_or(0, |own| own.as_secs());
            let who = author(event.author, names, language);
            let what = deed(event, language);
            row(ui, line, &local_seconds(seconds, zone), &who, &what);
        }
    });
}

fn row(ui: &mut Ui, height: f32, time: &str, who: &str, what: &str) {
    ui.horizontal(|ui| {
        ui.set_height(height);
        ui.weak(time);
        // Для описания правки остаётся хотя бы половина места после даты.
        let width = ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).max(0.);
        ui.allocate_ui(egui::vec2(width, height), |ui| {
            ui.add(Label::new(RichText::new(who).strong()).truncate());
        });
        ui.add(Label::new(what).truncate());
    });
}

fn author(author: Author, names: &BTreeMap<Lane, String>, language: Language) -> String {
    let name = match author {
        Author::Person => language.pick("Вы", "You"),
        Author::Assistant => language.pick("Помощник", "Assistant"),
        Author::Agent => language.pick("Агент", "Agent"),
        Author::Macro => language.pick("Макрос", "Macro"),
        Author::Guest(lane) => {
            if let Some(name) = names.get(&lane) {
                return name.clone();
            }
            let number = lane.number();
            return tr!(language, "Участник {number}", "Participant {number}");
        }
    };
    name.to_owned()
}

fn deed(event: &Event, language: Language) -> String {
    let label = event.label.get(language);
    let text = match event.deed {
        Deed::Edit => label.to_owned(),
        Deed::Undo => tr!(language, "Отмена: {label}", "Undo: {label}"),
        Deed::Redo => tr!(language, "Повтор: {label}", "Redo: {label}"),
    };
    match event.count {
        0 | 1 => text,
        count => format!("{text} × {count}"),
    }
}

#[test]
fn narrow_journal_reserves_space_for_the_edit_after_a_long_name() {
    let mut stage = ro_stage::Stage::new(320., 120.);
    let name = "Участник с очень длинным именем и фамилией";
    stage.frame(vec![], |ui| {
        ui.set_width(290.);
        ui.spacing_mut().interact_size.y = 28.;
        row(ui, 28., "2026-12-25 16:00", name, "Правка");
        row(ui, 28., "2026-12-25 16:01", name, "Отмена");
    });
    let person = stage.find(name).unwrap();
    let edit = stage.find("Правка").unwrap();
    let undo = stage.find("Отмена").unwrap();
    assert!(person.right() <= edit.left());
    assert!(edit.right() <= 292.);
    assert!(edit.bottom() <= undo.top());
}
