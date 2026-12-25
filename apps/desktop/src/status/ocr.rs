//! Распознавание PDF в строке состояния независимо от вида ленты.
use crate::{bar::hint, request::Request};
use egui::{Button, Popup, Rect, Ui, pos2, vec2};
use ro_i18n::Language;
use ro_shell::{Command, Tab};
use ro_view_kit::{Icon, control_font, paint_icon};

pub(super) fn show(ui: &mut Ui, tab: &Tab, language: Language, output: &mut Vec<Request>) {
    let title = language.pick("OCR — распознавание текста", "OCR — text recognition");
    let color = ui.visuals().text_color();
    let label = ui
        .painter()
        .layout_no_wrap("OCR".into(), control_font(ui, 13.), color);
    let r = ui.add(
        Button::new("")
            .frame_when_inactive(false)
            .min_size(vec2(label.size().x + 54., 28.)),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let center = r.rect.center();
    let scan = pos2(r.rect.left() + 17., center.y);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(scan, vec2(20., 20.)),
        Icon::Recognize,
        color,
    );
    ui.painter()
        .galley(center + vec2(5., 0.) - label.size() * 0.5, label, color);
    let arrow = pos2(r.rect.right() - 12., center.y);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(arrow, vec2(14., 14.)),
        Icon::ChevronDown,
        color,
    );
    let r = r.on_hover_text(title);
    Popup::menu(&r).id(r.id.with(tab.id())).show(|ui| {
        let doc = &tab.document;
        let region = Command::Recognize.is_available(Some(doc));
        let all = Command::RecognizeAll.is_available(Some(doc));
        if let ro_documents::OpenDocument::Pdf(opened) = doc {
            let session = &opened.session;
            let pages = session.selection().pages();
            let can_read = doc.read_only().is_none()
                && session
                    .model()
                    .pages
                    .get(pages)
                    .is_some_and(|pages| pages.iter().any(|page| !page.scans().is_empty()));
            let name = language.pick("Распознать выбранные страницы", "Recognize selected pages");
            if ui.add_enabled(can_read, Button::new(name)).clicked() {
                output.push(Request::RecognizePages);
                ui.close();
            }
        }
        for (command, enabled) in [(Command::Recognize, region), (Command::RecognizeAll, all)] {
            let name = hint(&command, language, ui.ctx().os().is_mac());
            if ui.add_enabled(enabled, Button::new(name)).clicked() {
                output.push(command.into());
                ui.close();
            }
        }
        if !region || !all {
            ui.separator();
            ui.set_max_width(235.);
            let reason = if doc.read_only().is_some() {
                language.pick(
                    "Документ открыт только для чтения.",
                    "This document is read-only.",
                )
            } else if !region {
                language.pick(
                    "Для распознавания области выделите её мышью на странице.",
                    "Drag on the page to select a region for OCR.",
                )
            } else {
                language.pick(
                    "В документе нет сканов без текста.",
                    "No scans without text found.",
                )
            };
            ui.add(egui::Label::new(reason).wrap());
        }
    });
}
