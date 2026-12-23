//! Как прочитан файл другого формата.

use egui::{ComboBox, Ui};
use ro_documents::{Charset, DELIMITERS, TableOptions, delimiter_name};
use ro_i18n::Language;
use ro_shell::Tab;
use ro_view_kit::Kit;

use super::{grid, heading};
use crate::request::Request;

pub fn show(ui: &mut Ui, kit: &Kit, tab: &Tab, output: &mut Vec<Request>) {
    let language = kit.language;
    let Some(origin) = tab.document.origin() else {
        return;
    };
    heading(ui, language.pick("Исходный файл", "Source file"));
    ui.add(egui::Label::new(origin.describe(language)).wrap());
    let Some(dialect) = origin.dialect.filter(|_| tab.imported().is_some()) else {
        return;
    };
    let mut wanted = TableOptions {
        charset: Some(dialect.charset),
        delimiter: Some(dialect.delimiter),
        is_text: dialect.is_text,
    };
    let known = wanted;
    // После правки повторное чтение стёрло бы её.
    let editable = !tab.document.is_dirty();
    ui.add_enabled_ui(editable, |ui| {
        grid(ui, "source", |ui| {
            ui.label(language.pick("Кодировка", "Encoding"));
            charset(ui, &mut wanted);
            ui.end_row();
            ui.label(language.pick("Разделитель", "Delimiter"));
            delimiter(ui, language, &mut wanted);
            ui.end_row();
        });
        let title = language.pick("Все значения — текст", "Keep all values as text");
        ui.checkbox(&mut wanted.is_text, title);
    })
    .response
    .on_disabled_hover_text(language.pick(
        "Прочитать иначе можно только до первой правки",
        "The file can be read differently only before the first edit",
    ));
    if wanted != known {
        output.push(Request::Reread(wanted));
    }
}

fn charset(ui: &mut Ui, wanted: &mut TableOptions) {
    let own = wanted.charset.unwrap_or_default();
    ComboBox::from_id_salt("charset")
        .width(130.0)
        .selected_text(own.name())
        .show_ui(ui, |ui| {
            let known = Charset::CHOICES.into_iter().filter_map(Charset::by_name);
            for choice in known {
                ui.selectable_value(&mut wanted.charset, Some(choice), choice.name());
            }
        });
}

fn delimiter(ui: &mut Ui, language: Language, wanted: &mut TableOptions) {
    let own = wanted.delimiter.unwrap_or(',');
    ComboBox::from_id_salt("delimiter")
        .width(130.0)
        .selected_text(delimiter_name(own, language))
        .show_ui(ui, |ui| {
            for choice in DELIMITERS.into_iter().chain([' ']) {
                let name = delimiter_name(choice, language);
                ui.selectable_value(&mut wanted.delimiter, Some(choice), name);
            }
        });
}
