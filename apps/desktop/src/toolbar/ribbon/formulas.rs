//! Выбор функции из того же каталога, что используют подсказки строки формул.
use super::{
    Tools,
    controls::{group, tile},
};
use crate::views::View;
use egui::{Popup, Ui};
use ro_calc::{catalog, is_implemented};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_view_kit::Icon;

const LIBRARY: &[(&str, &str, &str, Icon)] = &[
    ("", "Вставить функцию", "Insert Function", Icon::Function),
    ("financial", "Финансовые", "Financial", Icon::Chart),
    ("logical", "Логические", "Logical", Icon::Check),
    ("text", "Текстовые", "Text", Icon::Letter),
    ("date", "Дата и время", "Date & Time", Icon::Field),
    (
        "lookup",
        "Ссылки и массивы",
        "Lookup & Reference",
        Icon::Link,
    ),
    ("math", "Математические", "Math & Trig", Icon::Function),
    ("other", "Другие функции", "More Functions", Icon::Dots),
];

pub(super) fn show(ui: &mut Ui, tools: &mut Tools<'_>, view: Option<&mut View>) {
    let (OpenDocument::Sheets(own), Some(View::Sheets(view))) = (tools.document, view) else {
        return;
    };
    let l = tools.language;
    let session = &own.session;
    let enabled = tools.document.read_only().is_none()
        && !view.is_entering()
        && session
            .model()
            .check_cell(session.selection().key())
            .is_ok();
    group(
        ui,
        l.pick("Библиотека функций", "Function Library"),
        |ui| {
            for &(category, ru, en, icon) in LIBRARY {
                let button = tile(ui, icon, &format!("{} ▾", l.pick(ru, en)), enabled);
                Popup::menu(&button)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_width(265.);
                        let id = button.id.with("query");
                        let mut query = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
                        let input = ui.add(
                            ro_view_kit::singleline(&mut query)
                                .hint_text(l.pick("Найти функцию", "Find a function"))
                                .char_limit(64),
                        );
                        if button.clicked() {
                            input.request_focus();
                        }
                        if input.changed() {
                            ui.data_mut(|d| d.insert_temp(id, query.clone()));
                        }
                        let needle = query.to_uppercase();
                        let mut entries: Vec<_> = catalog::entries()
                            .iter()
                            .filter(|e| match category {
                                "" => true,
                                "other" => !LIBRARY.iter().any(|c| c.0 == e.category),
                                _ => category == e.category,
                            })
                            .filter(|e| e.name.contains(&needle) || e.russian.contains(&needle))
                            .map(|e| {
                                let name = if l == Language::Russian && !e.russian.is_empty() {
                                    e.russian
                                } else {
                                    e.name
                                };
                                (name, e)
                            })
                            .collect();
                        entries.sort_unstable_by_key(|(name, e)| {
                            (*name != needle && e.name != needle, *name)
                        });
                        if entries.is_empty() {
                            ui.label(l.pick("Ничего не найдено", "No matches"));
                        }
                        let height = ui.spacing().interact_size.y;
                        let mut list = egui::ScrollArea::vertical().max_height(310.);
                        if input.changed() {
                            list = list.vertical_scroll_offset(0.);
                        }
                        list.show_rows(ui, height, entries.len(), |ui, range| {
                            for &(name, entry) in &entries[range] {
                                let available = is_implemented(entry.name);
                                let button = ui.add_enabled(
                                    available,
                                    egui::Button::new(name)
                                        .frame_when_inactive(false)
                                        .min_size(egui::vec2(235., height)),
                                );
                                if button.on_hover_text(entry.syntax).clicked() {
                                    view.start_function(session, name);
                                    ui.data_mut(|d| d.remove::<String>(id));
                                    ui.close();
                                }
                            }
                        });
                    });
            }
        },
    );
}
