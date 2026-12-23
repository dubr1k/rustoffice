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
    let line = ui.text_style_height(&egui::TextStyle::Body);
    let area = ScrollArea::vertical().id_salt("edit-journal");
    let area = area.max_height(height - 32.0).auto_shrink([false, false]);
    area.show_rows(ui, line, events.len(), |ui, rows| {
        let zone = ro_host::utc_offset_minutes();
        for event in events.get(rows).unwrap_or_default() {
            ui.horizontal(|ui| {
                let seconds = event.at.duration_since(UNIX_EPOCH);
                let seconds = seconds.map_or(0, |own| own.as_secs());
                ui.weak(local_seconds(seconds, zone));
                ui.label(RichText::new(author(event.author, names, language)).strong());
                ui.add(Label::new(deed(event, language)).truncate());
            });
        }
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
