//! Действия заполняют черновик. До явной отправки вкладка не открывается агенту.
use egui::{Button, Color32, Id, Label, RichText, Ui, vec2};
use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_shell::Tab;
use ro_view_kit::{Colors, Kit, paint_icon};

pub(super) fn document_icon(ui: &Ui, kit: &Kit, tab: &Tab, rect: egui::Rect) {
    let (icon, kind) = crate::bar::kind_look(tab.document.kind());
    let color = if kit.colors.border == kit.colors.text {
        kit.colors.text
    } else {
        Colors::dark().kind(kind)
    };
    paint_icon(ui.painter(), rect, icon, color);
}

fn suggestions(kind: DocumentKind, l: Language) -> [&'static str; 3] {
    match kind {
        DocumentKind::Slides => [
            l.pick("Улучши композицию слайда", "Improve the slide layout"),
            l.pick("Сократи текст на слайде", "Shorten the slide text"),
            l.pick("Добавь заметки докладчика", "Add speaker notes"),
        ],
        DocumentKind::Sheets => [
            l.pick("Подведи итоги", "Summarize the data"),
            l.pick("Проверь формулы", "Check the formulas"),
            l.pick("Найди дубликаты", "Find duplicates"),
        ],
        DocumentKind::Pdf => [
            l.pick("Кратко перескажи документ", "Summarize this document"),
            l.pick("Объясни эту страницу", "Explain this page"),
            l.pick("Найди ключевые даты", "Find key dates"),
        ],
        DocumentKind::Writer | DocumentKind::Markdown | DocumentKind::Latex => [
            l.pick("Кратко перескажи текст", "Summarize this text"),
            l.pick("Исправь опечатки", "Fix typos"),
            l.pick("Сделай текст короче", "Make this more concise"),
        ],
    }
}

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    tab: &Tab,
    task: &mut String,
    input: Id,
    height: f32,
) -> bool {
    ui.vertical_centered(|ui| {
        let compact = height < 290.;
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        let side = if compact { 34. } else { 48. };
        ui.add_space(if compact { 4. } else { 39. });
        let (tile, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
        ui.painter().rect_filled(tile, 11., Color32::from_gray(15));
        ui.painter()
            .rect_stroke(tile, 11., edge, egui::StrokeKind::Inside);
        document_icon(ui, kit, tab, tile.shrink(side * 0.23));
        ui.add_space(if compact { 1. } else { 9. });
        ui.add(Label::new(RichText::new(&tab.name).size(15.).weak()).truncate())
            .on_hover_text(&tab.name);
        ui.add_space(if compact { 4. } else { 18. });
        ui.spacing_mut().item_spacing.y = 10.;
        ui.spacing_mut().button_padding.x = 16.;
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        for prompt in suggestions(tab.document.kind(), kit.language) {
            let button = Button::new(RichText::new(prompt).size(14.5))
                .min_size(vec2(0., if compact { 32. } else { 39. }))
                .corner_radius(20)
                .stroke(edge)
                .wrap();
            if ui.add(button).clicked() {
                task.clear();
                task.push_str(prompt);
                ui.memory_mut(|m| m.request_focus(input));
            }
        }
        let create = kit
            .language
            .pick("Создать презентацию", "Create presentation");
        ui.add(
            Button::new(
                RichText::new(create)
                    .size(14.5)
                    .color(ui.visuals().hyperlink_color),
            )
            .min_size(vec2(0., if compact { 32. } else { 39. }))
            .corner_radius(20)
            .stroke(ui.visuals().selection.stroke)
            .wrap(),
        )
        .clicked()
    })
    .inner
}
