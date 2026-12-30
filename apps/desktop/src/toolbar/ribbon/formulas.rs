//! Выбор функции из того же каталога, что используют подсказки строки формул.
use super::{
    Tools,
    controls::{group, tile},
};
use crate::views::View;
use egui::Ui;
use ro_documents::OpenDocument;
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
    ("statistical", "Статистические", "Statistical", Icon::Chart),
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
                crate::popover::show(ui, &button, Some(369.), |ui| {
                    if let Some(name) =
                        ro_sheets_view::function_library(ui, l, category, button.clicked())
                    {
                        view.start_function(session, name);
                        ui.close();
                    }
                });
            }
        },
    );
}
